//! Localhost-only HTTP/JSON-RPC bridge (`127.0.0.1`) for Streamable HTTP MCP and external controller stepping.
use crate::{ai_engine, mcp};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};

const MAX_BODY_BYTES: usize = 1024 * 1024;

pub struct BridgeState {
    pub data: Value,
    pub code: mcp::Code,
    pub live: Option<mcp::Live>,
}

fn write_http_response(stream: &mut TcpStream, status: &str, body: &str) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream, state: &BridgeState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        write_http_response(
            &mut stream,
            "400 Bad Request",
            &json!({"ok": false, "error": "malformed request line"}).to_string(),
        );
        return;
    }
    let method = parts[0];
    let path = parts[1].split('?').next().unwrap_or(parts[1]);

    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        write_http_response(
            &mut stream,
            "413 Payload Too Large",
            &json!({"ok": false, "error": "request body exceeds 1MB"}).to_string(),
        );
        return;
    }
    let mut body_buf = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_buf).is_err() {
        write_http_response(
            &mut stream,
            "400 Bad Request",
            &json!({"ok": false, "error": "incomplete request body"}).to_string(),
        );
        return;
    }

    match (method, path) {
        ("GET", "/health") => {
            let payload = json!({
                "ok": true,
                "service": "livedebug-quick",
                "version": env!("CARGO_PKG_VERSION"),
                "live": state.live.is_some(),
            });
            write_http_response(&mut stream, "200 OK", &payload.to_string());
        }
        ("GET", "/state") => {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "ld_get_state", "arguments": {}}
            });
            let resp = mcp::reply(&state.data, &state.code, state.live.as_ref(), req);
            let inner = resp
                .as_ref()
                .and_then(|r| r["result"]["content"][0]["text"].as_str())
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| json!({"ok": false, "error": "state unavailable"}));
            write_http_response(&mut stream, "200 OK", &inner.to_string());
        }
        ("POST", "/mcp") => {
            let Ok(req) = serde_json::from_slice::<Value>(&body_buf) else {
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}).to_string(),
                );
                return;
            };
            match mcp::reply(&state.data, &state.code, state.live.as_ref(), req) {
                Some(resp) => write_http_response(&mut stream, "200 OK", &resp.to_string()),
                None => write_http_response(&mut stream, "202 Accepted", "{}"),
            }
        }
        ("POST", "/controller/step") => {
            let Ok(spec) = serde_json::from_slice::<Value>(&body_buf) else {
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    &json!({"ok": false, "error": "invalid JSON body"}).to_string(),
                );
                return;
            };
            let out = ai_engine::eval_shadow(&spec);
            write_http_response(&mut stream, "200 OK", &out.to_string());
        }
        _ => {
            write_http_response(
                &mut stream,
                "404 Not Found",
                &json!({"ok": false, "error": format!("unknown route {method} {path}")}).to_string(),
            );
        }
    }
}

/// Bind strictly to `127.0.0.1:port` and serve blocking until stopped.
pub fn serve_http(port: u16, state: BridgeState) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let shared = Arc::new(state);
    eprintln!(
        "LiveDebug HTTP/MCP bridge listening on http://127.0.0.1:{}",
        listener.local_addr()?.port()
    );
    for conn in listener.incoming().flatten() {
        let s = shared.clone();
        std::thread::spawn(move || handle_client(conn, &s));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// In-GUI stoppable HTTP / MCP bridge controller (1:1 Python AiBridgeDialog)
// ---------------------------------------------------------------------------
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};

#[derive(Default)]
struct GuiBridgeRuntime {
    running: bool,
    port: u16,
    allow_write: bool,
    stop_flag: Option<Arc<AtomicBool>>,
    injections: Vec<Value>,
    external_policies: Vec<String>,
    logs: Vec<String>,
}

fn gui_runtime() -> &'static Mutex<GuiBridgeRuntime> {
    static RT: OnceLock<Mutex<GuiBridgeRuntime>> = OnceLock::new();
    RT.get_or_init(|| Mutex::new(GuiBridgeRuntime::default()))
}

fn push_bridge_log(msg: impl Into<String>) {
    if let Ok(mut rt) = gui_runtime().lock() {
        rt.logs.push(msg.into());
        if rt.logs.len() > 80 {
            let excess = rt.logs.len() - 80;
            rt.logs.drain(0..excess);
        }
    }
}

