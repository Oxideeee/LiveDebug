mod wave;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, SystemTime},
};

#[derive(Default)]
struct Frame {
    count: u64,
    t: f64,
    ts: f64,
    values: Arc<[f64]>,
    discarded_through: Option<f64>,
    history: std::collections::VecDeque<(f64, Arc<[f64]>)>,
    error: String,
}
#[derive(Default)]
struct Shared {
    frame: Mutex<Frame>,
    changed: Condvar,
    stop: AtomicBool,
}
pub struct Live {
    shared: Arc<Shared>,
    worker: Option<thread::JoinHandle<()>>,
    demo: bool,
}
impl Drop for Live {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Live {
    pub fn start(stream: crate::stream::Stream, demo: bool) -> Self {
        let shared = Arc::new(Shared::default());
        let worker_state = shared.clone();
        let worker = thread::spawn(move || {
            let state = worker_state;
            while !state.stop.load(Ordering::Acquire) {
                let result = match stream.frames.recv_timeout(Duration::from_millis(50)) {
                    Ok(frame) => frame,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => Err("sample stream closed".into()),
                };
                let mut f = state.frame.lock().unwrap();
                match result {
                    Ok((_, t, values)) => {
                        f.count += 1;
                        f.t = t;
                        f.ts = SystemTime::now()
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs_f64();
                        f.values = values.into();
                        let row = f.values.clone();
                        while f.history.len() >= 65536
                            || f.history.front().is_some_and(|r| r.0 < t - 60.)
                        {
                            f.discarded_through = f.history.pop_front().map(|row| row.0);
                        }
                        f.history.push_back((t, row));
                    }
                    Err(error) => f.error = error,
                }
                state.changed.notify_all();
                if !f.error.is_empty() {
                    break;
                }
            }
        });
        Self {
            shared,
            worker: Some(worker),
            demo,
        }
    }
    pub fn state(&self, mut result: Value) -> Value {
        let f = self.shared.frame.lock().unwrap();
        let running = f.count > 0 && f.error.is_empty();
        result["offline"] = json!(false);
        result["simulated"] = json!(self.demo);
        result["running"] = json!(running);
        result["connected"] = json!(running && !self.demo);
        result["samples"] = json!(f.count);
        result["stream_error"] = json!(f.error);
        result
    }
    pub fn snapshot(&self, data: &Value, a: &Value) -> Value {
        let f = self.shared.frame.lock().unwrap();
        let last = f.count;
        let fresh = a["fresh"] != false;
        let (f, timeout) = self
            .shared
            .changed
            .wait_timeout_while(f, Duration::from_secs(2), |f| {
                f.error.is_empty() && (f.count == 0 || (fresh && f.count == last))
            })
            .unwrap();
        if !f.error.is_empty() {
            return json!({"ok":false,"error":f.error});
        }
        if timeout.timed_out() {
            return json!({"ok":false,"error":"sample timeout"});
        }
        let (count, t, ts, frame) = (f.count, f.t, f.ts, f.values.clone());
        drop(f);
        let names: Vec<_> = a["names"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let all = a["include_watch"].as_bool().unwrap_or(names.is_empty());
        let mut values = json!({});
        let mut errors = json!({});
        let mut offset = 0;
        for w in data["profile"]["watch"].as_array().unwrap() {
            let name = w["name"].as_str().unwrap();
            let end = offset + w["count"].as_u64().unwrap_or(1) as usize;
            let Some(slice) = frame.get(offset..end) else {
                return json!({"ok":false,"error":"invalid sample width"});
            };
            offset = end;
            if !all && !names.contains(&name) {
                continue;
            }
            let formatted = slice
                .iter()
                .map(f64::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            values[name] = json!({"values":slice,"formatted":formatted,"dtype":w["dtype"],"addr":w["addr"],"source":if self.demo{"demo"}else{"watch_cache"},"samples":count,"last_t":t});
        }
        for name in names {
            if values.get(name).is_none() {
                errors[name] = json!("未在启动工程监视列表中");
            }
        }
        json!({"ok":true,"ts":ts,"values":values,"errors":errors,"simulated":self.demo})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::Stream;
    #[test]
    fn grouped_frames_and_named_selection() {
        let live = Live::start(Stream::spawn(|_| Ok(vec![1., 2., 3.])), true);
        let data = json!({"profile":{"watch":[{"name":"v","count":2},{"name":"x"}]}});
        let first = live.snapshot(&data, &json!({"names":["x","missing"]}));
        assert_eq!(first["values"]["x"]["values"], json!([3.0]));
        assert!(first["values"].get("v").is_none());
        assert!(first["errors"]["missing"].is_string());
        let second = live.snapshot(&data, &json!({"names":["x"],"include_watch":true}));
        assert_eq!(second["values"]["v"]["values"], json!([1.0, 2.0]));
        assert!(
            second["values"]["x"]["samples"].as_u64() > first["values"]["x"]["samples"].as_u64()
        );
        assert_eq!(live.state(json!({}))["connected"], false);
    }
    #[test]
    fn stream_error_reaches_client() {
        let live = Live::start(Stream::spawn(|_| Err("probe disconnected".into())), false);
        let result = live.snapshot(&json!({}), &json!({}));
        assert_eq!(result["error"], "probe disconnected");
        assert_eq!(live.state(json!({}))["running"], false);
    }
}
