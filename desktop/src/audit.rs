//! Bounded, process-wide operation journal. Never wait for storage in the sampling path.
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::Write,
    sync::{mpsc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
struct Log {
    rows: VecDeque<Value>,
    lost: u64,
}
static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
fn log() -> &'static Mutex<Log> {
    LOG.get_or_init(Default::default)
}
fn writer() -> &'static mpsc::SyncSender<Value> {
    static OUT: OnceLock<mpsc::SyncSender<Value>> = OnceLock::new();
    OUT.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Value>(1024);
        let _ = std::thread::Builder::new()
            .name("audit".into())
            .spawn(move || {
                let path = crate::config::config_path().with_file_name("operations.jsonl");
                for row in rx {
                    let append = || -> std::io::Result<()> {
                        if let Some(p) = path.parent() {
                            std::fs::create_dir_all(p)?;
                        }
                        if path.metadata().is_ok_and(|m| m.len() > 8 * 1024 * 1024) {
                            std::fs::rename(&path, path.with_extension("previous"))?;
                        }
                        let mut file = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&path)?;
                        file.write_all(format!("{row}\n").as_bytes())
                    };
                    if append().is_err() {
                        log().lock().unwrap().lost += 1;
                    }
                }
            });
        tx
    })
}
pub fn record(actor: &str, op: &str, detail: Value) {
    let mut row = json!({"time":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),"actor":actor,"operation":op,"detail":detail});
    if row.to_string().len() > 32768 {
        row["detail"] = json!({"truncated":true,"ok":row["detail"]["ok"]});
    }
    let mut l = log().lock().unwrap();
    if l.rows.len() >= 500 {
        l.rows.pop_back();
    }
    if !cfg!(test) && writer().try_send(row.clone()).is_err() {
        l.lost += 1;
    }
    l.rows.push_front(row);
}
pub fn recent(limit: usize) -> Value {
    let l = log().lock().unwrap();
    json!({"ok":true,"lost":l.lost,"items":l.rows.iter().take(limit.min(500)).collect::<Vec<_>>()})
}
pub fn manual(op: &str, params: Value, result: Result<(), String>) -> Result<(), String> {
    record(
        "桌面",
        op,
        json!({"request":params,"ok":result.is_ok(),"error":result.as_ref().err()}),
    );
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn denied_is_visible() {
        assert!(manual("test denied", json!({"addr":42}), Err("locked".into())).is_err());
        assert!(recent(500)["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["operation"] == "test denied" && r["detail"]["ok"] == false));
    }
}
