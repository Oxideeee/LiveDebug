//! The GUI only copies frames into bounded batches. Compression, quota checks,
//! recovery scans and exports are always performed off the GUI thread.
mod store;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn root() -> Result<PathBuf> {
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .ok_or("找不到用户数据目录")?;
    Ok(dir.join("LiveDebug/sessions"))
}

pub fn session_request(request: &str) -> String {
    let result = (|| store::request(&root()?, &serde_json::from_str(request)?))();
    result
        .unwrap_or_else(|e| json!({"ok":false,"error":e.to_string()}))
        .to_string()
}

#[derive(Clone, Copy, PartialEq)]
struct Policy {
    limit: u64,
    days: u64,
}
struct Block {
    analysis: Value,
    label: String,
    names: Vec<String>,
    policy: Policy,
    data: Vec<u8>,
    rows: u64,
    start: f64,
    end: f64,
}
enum Job {
    Save(Block),
    End,
    Clean(Policy),
}
struct Worker {
    tx: mpsc::SyncSender<Job>,
    handle: std::thread::JoinHandle<()>,
}
fn spawn(dir: PathBuf, error: mpsc::Sender<String>) -> std::io::Result<Worker> {
    let (tx, rx) = mpsc::sync_channel(8);
    let handle = std::thread::Builder::new()
        .name("session-cache".into())
        .spawn(move || {
            let mut current = None;
            let mut failed = false;
            while let Ok(job) = rx.recv() {
                let result = match job {
                    Job::Save(b) if !failed => store::append(&dir, &mut current, b),
                    Job::Save(_) => continue,
                    Job::Clean(policy) => store::cleanup(&dir, &policy),
                    Job::End => {
                        failed = false;
                        current.take().map_or(Ok(()), store::Writer::finish)
                    }
                };
                if let Err(e) = result {
                    current = None;
                    failed = true;
                    let _ = error.send(format!("自动缓存暂停 · {e}"));
                }
            }
            if let Some(w) = current {
                let _ = w.finish();
            }
        })?;
    Ok(Worker { tx, handle })
}

#[derive(Default)]
pub(crate) struct Cache {
    analysis: Value,
    worker: Option<Worker>,
    errors: Option<mpsc::Receiver<String>>,
    policy: Option<Policy>,
    block: Option<Block>,
    since: Option<Instant>,
    next: u64,
    paused: bool,
    warning: String,
    label: String,
}
impl Cache {
    pub(crate) fn set_analysis(&mut self, analysis: &Value) {
        if self.analysis != *analysis {
            if self.next > 0 {
                self.finish();
            }
            self.analysis = analysis.clone();
        }
    }
    fn start(&mut self, dir: PathBuf, policy: Policy) -> Result<()> {
        self.finish();
        self.policy = Some(policy);
        if self.worker.is_none() {
            let (error, rx) = mpsc::channel();
            self.worker = Some(spawn(dir, error)?);
            self.errors = Some(rx);
        }
        self.send(Job::Clean(policy));
        Ok(())
    }
    fn send(&mut self, job: Job) {
        if let Some(w) = &self.worker {
            if w.tx.try_send(job).is_err() {
                self.paused = true;
                self.warning = "自动缓存暂停 · 写盘队列已满或工作线程退出".into();
            }
        }
    }
    fn check(&mut self) {
        if let Some(rx) = &self.errors {
            while let Ok(msg) = rx.try_recv() {
                self.warning = msg;
                self.paused = true;
                self.block = None;
            }
        }
    }
    pub(crate) fn finish(&mut self) {
        if let Some(b) = self.block.take() {
            self.send(Job::Save(b));
        }
        self.next = 0;
        self.paused = false;
        self.send(Job::End);
    }
    pub(crate) fn tick(&mut self) {
        self.check();
        if self.block.is_some()
            && self
                .since
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(1))
        {
            self.flush()
        }
    }
    fn flush(&mut self) {
        if let Some(b) = self.block.take() {
            self.send(Job::Save(b));
        }
    }
    pub(crate) fn push(
        &mut self,
        t: f64,
        y: &[f64],
        missing: u64,
        names: impl FnOnce() -> Vec<String>,
    ) {
        let Some(policy) = self.policy else { return };
        if self.paused || y.is_empty() {
            return;
        }
        if self.block.is_none() {
            let names = names();
            if names.len() != y.len() || y.len() > 65536 {
                self.warning = "自动缓存暂停 · 通道数量不匹配或过多".into();
                self.paused = true;
                return;
            }
            self.block = Some(Block {
                analysis: self.analysis.clone(),
                label: self.label.clone(),
                names,
                policy,
                data: Vec::new(),
                rows: 0,
                start: t,
                end: t,
            });
            self.since = Some(Instant::now());
        }
        let b = self.block.as_mut().unwrap();
        if b.names.len() != y.len() {
            self.warning = "自动缓存暂停 · 通道布局变化".into();
            self.paused = true;
            return;
        }
        if self.next > 0 {
            self.next += missing;
        }
        b.data.extend_from_slice(&self.next.to_le_bytes());
        self.next += 1;
        b.data.extend_from_slice(&t.to_le_bytes());
        for v in y {
            b.data.extend_from_slice(&v.to_le_bytes());
        }
        b.end = t;
        b.rows += 1;
        if b.rows >= 8192 || b.data.len() >= 1024 * 1024 || t - b.start >= 1. {
            self.flush()
        }
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        // Recording destruction at application exit is the only blocking drain.
        if let Some(Worker { tx, handle }) = self.worker.take() {
            if let Some(b) = self.block.take() {
                let _ = tx.send(Job::Save(b));
            }
            drop(tx);
            let _ = handle.join();
        }
    }
}
impl crate::Recording {
    pub fn configure_sessions(&mut self, enabled: bool, gb: f64, days: u32, label: &str) {
        let cache = &mut self.cache;
        cache.label = label.to_owned();
        let policy = Policy {
            limit: (gb.clamp(0.1, 100.) * 1e9) as u64,
            days: days.min(3650) as u64,
        };
        if !enabled {
            cache.finish();
            cache.policy = None;
        } else if let Err(e) = root().and_then(|dir| cache.start(dir, policy)) {
            cache.warning = format!("自动缓存不可用 · {e}");
        }
    }
    pub fn session_warning(&mut self) -> String {
        self.cache.check();
        std::mem::take(&mut self.cache.warning)
    }
}

#[cfg(test)]
mod analysis_tests {
    use super::*;
    #[test]
    fn cache_replay_restores_formula_without_materializing_columns() {
        let dir = std::env::temp_dir().join(format!(
            "ld-analysis-{}-{}",
            std::process::id(),
            store::now()
        ));
        let mut cache = Cache::default();
        let policy = Policy {
            limit: 100_000_000,
            days: 30,
        };
        cache.start(dir.clone(), policy).unwrap();
        let analysis = json!({"version":1,"math":[{"name":"double","expr":"2*A","inputs":["x"]}]});
        cache.set_analysis(&analysis);
        cache.push(0., &[1.], 0, || vec!["x".into()]);
        cache.push(0.1, &[2.], 2, || vec!["x".into()]);
        drop(cache);
        let list = store::request(&dir, &json!({"op":"list"})).unwrap();
        let item = &list["sessions"][0];
        assert_eq!(item["names"], json!(["x"]));
        let result = store::request(&dir, &json!({"op":"replay","id":item["id"]})).unwrap();
        assert_eq!(result["analysis"], analysis);
        let bytes = fs::read(result["path"].as_str().unwrap()).unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "Index,Time,x\n0,0,1\n3,0.1,2\n"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
