//! Background update checks and fast-forward-only Git updates.
use serde_json::{json, Value};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_URL: &str = "https://github.com/Oxideeee/LiveDebug/releases";

pub fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn parse_github_release(payload: &str, current: &str) -> Value {
    let Ok(v) = serde_json::from_str::<Value>(payload) else {
        return json!({"ok": false, "error": "无法解析 Release JSON"});
    };
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    if parse_semver(tag).is_none() {
        return json!({"ok": false, "error": "Release 版本号无效"});
    }
    let url = v["html_url"]
        .as_str()
        .filter(|s| s.starts_with("https://github.com/Oxideeee/LiveDebug/releases/"))
        .unwrap_or(RELEASES_URL);
    let notes = v["body"].as_str().unwrap_or("");
    let has_update = is_newer(current, tag);
    json!({
        "ok": true,
        "current": current,
        "latest": tag,
        "has_update": has_update,
        "url": url,
        "notes": notes,
    })
}

pub fn version_summary_json() -> String {
    json!({
        "current": CURRENT_VERSION,
        "releases_url": RELEASES_URL,
    })
    .to_string()
}

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc, Mutex},
    thread,
    time::{Duration, Instant},
};

const API: &str = "https://api.github.com/repos/Oxideeee/LiveDebug/releases/latest";

// Never use the project directory (cwd) or a build-machine path for an installed binary.
fn app_root() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|_| "无法定位安装目录")?;
    let dir = exe.parent().ok_or("无法定位安装目录")?;
    for root in dir.ancestors() {
        if root.join("desktop/Cargo.toml").is_file() {
            return Ok(root.to_owned());
        }
    }
    Ok(dir.to_owned())
}

fn detect_install_mode(root: &Path) -> &'static str {
    if root.join(".git").exists() {
        "git"
    } else if root.join("desktop/Cargo.toml").is_file() {
        "source_zip"
    } else {
        "frozen"
    }
}

fn run(cmd: &mut Command, seconds: u64) -> Result<String, String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x08000000);
    // A socket lets us interrupt a blocked reader even when a detached helper
    // inherits stdout and outlives the updater's process group.
    #[cfg(unix)]
    let (mut stdout, output) = std::os::unix::net::UnixStream::pair().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let cancel = stdout.try_clone().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    cmd.stdout(std::os::fd::OwnedFd::from(output));
    #[cfg(not(unix))]
    cmd.stdout(Stdio::piped());
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("无法启动 {name}，请检查安装"))?;
    // Drain stdout concurrently so long release notes cannot fill the pipe.
    #[cfg(unix)]
    cmd.stdout(Stdio::null());
    #[cfg(not(unix))]
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut out = String::new();
        let _ = tx.send(stdout.read_to_string(&mut out).map(|_| out));
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                break rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|_| format!("{name} 输出超时"))
                    .and_then(|out| out.map_err(|_| format!("无法读取 {name} 输出")));
            }
            Ok(Some(_)) => break Err(format!("{name} 执行失败，请检查网络或仓库状态")),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => break Err(format!("{name} 操作超时")),
        }
    };
    if result.is_err() {
        // A helper may keep stdout open even after its parent has exited.
        #[cfg(unix)]
        let _ = Command::new("kill")
            .stderr(Stdio::null())
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .status();
        let _ = child.kill();
        let _ = child.wait();
        #[cfg(unix)]
        let _ = cancel.shutdown(std::net::Shutdown::Read);
        #[cfg(not(unix))]
        if rx.recv_timeout(Duration::from_millis(250)).is_err() && !reader.is_finished() {
            return result;
        }
    }
    let _ = reader.join();
    result
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=6",
        )
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(args);
    run(&mut cmd, if args.first() == Some(&"pull") { 45 } else { 8 }).map(|s| s.trim().to_owned())
}

fn release_payload() -> Result<String, String> {
    run(
        Command::new("curl").args([
            "-q",
            "-fsS",
            "--max-time",
            "6",
            "--user-agent",
            "LiveDebug-Desktop",
            API,
        ]),
        8,
    )
}

fn package_version(manifest: &str) -> Option<&str> {
    let mut lines = manifest
        .lines()
        .map(|line| line.split('#').next().unwrap().trim());
    lines.find(|line| *line == "[package]")?;
    lines
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "version").then(|| value.trim().trim_matches(['\'', '"']))
        })
        .filter(|s| parse_semver(s).is_some())
}