fn handle_gui_client(mut stream: TcpStream, state: &BridgeState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        write_http_response(
            &mut stream,
            "400 Bad Request",
            &json!({"ok": false, "error": "malformed request line"}).to_string(),
        );
        return;
    }
    let method = parts[0];
    let path = parts[1].split('?').next().unwrap_or(parts[1]);
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        write_http_response(
            &mut stream,
            "413 Payload Too Large",
            &json!({"ok": false, "error": "body exceeds 1MB"}).to_string(),
        );
        return;
    }
    let mut body_buf = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_buf).is_err() {
        write_http_response(
            &mut stream,
            "400 Bad Request",
            &json!({"ok": false, "error": "incomplete body"}).to_string(),
        );
        return;
    }
    push_bridge_log(format!("{method} {path}"));
    match (method, path) {
        ("GET", "/health") => {
            write_http_response(
                &mut stream,
                "200 OK",
                &json!({"ok": true, "service": "livedebug-quick", "version": env!("CARGO_PKG_VERSION")}).to_string(),
            );
        }
        ("GET", "/schema") => {
            let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}});
            let resp = mcp::reply(&state.data, &state.code, state.live.as_ref(), req)
                .unwrap_or_else(|| json!({"ok": true}));
            write_http_response(&mut stream, "200 OK", &resp.to_string());
        }
        ("GET", "/state") => {
            let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"ld_get_state","arguments":{}}});
            let resp = mcp::reply(&state.data, &state.code, state.live.as_ref(), req);
            let inner = resp
                .as_ref()
                .and_then(|r| r["result"]["content"][0]["text"].as_str())
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| json!({"ok": true}));
            write_http_response(&mut stream, "200 OK", &inner.to_string());
        }
        ("POST", "/command") => {
            let Ok(body) = serde_json::from_slice::<Value>(&body_buf) else {
                write_http_response(&mut stream, "400 Bad Request", &json!({"ok": false, "error": "invalid JSON"}).to_string());
                return;
            };
            let cmd = body["command"].as_str().unwrap_or("");
            let args = body.get("args").cloned().unwrap_or_else(|| json!({}));
            if cmd == "ld_inject_signal" {
                if let Ok(mut rt) = gui_runtime().lock() {
                    rt.injections.push(args.clone());
                }
                push_bridge_log(format!("inject_signal: {}", args["id"].as_str().unwrap_or("sig")));
                write_http_response(&mut stream, "200 OK", &json!({"ok": true, "injected": args}).to_string());
                return;
            }
            if cmd == "ld_emergency_stop" {
                if let Ok(mut rt) = gui_runtime().lock() {
                    rt.injections.clear();
                    rt.external_policies.clear();
                }
                push_bridge_log("EMERGENCY STOP: cleared all injections");
                write_http_response(&mut stream, "200 OK", &json!({"ok": true, "stopped": true}).to_string());
                return;
            }
            let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":cmd,"arguments":args}});
            let resp = mcp::reply(&state.data, &state.code, state.live.as_ref(), req);
            let out = resp
                .as_ref()
                .and_then(|r| r["result"]["content"][0]["text"].as_str())
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| json!({"ok": false, "error": format!("unsupported command: {cmd}")}));
            write_http_response(&mut stream, "200 OK", &out.to_string());
        }
        ("POST", "/mcp") => {
            let Ok(req) = serde_json::from_slice::<Value>(&body_buf) else {
                write_http_response(&mut stream, "400 Bad Request", &json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}).to_string());
                return;
            };
            match mcp::reply(&state.data, &state.code, state.live.as_ref(), req) {
                Some(resp) => write_http_response(&mut stream, "200 OK", &resp.to_string()),
                None => write_http_response(&mut stream, "202 Accepted", "{}"),
            }
        }
        ("POST", "/controller/step") => {
            let Ok(spec) = serde_json::from_slice::<Value>(&body_buf) else {
                write_http_response(&mut stream, "400 Bad Request", &json!({"ok": false, "error": "invalid JSON"}).to_string());
                return;
            };
            if let Some(id) = spec["id"].as_str() {
                if let Ok(mut rt) = gui_runtime().lock() {
                    if !rt.external_policies.iter().any(|x| x == id) {
                        rt.external_policies.push(id.to_owned());
                    }
                }
            }
            let out = ai_engine::eval_shadow(&spec);
            write_http_response(&mut stream, "200 OK", &out.to_string());
        }
        _ => {
            write_http_response(&mut stream, "404 Not Found", &json!({"ok": false, "error": format!("unknown route {method} {path}")}).to_string());
        }
    }
}

pub fn gui_bridge_start(port: u16, project_json: &str, allow_write: bool) -> String {
    gui_bridge_stop();
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => return json!({"ok": false, "error": format!("绑定 127.0.0.1:{port} 失败: {e}")}).to_string(),
    };
    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let _ = listener.set_nonblocking(true);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let data: Value = serde_json::from_str(project_json).unwrap_or_else(|_| json!({"profile":{"target":{},"watch":[],"windows":[]},"symbols":[]}));
    let state = Arc::new(BridgeState {
        data,
        code: mcp::Code::default(),
        live: None,
    });
    {
        if let Ok(mut rt) = gui_runtime().lock() {
            rt.running = true;
            rt.port = bound_port;
            rt.allow_write = allow_write;
            rt.stop_flag = Some(stop_flag.clone());
            rt.logs.push(format!("AI 网桥已启动 · http://127.0.0.1:{bound_port} (MCP: /mcp)"));
        }
    }
    std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let s = state.clone();
                    std::thread::spawn(move || handle_gui_client(stream, &s));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });
    gui_bridge_status()
}

