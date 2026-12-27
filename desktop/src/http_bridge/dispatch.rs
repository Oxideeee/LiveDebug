// Prepare immutable controller programs on the HTTP worker before handing them to Qt.
// The Qt thread owns Recording and the controller hub exclusively.
use super::*;
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Mutex};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Dispatcher {
    queue: Mutex<Queue>,
}
#[derive(Default)]
struct Queue {
    closed: bool,
    workers: Vec<(
        std::sync::Weak<crate::stream::injection::Status>,
        crate::stream::MemoryPort,
    )>,
    next: u64,
    stop_generation: u64,
    requests: VecDeque<Request>,
    waiting: HashMap<u64, mpsc::Sender<Value>>,
    completed: VecDeque<Value>,
}
pub(super) struct Request {
    pub id: u64,
    pub command: String,
    pub args: Value,
    pub deadline: Instant,
    pub stop_generation: u64,
    pub injector: Option<ai_engine::InternalInjectorBinding>,
}
pub(super) fn error(e: impl ToString) -> Value {
    json!({"ok":false,"error":e.to_string()})
}

pub(super) fn specs() -> &'static Value {
    static SPECS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SPECS.get_or_init(|| serde_json::from_str(include_str!("tools.json")).unwrap())
}
fn canonical(name: &str) -> &str {
    specs()
        .as_array()
        .unwrap()
        .iter()
        .find(|s| {
            s["name"] == name
                || s["aliases"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == name))
        })
        .and_then(|s| s["name"].as_str())
        .unwrap_or(name)
}
impl Queue {
    fn stop_workers(&mut self) {
        for (weak, port) in self.workers.drain(..) {
            if let Some(status) = weak.upgrade() {
                status.valid.store(false, Ordering::Release);
                port.wake_injectors();
            }
        }
    }
}
impl Dispatcher {
    pub fn install(
        &self,
        port: crate::stream::MemoryPort,
        job: crate::stream::injection::Job,
    ) -> Result<(), String> {
        let mut q = self.queue.lock().unwrap();
        if q.closed || q.requests.iter().any(|r| r.command == "ld_emergency_stop") {
            return Err("injection cancelled by emergency stop".into());
        }
        q.workers.retain(|(weak, _)| weak.strong_count() > 0);
        let weak = Arc::downgrade(&job.status);
        port.inject(job)?;
        q.workers.push((weak, port));
        Ok(())
    }
    pub fn cancel_injections(&self) {
        let mut q = self.queue.lock().unwrap();
        q.stop_generation += 1;
        q.stop_workers();
    }
    pub fn stop_generation(&self) -> u64 {
        self.queue.lock().unwrap().stop_generation
    }
    pub fn close(&self) {
        let mut q = self.queue.lock().unwrap();
        q.closed = true;
        q.requests.clear();
        q.waiting.clear();
    }
    pub fn take_emergency(&self) -> Option<u64> {
        let mut q = self.queue.lock().unwrap();
        if q.requests.front()?.command == "ld_emergency_stop" {
            return q.requests.pop_front().map(|r| r.id);
        }
        None
    }
    pub fn take(&self) -> Option<Request> {
        let mut q = self.queue.lock().unwrap();
        while let Some(r) = q.requests.pop_front() {
            if r.deadline > Instant::now() && q.waiting.contains_key(&r.id) {
                return Some(r);
            }
        }
        None
    }
    pub fn finish(&self, id: u64, v: Value) {
        if let Some(tx) = self.queue.lock().unwrap().waiting.remove(&id) {
            let _ = tx.send(v);
        }
    }
    pub fn take_log(&self) -> Option<Value> {
        self.queue.lock().unwrap().completed.pop_front()
    }
    pub(super) fn call(&self, name: &str, args: &Value) -> Value {
        let name = canonical(name);
        let result = self.request(name, args);
        // Only the completed request knows whether an asynchronous read/write succeeded.
        // Summarize arrays by length to keep payloads and memory data out of the log.
        let summary = args
            .as_object()
            .into_iter()
            .flatten()
            .take(5)
            .map(|(key, v)| {
                let value = if key == "code" {
                    "[源码]".to_owned()
                } else {
                    match v {
                        Value::Array(a) => format!("[{}]", a.len()),
                        Value::Object(o) => format!("{{{}}}", o.len()),
                        Value::String(s) => s.chars().take(48).collect(),
                        _ => v.to_string(),
                    }
                };
                format!("{}={value}", key.chars().take(32).collect::<String>())
            })
            .collect::<Vec<_>>()
            .join(", ");
        let ok = result["ok"] == true;
        if matches!(name, "ld_write_vars" | "ld_probe_control" | "ld_apply_tuning" | "ld_rollback_tuning" | "ld_inject_signal" | "ld_emergency_stop" | "ld_bind_external_policy" | "ld_manage_versions" | "ld_restore_version") {
            crate::audit::record("MCP", name, json!({"scope":summary,"writes":args["writes"],"ok":ok,"error":result["error"],"items":result["items"],"pending":result["pending"]}));
        }
        let status = if ok {
            "成功".to_owned()
        } else {
            format!(
                "失败 · {}",
                result["error"]
                    .as_str()
                    .unwrap_or("工具调用失败")
                    .chars()
                    .take(180)
                    .collect::<String>()
            )
        };
        let log = format!(
            "{}({summary}) · {status}",
            name.chars().take(64).collect::<String>()
        );
        let mut q = self.queue.lock().unwrap();
        if q.completed.len() >= 500 {
            q.completed.pop_front();
        }
        q.completed
            .push_back(json!({"log":log,"level":if ok {"ok"} else {"error"}}));
        result
    }
    fn request(&self, name: &str, args: &Value) -> Value {
        if name == "ld_batch" {
            let Some(commands) = args["commands"].as_array() else {
                return error("expected commands");
            };
            let results: Vec<_> = commands
                .iter()
                .take(32)
                .map(|v| {
                    let sub = canonical(v["command"].as_str().or(v["name"].as_str()).unwrap_or(""));
                    let mut res = if sub == "ld_batch" {
                        error("nested batch forbidden")
                    } else {
                        self.call(sub, &v["args"])
                    };
                    res["command"] = json!(sub);
                    res
                })
                .collect();
            return json!({"ok":results.iter().all(|v|v["ok"]==true),"count":results.len(),"results":results});
        }
        if name != "ld_emergency_stop" && !args.is_null() && !args.is_object() {
            return error("expected arguments object");
        }
        if name.starts_with('_') {
            return error("private operation");
        }
        if matches!(
            name,
            "ld_compile_algorithm" | "ld_test_algorithm" | "ld_compare_algorithm"
        ) {
            return algorithms::run(self, name, args).unwrap_or_else(error);
        }
        self.enqueue(name, args)
    }
    pub(super) fn enqueue(&self, name: &str, args: &Value) -> Value {
        // A slow model load must not restart an injector after emergency stop.
        let stop_generation = self.stop_generation();
        let injector = if name == "ld_inject_signal"
            && matches!(
                args["params"].get("kind").unwrap_or(&args["kind"]).as_str(),
                Some("mlp" | "expr")
            )
            && !matches!(args["action"].as_str(), Some("list" | "remove" | "stop"))
        {
            match ai_engine::Binding::parse(args, false)
                .and_then(|b| ai_engine::InternalInjectorBinding::new(b, args, 0.))
            {
                Ok(i) => Some(i),
                Err(e) => return error(e),
            }
        } else {
            None
        };
        let (tx, rx) = mpsc::channel();
        let timeout = Duration::from_secs(5);
        let id = {
            let mut q = self.queue.lock().unwrap();
            if q.closed {
                return error("bridge stopped");
            }
            if q.waiting.len() >= 128 && name != "ld_emergency_stop" {
                return error("bridge busy");
            }
            q.next += 1;
            let id = q.next;
            q.waiting.insert(id, tx);
            let req = Request {
                stop_generation,
                injector,
                id,
                command: name.into(),
                args: if args.is_null() {
                    json!({})
                } else {
                    args.clone()
                },
                deadline: Instant::now() + timeout,
            };
            if name == "ld_emergency_stop" {
                q.stop_workers();
                q.requests.push_front(req)
            } else {
                q.requests.push_back(req)
            }
            id
        };
        rx.recv_timeout(timeout).unwrap_or_else(|e| {
            let mut q = self.queue.lock().unwrap();
            q.waiting.remove(&id);
            q.requests.retain(|r| r.id != id);
            if q.closed {
                error("bridge stopped")
            } else {
                error(e)
            }
        })
    }
    pub(super) fn rpc(&self, req: Value) -> Option<Value> {
        if req["jsonrpc"] != "2.0"
            || !req["id"].is_null() && !req["id"].is_string() && !req["id"].is_number()
            || !matches!(req["method"].as_str(), Some("tools/call" | "tools/list"))
        {
            return mcp::reply(&Value::Null, &mcp::Code::default(), None, req);
        }
        let id = req.get("id")?;
        let p = &req["params"];
        let result = if req["method"] == "tools/list" {
            json!({"tools":specs()})
        } else {
            let out = self.call(p["name"].as_str().unwrap_or(""), &p["arguments"]);
            json!({"content":[{"type":"text","text":out.to_string()}],"isError":out["ok"]==false})
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_tool_logs_include_result_and_bounded_argument_summary() {
        let d = Dispatcher::default();
        let _ = d.call("ld_batch", &json!({"commands":[]}));
        let log = d.take_log().unwrap();
        assert_eq!(log["level"], "ok");
        assert_eq!(log["log"], "ld_batch(commands=[0]) · 成功");
        d.close();
        let _ = d.call(
            "ld_write_vars",
            &json!({"writes":[{"name":"motor","value":2}]}),
        );
        let log = d.take_log().unwrap();
        assert_eq!(log["level"], "error");
        assert_eq!(
            log["log"],
            "ld_write_vars(writes=[1]) · 失败 · bridge stopped"
        );
        assert!(d.take_log().is_none());
    }
}