fn check_git(root: &Path) -> Result<Value, String> {
    let head = git(root, &["rev-parse", "HEAD"])?;
    let remote = git(root, &["remote", "get-url", "origin"])?;
    let refs = git(
        root,
        &["ls-remote", "--heads", "--", &remote, "refs/heads/main"],
    )?;
    let sha = refs
        .split_whitespace()
        .next()
        .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("无法读取远程 main")?;
    if head == sha || git(root, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_ok() {
        return Ok(json!({"latest":CURRENT_VERSION,"has_update":false}));
    }
    // Fetch objects by URL, without updating tracking refs, tags, FETCH_HEAD or the worktree.
    git(
        root,
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--",
            &remote,
            "refs/heads/main",
        ],
    )?;
    let range = format!("HEAD..{sha}");
    let count = git(root, &["rev-list", "--count", &range])?
        .parse::<u64>()
        .map_err(|_| "无法读取提交数")?;
    let notes = git(root, &["log", "-8", "--format=• %h %s", &range])?;
    let manifest = git(root, &["show", &format!("{sha}:desktop/Cargo.toml")]).unwrap_or_default();
    let version = package_version(&manifest).unwrap_or(CURRENT_VERSION);
    Ok(
        json!({"latest":format!("{version}@{}",&sha[..7]),"current_commit":head.chars().take(7).collect::<String>(),
        "has_update":count>0,"behind_commits":count,"notes":notes,
        "can_apply":count>0 && git(root,&["merge-base","--is-ancestor","HEAD",sha]).is_ok()}),
    )
}

fn check_state(manual: bool) -> Value {
    json!({"state":"idle","manual":manual,"has_update":false,"skipped":false,"current":CURRENT_VERSION,
        "latest":"","url":RELEASES_URL,"notes":"","install_mode":"","can_apply":false,"behind_commits":0,"error":""})
}

fn check_update(
    root: &Path,
    manual: bool,
    skip: &str,
    fetch: impl FnOnce() -> Result<String, String>,
) -> Value {
    let mode = detect_install_mode(root);
    let mut result = check_state(manual);
    result["install_mode"] = json!(mode);
    let release = || {
        let parsed = parse_github_release(&fetch()?, CURRENT_VERSION);
        if parsed["ok"] == true {
            Ok(parsed)
        } else {
            Err(parsed["error"].as_str().unwrap_or_default().to_string())
        }
    };
    let source = if mode == "git" {
        check_git(root).or_else(|_| release())
    } else {
        release()
    };
    match source {
        Ok(info) => {
            for key in [
                "latest",
                "url",
                "notes",
                "has_update",
                "can_apply",
                "behind_commits",
                "current_commit",
            ] {
                if !info[key].is_null() {
                    result[key] = info[key].clone();
                }
            }
            result["state"] = json!("done");
            result["skipped"] = json!(
                !manual
                    && result["has_update"] == true
                    && !skip.is_empty()
                    && result["latest"]
                        .as_str()
                        .is_some_and(|v| v.trim_start_matches(['v', 'V'])
                            == skip.trim_start_matches(['v', 'V']))
            );
        }
        Err(e) => {
            result["state"] = json!("error");
            result["error"] = json!(e);
        }
    }
    result
}

