//! No shell, host Python packages, home, device, network or writable host mount.
//! One interpreter per calculation instance. Bound each reply and reap on drop.
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    os::fd::OwnedFd,
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub(crate) struct Python {
    child: Child,
    io: UnixStream,
    outputs: usize,
    reset: bool,
}

impl Drop for Python {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Python {
    pub fn new(spec: &Value) -> Result<Self, String> {
        let exe = Path::new("/usr/bin/python3")
            .canonicalize()
            .map_err(|_| "未安装系统 Python 3")?;
        let version = exe.file_name().ok_or("找不到 Python")?;
        let lib = Path::new("/usr/lib").join(version);
        if !lib.join("encodings").is_dir() {
            return Err("找不到系统 Python 3 标准库".into());
        }
        let mut cmd = Command::new("/usr/bin/prlimit");
        cmd.env_clear().current_dir("/").args([
            "--as=134217728",
            "--core=0",
            "--fsize=0",
            "--nofile=64",
            "--",
            "/usr/bin/bwrap",
            "--die-with-parent",
            "--unshare-all",
            "--new-session",
            "--cap-drop",
            "ALL",
        ]);
        let deps = Command::new("/usr/bin/ldd")
            .env_clear()
            .env("PATH", "/usr/bin")
            .arg(&exe)
            .output()
            .map_err(super::err)?;
        if !deps.status.success() {
            return Err("无法解析 Python 依赖库".into());
        }
        for line in String::from_utf8_lossy(&deps.stdout).lines() {
            if let Some(file) = line.split_whitespace().find(|s| s.starts_with('/')) {
                cmd.args(["--ro-bind", file, file]);
            }
        }
        cmd.arg("--ro-bind")
            .arg(&lib)
            .arg(&lib)
            .arg("--ro-bind")
            .arg(&exe)
            .arg(&exe)
            .args(["--remount-ro", "/"])
            .arg(&exe)
            .args([
                "-I",
                "-S",
                "-B",
                "-u",
                "-X",
                "utf8",
                "-c",
                include_str!("runner.py"),
            ]);
        let (io, peer) = UnixStream::pair().map_err(super::err)?;
        io.set_write_timeout(Some(Duration::from_millis(100)))
            .map_err(super::err)?;
        let input: OwnedFd = peer.try_clone().map_err(super::err)?.into();
        let output: OwnedFd = peer.into();
        let child = cmd
            .stdin(Stdio::from(input))
            .stdout(Stdio::from(output))
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!("无法启动 Python 隔离环境，请检查 Bubblewrap 和 util-linux · {e}")
            })?;
        drop(cmd);
        let mut runner = Self {
            child,
            io,
            outputs: spec["outputs"].as_array().unwrap().len(),
            reset: false,
        };
        let init = json!({"code":spec["code"],"inputs":spec["inputs"],"outputs":spec["outputs"],"params":spec["params"]});
        runner.request(init, 500)?;
        Ok(runner)
    }
    fn request(&mut self, request: Value, ms: u64) -> Result<Vec<f64>, String> {
        let deadline = Instant::now() + Duration::from_millis(ms);
        writeln!(self.io, "{request}").map_err(super::err)?;
        let mut bytes = [0u8; 4096];
        let mut used = 0;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("Python 执行超时".into());
            }
            self.io
                .set_read_timeout(Some(remaining))
                .map_err(super::err)?;
            let n = self
                .io
                .read(&mut bytes[used..])
                .map_err(|_| "Python 超时或隔离进程异常")?;
            if n == 0 {
                return Err("Python 隔离进程退出，请检查 Bubblewrap、用户命名空间和资源限制".into());
            }
            used += n;
            if bytes[used - 1] == b'\n' {
                break;
            }
            if used == bytes.len() {
                return Err("Python 输出过长".into());
            }
        }
        if let Ok(error) = serde_json::from_slice::<String>(&bytes[..used]) {
            return Err(error);
        }
        serde_json::from_slice(&bytes[..used]).map_err(super::err)
    }
    pub fn reset(&mut self) {
        self.reset = true
    }
    pub fn step(&mut self, t: f64, dt: f64, inputs: &[f64]) -> Result<Vec<f64>, String> {
        let reset = std::mem::take(&mut self.reset);
        let values = self.request(json!([t, dt, inputs, reset]), 50)?;
        if values.len() != self.outputs || !values.iter().all(|x| x.is_finite()) {
            return Err("Python 输出无效".into());
        }
        Ok(values)
    }
}
