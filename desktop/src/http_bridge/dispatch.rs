// Only request metadata and one-shot senders cross the HTTP/Qt boundary.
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
    next: u64,
    requests: VecDeque<Request>,
    waiting: HashMap<u64, mpsc::Sender<Value>>,
}
pub(super) struct Request {
    pub id: u64,
    pub command: String,
    pub args: Value,
    pub deadline: Instant,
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
impl Dispatcher {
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
    pub(super) fn call(&self, name: &str, args: &Value) -> Value {
        let name = canonical(name);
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