fn apply_update(root: &Path) -> Result<Value, String> {
    if detect_install_mode(root) != "git" {
        return Err(format!("请前往发布页下载并安装最新版本：{RELEASES_URL}"));
    }
    if !git(
        root,
        &[
            "status",
            "--porcelain",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?
    .is_empty()
    {
        return Err(format!(
            "工作区有本地未提交更改，已停止更新。请先处理更改，或前往发布页下载：{RELEASES_URL}"
        ));
    }
    let before = git(root, &["rev-parse", "HEAD"])?;
    git(
        root,
        &[
            "pull",
            "--ff-only",
            "--no-rebase",
            "--no-autostash",
            "origin",
            "main",
        ],
    )
    .map_err(|e| format!("Git 快进更新失败，{e}。可手动下载：{RELEASES_URL}"))?;
    let changed = before != git(root, &["rev-parse", "HEAD"])?;
    Ok(
        json!({"state":"done","ok":true,"message":if changed {"源码已更新，请运行 LIVEDEBUG_REBUILD=1 ./desktop/run.sh 重新构建并重启 Live Debug。"}else{"当前代码已是最新版本。"},"needs_restart":changed}),
    )
}

fn apply_state() -> Value {
    json!({"state":"idle","ok":false,"message":"","needs_restart":false})
}

// Workers only send completed snapshots. UI calls never join a worker or wait for I/O.
#[derive(Default)]
struct Job {
    state: Value,
    receiver: Option<mpsc::Receiver<Result<Value, String>>>,
}
impl Job {
    fn fail(&mut self, message: String) {
        self.state["state"] = json!("error");
        let field = if self.state.get("manual").is_some() {
            "error"
        } else {
            "message"
        };
        self.state[field] = json!(message);
    }
    fn start(
        &mut self,
        initial: Value,
        work: impl FnOnce() -> Result<Value, String> + Send + 'static,
    ) -> String {
        if self.receiver.is_some() {
            return self.state.to_string();
        }
        self.state = initial;
        self.state["state"] = json!("running");
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new().spawn(move || {
            let _ = tx.send(work());
        }) {
            Ok(_) => self.receiver = Some(rx),
            Err(_) => self.fail("无法启动更新线程".into()),
        }
        self.state.to_string()
    }
    fn poll(&mut self, idle: Value) -> String {
        if let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Ok(Ok(value)) => self.state = value,
                Ok(Err(e)) => self.fail(e),
                Err(mpsc::TryRecvError::Empty) => return self.state.to_string(),
                Err(mpsc::TryRecvError::Disconnected) => self.fail("更新线程意外退出".into()),
            }
            self.receiver = None;
        }
        if self.state.is_null() {
            idle
        } else {
            self.state.clone()
        }
        .to_string()
    }
}
static CHECK: Mutex<Job> = Mutex::new(Job {
    state: Value::Null,
    receiver: None,
});
static APPLY: Mutex<Job> = Mutex::new(Job {
    state: Value::Null,
    receiver: None,
});

