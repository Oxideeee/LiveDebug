use serde_json::Value;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

fn config_dir() -> io::Result<PathBuf> {
    let env = |name| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = env("XDG_CONFIG_HOME")
        .or_else(|| env("HOME").map(|home| home.join(".config")))
        .ok_or_else(|| io::Error::other("missing config directory"))?;
    Ok(base.join("live_debug"))
}

fn read(dir: &Path) -> io::Result<Vec<String>> {
    let value: Value = match File::open(dir.join("quick-recent.json")) {
        Ok(file) => serde_json::from_reader(file)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let legacy: Value = File::open(dir.join("config.json"))
                .ok()
                .and_then(|f| serde_json::from_reader(f).ok())
                .unwrap_or_default();
            legacy["recent_projects"].clone()
        }
        Err(e) => return Err(e),
    };
    let mut paths = Vec::new();
    for raw in value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let path = Path::new(raw);
        if path.is_absolute()
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("livedebug"))
            && !paths.iter().any(|s| s == raw)
        {
            paths.push(raw.to_owned());
            if paths.len() == 10 {
                break;
            }
        }
    }
    Ok(paths)
}

fn update(dir: &Path, action: &str, path: &str) -> io::Result<Vec<String>> {
    if action == "list" {
        return read(dir);
    }
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("quick-recent.lock"))?;
    lock.lock()?;
    let mut paths = if action == "clear" {
        vec![]
    } else {
        read(dir)?
    };
    match action {
        "clear" => {}
        "remove" => paths.retain(|p| p != path),
        "add" => {
            let file = Path::new(path);
            if !file
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("livedebug"))
            {
                return Ok(paths);
            }
            let resolved = file.canonicalize()?.to_string_lossy().into_owned();
            paths.retain(|p| p != &resolved && p != path);
            paths.insert(0, resolved);
            paths.truncate(10);
        }
        _ => return Err(io::Error::other("unknown history action")),
    }
    let tmp = dir.join(format!("quick-recent.{}.tmp", std::process::id()));
    let mut options = File::options();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let result = (|| -> io::Result<()> {
        file.write_all(&serde_json::to_vec(&paths)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, dir.join("quick-recent.json"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    Ok(paths)
}

pub fn recent_projects(action: &str, path: &str) -> io::Result<Vec<String>> {
    update(&config_dir()?, action, path)
}

#[test]
fn concurrent_history_import_removal_and_clear() {
    let dir = std::env::temp_dir().join(format!("ld-history-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let old = dir.join("已移走.livedebug");
    let legacy =
        serde_json::json!({"recent_projects":[old,old,"relative.livedebug",false]}).to_string();
    fs::write(dir.join("config.json"), &legacy).unwrap();
    assert_eq!(read(&dir).unwrap().len(), 1);
    std::thread::scope(|scope| {
        for i in 0..9 {
            let base = &dir;
            scope.spawn(move || {
                let p = base.join(format!("{i}.livedebug"));
                File::create_new(&p).unwrap();
                update(base, "add", p.to_str().unwrap()).unwrap();
            });
        }
    });
    assert_eq!(read(&dir).unwrap().len(), 10);
    let first = dir.join("1.livedebug");
    let paths = update(&dir, "add", first.to_str().unwrap()).unwrap();
    assert_eq!(paths.len(), 10);
    assert_eq!(Path::new(&paths[0]), first);
    assert_eq!(
        update(&dir, "remove", old.to_str().unwrap()).unwrap().len(),
        9
    );
    update(&dir, "clear", "").unwrap();
    assert!(read(&dir).unwrap().is_empty());
    assert!(first.exists());
    assert_eq!(fs::read_to_string(dir.join("config.json")).unwrap(), legacy);
    fs::remove_dir_all(dir).unwrap();
}