pub fn gui_bridge_stop() -> String {
    if let Ok(mut rt) = gui_runtime().lock() {
        if let Some(flag) = rt.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if rt.running {
            rt.logs.push("AI 网桥已停止".into());
        }
        rt.running = false;
    }
    gui_bridge_status()
}

pub fn gui_bridge_set_write(allow_write: bool) -> String {
    if let Ok(mut rt) = gui_runtime().lock() {
        rt.allow_write = allow_write;
        rt.logs.push(if allow_write {
            "已解锁方案 X: 允许 AI 写入目标内存与内核控制".into()
        } else {
            "已切回只读 + 影子模式".into()
        });
    }
    gui_bridge_status()
}

pub fn gui_bridge_inject_shadow() -> String {
    if let Ok(mut rt) = gui_runtime().lock() {
        let id = format!("ref_sine_{}", rt.injections.len() + 1);
        rt.injections.push(json!({"id": id, "kind": "sine", "mode": "shadow", "amp": 0.8, "freq_hz": 2.0}));
        rt.logs.push(format!("已插入影子波形示例: {id} (2.0 Hz 正弦波，不修改 MCU 内存)"));
    }
    gui_bridge_status()
}

pub fn gui_bridge_emergency_stop() -> String {
    if let Ok(mut rt) = gui_runtime().lock() {
        let n = rt.injections.len() + rt.external_policies.len();
        rt.injections.clear();
        rt.external_policies.clear();
        rt.logs.push(format!("■ 急停全部注入: 已停止 {n} 路注入与外部策略"));
    }
    gui_bridge_status()
}

pub fn gui_bridge_status() -> String {
    if let Ok(rt) = gui_runtime().lock() {
        json!({
            "ok": true,
            "running": rt.running,
            "port": if rt.port == 0 { 8770 } else { rt.port },
            "allow_write": rt.allow_write,
            "injection_count": rt.injections.len(),
            "external_count": rt.external_policies.len(),
            "logs": rt.logs,
        })
        .to_string()
    } else {
        json!({"ok": false, "running": false}).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send_raw(addr: std::net::SocketAddr, req: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        s.flush().unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn localhost_http_bridge_serves_health_state_mcp_and_controller_step() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let shared = Arc::new(BridgeState {
            data: json!({
                "profile": {
                    "target": {"device": "STM32F407IG", "elf": ""},
                    "watch": [],
                    "windows": []
                },
                "symbols": []
            }),
            code: mcp::Code::default(),
            live: None,
        });
        let srv = shared.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().take(4).flatten() {
                handle_client(conn, &srv);
            }
        });

        let health = send_raw(addr, "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(health.starts_with("HTTP/1.1 200 OK"));
        assert!(health.contains("\"livedebug-quick\""));

        let st = send_raw(addr, "GET /state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(st.contains("\"STM32F407IG\""));

        let mcp_body = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":{}}"#;
        let mcp_req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{}",
            mcp_body.len(),
            mcp_body
        );
        let mcp_resp = send_raw(addr, &mcp_req);
        assert!(mcp_resp.contains("\"ld_eval_shadow\""));

        let ctrl_body = r#"{"mode":"lqr","state":[1.0,0.0],"K":[[2.0,0.5]],"min":-5.0,"max":5.0}"#;
        let ctrl_req = format!(
            "POST /controller/step HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{}",
            ctrl_body.len(),
            ctrl_body
        );
        let ctrl_resp = send_raw(addr, &ctrl_req);
        assert!(ctrl_resp.contains("\"output\":[-2.0]"), "got: {ctrl_resp}");
    }

    #[test]
    fn gui_bridge_lifecycle_starts_injects_stops_cleanly() {
        let started: Value = serde_json::from_str(&gui_bridge_start(0, "{}", false)).unwrap();
        assert_eq!(started["running"], true);
        let port = started["port"].as_u64().unwrap() as u16;
        assert!(port > 0);
        let health = send_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        );
        assert!(health.starts_with("HTTP/1.1 200 OK"));
        let inj: Value = serde_json::from_str(&gui_bridge_inject_shadow()).unwrap();
        assert!(inj["injection_count"].as_u64().unwrap() >= 1);
        let estop: Value = serde_json::from_str(&gui_bridge_emergency_stop()).unwrap();
        assert_eq!(estop["injection_count"], 0);
        let stopped: Value = serde_json::from_str(&gui_bridge_stop()).unwrap();
        assert_eq!(stopped["running"], false);
    }
}