pub fn start_update_check(manual: bool, skipped_version: &str) -> String {
    let skip = skipped_version.to_owned();
    CHECK.lock().unwrap().start(check_state(manual), move || {
        Ok(check_update(&app_root()?, manual, &skip, release_payload))
    })
}
pub fn poll_update_check() -> String {
    CHECK.lock().unwrap().poll(check_state(false))
}
pub fn start_update_apply() -> String {
    APPLY
        .lock()
        .unwrap()
        .start(apply_state(), || apply_update(&app_root()?))
}
pub fn poll_update_apply() -> String {
    APPLY.lock().unwrap().poll(apply_state())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, time::SystemTime};

    #[cfg(unix)]
    #[test]
    fn inherited_stdout_does_not_block_update() {
        for status in [0, 1] {
            let start = Instant::now();
            let mut cmd = Command::new("sh");
            cmd.args(["-c", &format!("sleep 5 & exit {status}")]);
            assert!(run(&mut cmd, 1).is_err());
            assert!(start.elapsed() < Duration::from_secs(3));
        }
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "ld-update-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn compares_semver_and_parses_release_payload() {
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("2.0.1-beta.1"), Some((2, 0, 1)));
        assert!(is_newer("1.9", "v1.10.0"));
        assert!(!is_newer("1.5.0", "v1.4.9"));
        assert!(!is_newer("1.5.0", "1.5.0"));
        for bad in ["{", "{}", r#"{"tag_name":"oops"}"#] {
            assert_eq!(parse_github_release(bad, "1")["ok"], false);
        }
        let payload = r#"{"tag_name":"v2.1.0","html_url":"https://github.com/Oxideeee/LiveDebug/releases/tag/v2.1.0","body":"Rust QML desktop"}"#;
        let out = parse_github_release(payload, "0.1.0");
        assert_eq!(out["ok"], true);
        assert_eq!(out["has_update"], true);
        assert_eq!(out["latest"], "v2.1.0");
        assert_eq!(out["notes"], "Rust QML desktop");
        assert_eq!(parse_github_release(payload, "2.1")["has_update"], false);
    }

    fn mock_release() -> Result<String, String> {
        Ok(r#"{"tag_name":"v99.1.0","html_url":"file:///tmp/unsafe"}"#.into())
    }

    #[test]
    fn skipped_only_on_startup_and_fallback_is_download_only() {
        let temp = Temp::new();
        let root = &temp.0;
        assert_eq!(detect_install_mode(root), "frozen");
        assert!(apply_update(root).unwrap_err().contains(RELEASES_URL));
        let out = check_update(root, false, "99.1.0", mock_release);
        assert_eq!(out["skipped"], true);
        assert_eq!(out["url"], RELEASES_URL);
        assert_eq!(
            check_update(root, true, "v99.1.0", mock_release)["skipped"],
            false
        );
        assert_eq!(
            check_update(root, true, "", || Err("离线".into()))["state"],
            "error"
        );
        fs::create_dir(root.join("desktop")).unwrap();
        fs::write(root.join("desktop/Cargo.toml"), "").unwrap();
        assert_eq!(detect_install_mode(root), "source_zip");
        git(root, &["init", "-b", "main"]).unwrap();
        let fallback = check_update(root, true, "", mock_release);
        assert_eq!(fallback["has_update"], true);
        assert_eq!(fallback["can_apply"], false);
    }

    #[test]
    fn version_is_scoped_to_package() {
        let deps = "[dependencies]\nversion = \"9.9.9\"\n";
        assert_eq!(package_version(&format!("[package]\n{deps}")), None);
        assert_eq!(
            package_version(&format!("{deps}[package]\nversion = '1.2.3' # release")),
            Some("1.2.3")
        );
        assert_eq!(package_version("[package]\nversion = \"invalid\""), None);
    }

    fn import(origin: &Path, version: &str, parent: &str) {
        let mut child = Command::new("git")
            .args(["fast-import", "--quiet"])
            .current_dir(origin)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let body = format!("[package]\nname = \"livedebug-quick\"\nversion = \"{version}\"\n");
        writeln!(child.stdin.take().unwrap(),"commit refs/heads/main\ncommitter Test <test@example.org> 1700000000 +0000\ndata {}\n{version}\n{parent}M 100644 inline desktop/Cargo.toml\ndata {}\n{body}\n", version.len(),body.len()).unwrap();
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn local_git_check_dirty_refusal_and_fast_forward() {
        let temp = Temp::new();
        git(&temp.0, &["init", "--bare", "-b", "main", "origin.git"]).unwrap();
        let origin = temp.0.join("origin.git");
        import(&origin, "1.0.0", "");
        git(&temp.0, &["clone", "origin.git", "work"]).unwrap();
        let root = temp.0.join("work");
        assert_eq!(detect_install_mode(&root), "git");
        let before = git(&root, &["rev-parse", "HEAD"]).unwrap();
        import(&origin, "1.1.0", "from refs/heads/main^0\n");
        let check = check_update(&root, false, "", || panic!("unexpected fallback"));
        assert_eq!(check["behind_commits"], 1);
        assert_eq!(check["can_apply"], true);
        assert!(check["latest"].as_str().unwrap().starts_with("1.1.0@"));
        assert_eq!(git(&root, &["rev-parse", "origin/main"]).unwrap(), before);
        assert!(!root.join(".git/FETCH_HEAD").exists());
        let local = root.join("local.txt");
        fs::write(&local, "keep").unwrap();
        let err = apply_update(&root).unwrap_err();
        assert!(err.contains("未提交") && err.contains(RELEASES_URL));
        assert_eq!(fs::read_to_string(&local).unwrap(), "keep");
        assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), before);
        fs::remove_file(local).unwrap();
        let result = apply_update(&root).unwrap();
        assert_eq!(result["needs_restart"], true);
        assert_eq!(
            git(&root, &["rev-parse", "HEAD"]).unwrap(),
            git(&origin, &["rev-parse", "HEAD"]).unwrap()
        );
        assert_eq!(check_git(&root).unwrap()["has_update"], false);
        assert_eq!(apply_update(&root).unwrap()["needs_restart"], false);
    }

    fn finish(job: &mut Job) -> Value {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let result: Value = serde_json::from_str(&job.poll(Value::Null)).unwrap();
            if result["state"] != "running" {
                return result;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn async_lifecycle() {
        let mut job = Job::default();
        assert_eq!(job.poll(check_state(false)), check_state(false).to_string());
        let temp = Temp::new();
        let running = job.start(check_state(true), move || {
            Ok(check_update(&temp.0, true, "", mock_release))
        });
        assert_eq!(
            serde_json::from_str::<Value>(&running).unwrap()["state"],
            "running"
        );
        assert_eq!(
            job.start(check_state(false), || panic!("duplicate")),
            running
        );
        let done = finish(&mut job);
        assert_eq!(done["state"], "done");
        assert_eq!(done["has_update"], true);
        assert_eq!(job.poll(Value::Null), done.to_string());
        job.start(apply_state(), || Err("拒绝更新".into()));
        let error = finish(&mut job);
        assert_eq!(error["state"], "error");
        assert_eq!(error["message"], "拒绝更新");
        assert_eq!(error["needs_restart"], false);
    }
}
