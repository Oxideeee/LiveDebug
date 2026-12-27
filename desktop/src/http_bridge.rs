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
                &json!({"ok": false, "error": format!("unknown route {method} {path}")})
                    .to_string(),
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
mod algorithms;
mod dispatch;
pub(crate) mod io;
mod experiment;
mod runtime;
use dispatch::{error, Dispatcher};
pub use runtime::*;
use std::sync::atomic::{AtomicBool, Ordering};

fn handle_gui_client(mut stream: TcpStream, state: &Dispatcher) {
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
    let body = if method == "POST" {
        match serde_json::from_slice::<Value>(&body_buf) {
            Ok(v) if v.is_object() => v,
            _ => {
                return write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    &error("invalid JSON").to_string(),
                )
            }
        }
    } else {
        Value::Null
    };
    let out = match (method, path) {
        ("GET", "/health") => {
            json!({"ok":true,"service":"livedebug-quick","version":env!("CARGO_PKG_VERSION")})
        }
        ("GET", "/schema") => {
            json!({"name":"LiveDebug AI Bridge","listen":format!("http://{}",stream.local_addr().unwrap()),"tools":dispatch::specs(),"endpoints":["/health","/state","/schema","/command","/controller/step","/mcp"]})
        }
        ("GET", "/state") => state.call("ld_get_state", &Value::Null),
        ("POST", "/command") => state.call(
            body["command"]
                .as_str()
                .or(body["name"].as_str())
                .unwrap_or(""),
            &body["args"],
        ),
        ("POST", "/controller/step") => state.call("controller/step", &body),
        ("POST", "/mcp") => match state.rpc(body) {
            Some(v) => v,
            None => return write_http_response(&mut stream, "202 Accepted", "{}"),
        },
        _ => {
            return write_http_response(
                &mut stream,
                "404 Not Found",
                &error("unknown route").to_string(),
            )
        }
    };
    write_http_response(&mut stream, "200 OK", &out.to_string());
}

fn listen(listener: TcpListener, state: Arc<Dispatcher>, stop_flag: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let s = state.clone();
                    std::thread::spawn(move || handle_gui_client(stream, &s));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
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
        let mut rec = crate::Recording::default();
        let started: Value = serde_json::from_str(&gui_bridge_start(&mut rec, 0, false)).unwrap();
        assert_eq!(started["running"], true);
        let port = started["port"].as_u64().unwrap() as u16;
        assert!(port > 0);
        let health = send_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        );
        assert!(health.starts_with("HTTP/1.1 200 OK"));
        let mut plan=json!({"kind":"chirp","f0_hz":1,"f1_hz":10,"duration_s":1,"amp":0.1,
            "offset":0,"min":-1,"max":1,"safe_value":0,"rate_hz":1000,"preview":true});
        let mut send=|q:&Value|serde_json::from_str::<Value>(&gui_bridge_experiment(&mut rec,&q.to_string())).unwrap();
        assert_eq!(send(&plan)["points"].as_array().unwrap().len(),1000);
        plan["preview"]=json!(false);
        plan["target"]=json!("u");
        plan["confirm"]=json!("u");
        plan["write"]=json!(true);
        assert_eq!(send(&plan)["ok"],false);
        plan["write"]=json!(false);
        assert_eq!(send(&plan)["injector"]["mode"],"shadow");
        let inj: Value = serde_json::from_str(&gui_bridge_inject_shadow(&mut rec)).unwrap();
        assert!(inj["injection_count"].as_u64().unwrap() >= 1);
        let estop: Value = serde_json::from_str(&gui_bridge_emergency_stop(&mut rec)).unwrap();
        assert_eq!(estop["injection_count"], 0);
        let stopped: Value = serde_json::from_str(&gui_bridge_stop(&mut rec)).unwrap();
        assert_eq!(stopped["running"], false);
    }
    #[test]
    fn gui_http_roundtrip_dispatches_to_live_recording() {
        let mut rec = crate::Recording::default();
        let started: Value = serde_json::from_str(&gui_bridge_start(&mut rec, 0, false)).unwrap();
        let addr =
            std::net::SocketAddr::from(([127, 0, 0, 1], started["port"].as_u64().unwrap() as u16));
        let (unlock_tx, unlock_rx) = std::sync::mpsc::channel();
        let client = std::thread::spawn(move || {
            let request = |path: &str, data: Value| -> Value {
                let method = if data.is_null() { "GET" } else { "POST" };
                let body = if data.is_null() {
                    String::new()
                } else {
                    data.to_string()
                };
                let response=send_raw(addr,&format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}",body.len()));
                serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
            };
            let cmd = |command: &str, args: Value| {
                request("/command", json!({"command":command,"args":args}))
            };
            let state = || request("/state", Value::Null);
            assert_eq!(
                request("/schema", Value::Null)["tools"]
                    .as_array()
                    .unwrap()
                    .len(),
                53
            );
            let initial = state();
            assert_eq!(initial["watch_count"], 0);
            assert_eq!(initial["sampling_quality"]["queue_drops"], 0);
            assert_eq!(initial["sampling_quality"]["events"], json!([]));
            let batch = cmd(
                "ld_batch",
                json!({"commands":[{"command":"ld_manage_watch","args":{"action":"add","name":"x"}},{"command":"ld_manage_window","args":{"action":"spawn","kind":"wave"}}]}),
            );
            assert_eq!(batch["ok"], true);
            assert_eq!(state()["watch"][0]["name"], "x");
            assert_eq!(state()["windows"][0]["kind"], "wave");
            let write = || cmd("ld_write_vars", json!({"name":"ai.u","value":2.0}));
            assert_eq!(write()["error"], "write_locked");
            assert_eq!(
                cmd("ld_probe_control", json!({"action":"reset"}))["error"],
                "write_locked"
            );
            unlock_tx.send(()).unwrap();
            assert_eq!(write()["ok"], true);
            assert_eq!(
                cmd(
                    "ld_inject_signal",
                    json!({"id":"ref","rate_hz":100,"duration_s":0.15})
                )["ok"],
                true
            );
            std::thread::sleep(Duration::from_millis(65));
            let s = cmd("ld_read_snapshot", json!({"fresh":true}));
            assert!(s["values"]["ai.ref.out0"]["samples"].as_u64().unwrap() >= 2);
            let bind = cmd(
                "ld_bind_external_policy",
                json!({"id":"p","inputs":["ai.u"],"mode":"write","outputs":[{"target":"ai.u","min":-1,"max":1,"safe_value":-0.5}],"watchdog_ms":80}),
            );
            assert_eq!(bind["ok"], true);
            let step = request("/controller/step", json!({"id":"p","outputs":[5]}));
            assert_eq!(step["applied"][0]["clamped"], true);
            assert_eq!(step["inputs"]["ai.u"], 1.);
            std::thread::sleep(Duration::from_millis(120));
            assert_eq!(state()["watchdog_count"], 1);
            assert_eq!(state()["external_count"], 0);
            assert_eq!(state()["injection_count"], 0);
            assert_eq!(
                cmd("ld_read_snapshot", json!({}))["values"]["ai.u"]["value"],
                -0.5
            );
            let model = ai_engine::policy_tests::http_model();
            assert_eq!(
                cmd(
                    "ld_inject_signal",
                    json!({"id":"math","kind":"expr","params":{"expr":"3+t"},"max":2})
                )["ok"],
                true
            );
            assert_eq!(
                cmd(
                    "ld_inject_signal",
                    json!({"id":"net","kind":"mlp","model_path":model.0,"inputs":["ai.math.out0"],"max":3})
                )["ok"],
                true
            );
            drop(model);
            std::thread::sleep(Duration::from_millis(65));
            let snap = cmd("ld_read_snapshot", json!({}));
            for (channel, value) in [("ai.math.out0", 2.), ("ai.net.out0", 3.)] {
                assert_eq!(snap["values"][channel]["value"], value, "{snap}");
                assert!(snap["values"][channel]["samples"].as_u64().unwrap() >= 2);
            }
            let list = cmd("ld_inject_signal", json!({"action":"list"}));
            assert!(list["injectors"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v["saturation_count"].as_u64().unwrap() > 0));
            assert_eq!(cmd("ld_emergency_stop", json!({}))["stopped"], 2);
            assert_eq!(state()["injection_count"], 0);
            let model = ai_engine::policy_tests::http_model();
            for args in [
                json!({"kind":"ramp"}),
                json!({"kind":"expr","expr":"sin(t)"}),
                json!({"kind":"mlp","params":{"model_path":model.0}}),
            ] {
                let rpc = request(
                    "/mcp",
                    json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"ld_inject_signal","arguments":args}}),
                );
                assert_eq!(rpc["id"], 7);
                assert_eq!(rpc["result"]["isError"], false);
                assert_eq!(state()["injection_count"], 1);
                assert_eq!(cmd("ld_emergency_stop", json!({}))["stopped"], 1);
            }
            assert_eq!(write()["error"], "write_locked");
            assert_eq!(cmd("ld_emergency_stop", json!({}))["ok"], true);
        });
        let mut ui = json!({"ok":true,"watch":[],"windows":[]});
        while !client.is_finished() {
            if unlock_rx.try_recv().is_ok() {
                gui_bridge_set_write(&mut rec, true);
            }
            let raw = gui_bridge_poll(&mut rec);
            if !raw.is_empty() {
                let v: Value = serde_json::from_str(&raw).unwrap();
                match v["command"].as_str() {
                    Some("ld_manage_watch") => ui["watch"] = json!([{"name":v["args"]["name"]}]),
                    Some("ld_manage_window") => ui["windows"] = json!([{"kind":v["args"]["kind"]}]),
                    None => continue,
                    _ => {}
                }
                gui_bridge_reply(&mut rec, &ui.to_string());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        gui_bridge_stop(&mut rec);
        client.join().unwrap();
    }

    #[test]
    fn emergency_stop_invalidates_pending_model() {
        let mut rec = crate::Recording::default();
        let started: Value = serde_json::from_str(&gui_bridge_start(&mut rec, 0, false)).unwrap();
        let addr =
            std::net::SocketAddr::from(([127, 0, 0, 1], started["port"].as_u64().unwrap() as u16));
        let client = std::thread::spawn(move || {
            let model = ai_engine::policy_tests::http_model();
            let body =
                json!({"command":"ld_inject_signal","args":{"kind":"mlp","model_path":model.0}})
                    .to_string();
            send_raw(
                addr,
                &format!(
                    "POST /command HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                ),
            )
        });
        let start = std::time::Instant::now();
        while gui_bridge_poll(&mut rec).is_empty() {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
        }
        gui_bridge_emergency_stop(&mut rec);
        gui_bridge_reply(&mut rec, r#"{"ok":true}"#);
        let reply = client.join().unwrap();
        gui_bridge_stop(&mut rec);
        assert!(reply.contains("cancelled by emergency stop"), "{reply}");
    }

    #[test]
    fn shutdown_wakes_pending_call() {
        let d = Arc::new(Dispatcher::default());
        let q = d.clone();
        let worker = std::thread::spawn(move || q.call("ld_get_state", &Value::Null));
        let start = std::time::Instant::now();
        while d.take().is_none() {
            assert!(start.elapsed() < Duration::from_secs(1));
            std::thread::yield_now()
        }
        d.close();
        assert_eq!(worker.join().unwrap()["error"], "bridge stopped");
    }

    #[test]
    fn fake_probe_write_readback_control_and_watchdog() {
        use crate::stream::{ProbeOp, Stream};
        use std::sync::atomic::AtomicU32;
        let cell = Arc::new(AtomicU32::new(1));
        let mem = cell.clone();
        let stream = Stream::hardware_paced_with_start(
            |_| Ok(vec![1.]),
            move |op| match op {
                ProbeOp::ReadMem { addr, len, reply } => {
                    assert_eq!((addr, len), (0x20000000, 4));
                    reply
                        .send(Ok(mem.load(Ordering::Acquire).to_le_bytes().to_vec()))
                        .unwrap();
                }
                ProbeOp::WriteMem { addr, data, reply } => {
                    assert_eq!(addr, 0x20000000);
                    mem.store(
                        u32::from_le_bytes(data.try_into().unwrap()),
                        Ordering::Release,
                    );
                    reply.send(Ok(())).unwrap();
                }
                ProbeOp::Halt { reply }
                | ProbeOp::Resume { reply }
                | ProbeOp::Reset { reply, .. } => reply.send(Ok(())).unwrap(),
                _ => panic!("unexpected op"),
            },
            1.,
            true,
        );
        let mut r = crate::Recording::streaming(vec!["motor".into()], stream);
        let status: Value = serde_json::from_str(&gui_bridge_start(&mut r, 0, true)).unwrap();
        let addr =
            std::net::SocketAddr::from(([127, 0, 0, 1], status["port"].as_u64().unwrap() as u16));
        let client = std::thread::spawn(move || {
            let cmd = |name: &str, args: Value| -> Value {
                let body = json!({"command":name,"args":args}).to_string();
                let res=send_raw(addr,&format!("POST /command HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}",body.len()));
                serde_json::from_str(res.split_once("\r\n\r\n").unwrap().1).unwrap()
            };
            for action in ["pause", "resume", "stop", "run", "reset"] {
                assert_eq!(
                    cmd("ld_probe_control", json!({"action":action}))["ok"],
                    true
                );
            }
            assert_eq!(
                cmd("ld_write_vars", json!({"name":"motor","value":-1}))["ok"],
                false
            );
            assert_eq!(
                cmd("ld_write_vars", json!({"name":"motor","value":12}))["ok"],
                true
            );
            let snap = || cmd("ld_read_snapshot", json!({"names":["motor"],"fresh":true}));
            assert_eq!(snap()["values"]["motor"]["value"], 12.);
            assert_eq!(
                cmd(
                    "ld_bind_external_policy",
                    json!({"mode":"write","target":"motor","inputs":["motor"],"min":0,"max":7,"safe_value":2,"watchdog_ms":150})
                )["ok"],
                true
            );
            let step = cmd("controller/step", json!({"outputs":[10]}));
            assert_eq!(step["wrote_hw"], true);
            assert_eq!(step["inputs"]["motor"], 7.);
            assert_eq!(snap()["values"]["motor"]["value"], 7.);
            std::thread::sleep(Duration::from_millis(210));
            assert_eq!(snap()["values"]["motor"]["value"], 2.);
        });
        while !client.is_finished() {
            let raw = gui_bridge_poll(&mut r);
            if !raw.is_empty() {
                gui_bridge_reply(
                    &mut r,
                    r#"{"targets":[{"name":"motor","addr":536870912,"dtype":"u32"}]}"#,
                );
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        gui_bridge_stop(&mut r);
        client.join().unwrap();
        assert_eq!(cell.load(Ordering::Acquire), 2);
    }
}

#[cfg(test)]
mod periodic_tests {
    use super::*;
    use crate::{
        stream::{ProbeOp, Stream},
        Recording,
    };
    use std::{
        sync::{atomic::AtomicU32, Mutex},
        thread,
        time::Instant,
    };
    const CTX: &str = r#"{"targets":[{"name":"motor","addr":4,"dtype":"f32"},{"name":"x","addr":8,"dtype":"f32"},{"name":"bits","addr":12,"dtype":"u8","bit_offset":2,"bit_size":3}]}"#;
    type Trace = Arc<Mutex<Vec<(Instant, f32)>>>;
    fn probe(running: bool) -> (Recording, Trace, Arc<AtomicU32>) {
        let trace = Trace::default();
        let log = trace.clone();
        let reads = Arc::new(AtomicU32::new(0));
        let count = reads.clone();
        let s = Stream::hardware_paced_with_start(
            |_| Ok(vec![2.]),
            move |op| match op {
                ProbeOp::ReadMem { addr, len, reply } => {
                    assert_eq!((addr, len), (8, 4));
                    count.fetch_add(1, Ordering::Relaxed);
                    reply.send(Ok(3f32.to_le_bytes().to_vec())).unwrap();
                }
                ProbeOp::WriteMem { addr, data, reply } => {
                    assert_eq!(addr, 4);
                    log.lock()
                        .unwrap()
                        .push((Instant::now(), f32::from_le_bytes(data.try_into().unwrap())));
                    reply.send(Ok(())).unwrap();
                }
                ProbeOp::Halt { reply } | ProbeOp::Resume { reply } => reply.send(Ok(())).unwrap(),
                _ => panic!("unexpected op"),
            },
            1.,
            running,
        );
        let mut r = Recording::streaming(vec!["x".into()], s);
        gui_bridge_set_write(&mut r, true);
        (r, trace, reads)
    }
    fn cmd(r: &mut Recording, name: &'static str, args: Value) -> Value {
        let d = runtime::test_dispatcher();
        let h = thread::spawn(move || d.call(name, &args));
        while !h.is_finished() {
            if !gui_bridge_poll(r).is_empty() {
                gui_bridge_reply(r, CTX);
            }
            thread::sleep(Duration::from_micros(100));
        }
        let v = h.join().unwrap();
        assert_eq!(v["ok"], true, "{v}");
        v
    }
    fn sleep(ms: u64) {
        thread::sleep(Duration::from_millis(ms))
    }
    #[test]
    fn periodic_write_without_gui_or_sampling() {
        for running in [false, true] {
            let (mut r, trace, _) = probe(running);
            let res = cmd(
                &mut r,
                "ld_inject_signal",
                json!({"mode":"write","target":"motor","freq_hz":6.,"safe_value":-2.}),
            );
            assert_eq!(res["injector"]["rate_hz"], 1000.);
            let before = trace.lock().unwrap().len();
            sleep(120); // No GUI poll or runtime tick throughout the measurement.
            let samples = trace.lock().unwrap().clone();
            assert!(samples.len() >= before + 80, "{}", samples.len());
            let (start, y0) = samples[0];
            for (at, y) in &samples {
                let expected =
                    (6. * std::f64::consts::TAU * at.duration_since(start).as_secs_f64()
                        + f64::from(y0).asin())
                    .sin();
                assert!((expected - f64::from(*y)).abs() < 0.08, "{expected} vs {y}");
            }
            r.set_paused(true).unwrap();
            let n = trace.lock().unwrap().len();
            sleep(25);
            assert_eq!(trace.lock().unwrap().len(), n);
            let state = cmd(&mut r, "ld_get_state", json!({}));
            let list = cmd(&mut r, "ld_inject_signal", json!({"action":"list"}));
            let stats = &list["injectors"][0];
            eprintln!(
                "sampling={running}, writes in 120ms={}, stats={stats}",
                samples.len() - before
            );
            assert_eq!(stats, &state["ai_engine"]["injectors"][0]);
            assert_eq!(stats["write_count"], n);
            assert!(stats["actual_write_hz"].as_f64().unwrap() > 700.);
            assert!(stats["p95_dt_ms"].as_f64().unwrap() < 2.5);
            assert!(stats["max_dt_ms"].as_f64().unwrap() >= stats["p95_dt_ms"].as_f64().unwrap());
            assert!(list["write_stats"]["write_count"].as_u64().unwrap() >= n as u64);
            let (times, _) = r.ai_samples("ai.sig0.out0", f64::INFINITY).unwrap();
            assert!(times.last().unwrap() - times[0] > 0.09);
            r.set_paused(false).unwrap();
            sleep(20);
            assert!(trace.lock().unwrap().len() > n);
            let d = runtime::test_dispatcher();
            let h = thread::spawn(move || d.call("ld_emergency_stop", &json!({})));
            let deadline = Instant::now() + Duration::from_secs(1);
            while trace.lock().unwrap().last().unwrap().1 != -2. {
                assert!(Instant::now() < deadline, "fallback waited for GUI");
                sleep(1);
            }
            let n = trace.lock().unwrap().len();
            gui_bridge_poll(&mut r);
            assert_eq!(h.join().unwrap()["stopped"], 1);
            sleep(15);
            assert_eq!(trace.lock().unwrap().len(), n);
            assert!(gui_bridge_status().contains("P95"));
        }
    }
    #[test]
    fn periodic_bitfield_failure_remove_and_disconnect() {
        for action in ["fail", "remove", "disconnect"] {
            let (tx, rx) = std::sync::mpsc::channel();
            let s = Stream::hardware_paced_with_start(
                |_| Ok(vec![]),
                move |op| match op {
                    ProbeOp::ReadMem {
                        addr: 12,
                        len: 1,
                        reply,
                    } => reply.send(Ok(vec![0xe3])).unwrap(),
                    ProbeOp::WriteMem {
                        addr: 12,
                        data,
                        reply,
                    } => {
                        tx.send(data[0]).unwrap();
                        let result = if action == "fail" && data[0] == 0xf7 {
                            Err("mock failure".into())
                        } else {
                            Ok(())
                        };
                        reply.send(result).unwrap();
                    }
                    _ => panic!("unexpected op"),
                },
                1.,
                false,
            );
            let mut r = Recording::streaming(vec![], s);
            gui_bridge_set_write(&mut r, true);
            cmd(
                &mut r,
                "ld_inject_signal",
                json!({"mode":"write","kind":"const","target":"bits","value":5,"safe_value":1,"rate_hz":1}),
            );
            let next = || rx.recv_timeout(Duration::from_millis(500)).unwrap();
            assert_eq!(next(), 0xf7);
            match action {
                "remove" => {
                    cmd(&mut r, "ld_inject_signal", json!({"action":"remove"}));
                }
                "disconnect" => r.disconnect_in_place(),
                _ => {}
            }
            assert_eq!(next(), 0xe7);
            assert!(rx.recv_timeout(Duration::from_millis(10)).is_err());
            gui_bridge_poll(&mut r);
            if action == "fail" {
                assert!(gui_bridge_status().contains("mock failure"));
            }
        }
    }
    #[test]
    fn periodic_feedback_and_expiry() {
        let model = ai_engine::policy_tests::http_model();
        for running in [true, false] {
            let (mut r, trace, reads) = probe(running);
            for mut args in [
                json!({"kind":"expr","expr":"2*x0"}),
                json!({"kind":"lqr","K":[-2.]}),
                json!({"kind":"mlp","model_path":model.0}),
            ] {
                args.as_object_mut().unwrap().extend(json!({"mode":"write","inputs":["x"],"target":"motor","max":5.,"safe_value":-1.,"duration_s":0.1}).as_object().unwrap().clone());
                cmd(&mut r, "ld_inject_signal", args);
                let deadline = Instant::now() + Duration::from_secs(3);
                loop {
                    let safe_written = trace.lock().unwrap().last().is_some_and(|p| p.1 == -1.);
                    if safe_written {
                        let list = cmd(&mut r, "ld_inject_signal", json!({"action":"list"}));
                        if list["injectors"].as_array().unwrap().is_empty() {
                            break;
                        }
                    }
                    assert!(Instant::now() < deadline, "injector failed to expire safely");
                    sleep(2);
                }
                let points = std::mem::take(&mut *trace.lock().unwrap());
                let (safe, outputs) = points.split_last().unwrap();
                assert_eq!(safe.1, -1.);
                assert!(outputs.len() >= 6, "{points:?}");
                // Before the first sample the scheduler falls back to direct reads (3 * 2 clamped to 5).
                let direct = reads.swap(0, Ordering::Relaxed) as usize;
                if running {
                    assert!(direct * 5 < outputs.len(), "{direct} reads, {points:?}");
                    assert!(outputs[..direct].iter().all(|p| p.1 == 5.), "{points:?}");
                    assert!(outputs[direct..].iter().all(|p| p.1 == 4.), "{points:?}");
                } else {
                    // Expiry can fall between the final input read and evaluation.
                    assert!((outputs.len()..=outputs.len() + 1).contains(&direct));
                    assert!(outputs.iter().all(|p| p.1 == 5.), "{points:?}");
                }
            }
        }
    }
}

#[cfg(test)]
mod hw_tests {
    use super::*;
    use crate::Recording;
    use std::{thread, time::Instant};

    fn sleep(ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }

    fn wait_cmd(r: &mut Recording, ctx: &str, name: &'static str, args: Value) -> Value {
        let d = runtime::test_dispatcher();
        let h = thread::spawn(move || d.call(name, &args));
        while !h.is_finished() {
            if !gui_bridge_poll(r).is_empty() {
                gui_bridge_reply(r, ctx);
            }
            thread::sleep(Duration::from_micros(200));
        }
        h.join().unwrap()
    }

    fn read_u32(r: &Recording, addr: u32) -> u32 {
        let page: Value = serde_json::from_str(&r.read_memory_page(addr, 16, 4, "")).unwrap();
        assert_eq!(page["ok"], true, "{page}");
        let hex = page["raw_hex"].as_str().unwrap();
        let bytes = (0..4)
            .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
            .collect::<Vec<_>>();
        u32::from_le_bytes(bytes.try_into().unwrap())
    }

    fn read_f32(r: &Recording, addr: u32) -> f32 {
        f32::from_bits(read_u32(r, addr))
    }

    fn write_f32(r: &Recording, addr: u32, val: f32) {
        let hex: String = val
            .to_le_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        r.write_memory_bytes(addr, &hex).unwrap();
    }

    #[test]
    #[ignore = "需要连接真机探针及含 uwTick + livedebug 符号的 HeavyEngineer_Gimbal.elf（非只读回归）"]
    fn real_hardware_nonreadonly_regression() {
        let probe = std::env::var("LIVEDEBUG_TEST_PROBE").unwrap_or_else(|_| "jlink:".into());
        let elf = std::env::var("LIVEDEBUG_TEST_ELF").unwrap_or_else(|_| {
            "/home/oxide/桌面/DTS2027-HeavyEngineer/HeavyEngineer_Gimbal/Debug/HeavyEngineer_Gimbal.elf"
                .into()
        });
        let loaded = crate::project::load(std::path::Path::new(&elf)).expect("load ELF");
        let mut doc: Value = serde_json::from_str(&loaded).unwrap();
        let syms = doc["symbols"].as_array().unwrap().clone();
        let find = |name: &str| -> (u32, Value) {
            let s = syms
                .iter()
                .find(|s| {
                    s["name"].as_str() == Some(name) && !s["member"].as_bool().unwrap_or(false)
                })
                .unwrap_or_else(|| panic!("ELF missing symbol {name}"));
            let addr = s["addr"]
                .as_u64()
                .or_else(|| {
                    s["addr"]
                        .as_str()
                        .and_then(|h| u64::from_str_radix(h.trim_start_matches("0x"), 16).ok())
                })
                .unwrap_or_else(|| panic!("bad addr for {name}: {s}"));
            (addr as u32, s.clone())
        };
        let (tick_addr, tick_sym) = find("uwTick");
        let (ld_addr, _ld_sym) = find("livedebug");
        doc["profile"]["target"]["device"] = json!("STM32F407IG");
        doc["profile"]["watch"] = json!([
            {"name":"uwTick","addr":tick_addr,"size":4,"dtype":tick_sym["dtype"],"count":1,"visible":true},
            {"name":"livedebug","addr":ld_addr,"size":4,"dtype":"f32","count":1,"visible":true}
        ]);
        let project_json = doc.to_string();
        let ctx = json!({
            "targets": [
                {"name":"livedebug","addr":ld_addr,"dtype":"f32"},
                {"name":"uwTick","addr":tick_addr,"dtype":"u32"}
            ]
        })
        .to_string();

        let mut r = Recording::default();
        r.connect_in_place(&probe, &project_json, 4000, 0.5, false, true)
            .unwrap_or_else(|e| panic!("connect {probe} failed: {e}"));
        let probe_label = probe.clone();
        println!("[{probe_label}] Connected: uwTick=0x{tick_addr:08x}, livedebug=0x{ld_addr:08x}");

        // 1. Direct write + read-back verification on livedebug.
        let orig = read_f32(&r, ld_addr);
        for v in [1.25f32, -3.5f32, 42.0625f32, 0.0f32] {
            write_f32(&r, ld_addr, v);
            let got = read_f32(&r, ld_addr);
            assert_eq!(got.to_bits(), v.to_bits(), "write mismatch: {v} vs {got}");
        }
        println!("[{probe_label}] Direct write/readback OK (orig={orig})");

        // 2. 1000 Hz probe-thread real-time write injection (with zero GUI polling).
        gui_bridge_set_write(&mut r, true);
        let start_res = wait_cmd(
            &mut r,
            &ctx,
            "ld_inject_signal",
            json!({
                "mode": "write",
                "kind": "sine",
                "target": "livedebug",
                "amp": 2.0,
                "freq_hz": 5.0,
                "rate_hz": 1000,
                "safe_value": 0.0
            }),
        );
        assert_eq!(start_res["ok"], true, "{start_res}");
        sleep(500);
        let mid_val = read_f32(&r, ld_addr);
        let list = wait_cmd(
            &mut r,
            &ctx,
            "ld_inject_signal",
            json!({"action": "list"}),
        );
        let stats = &list["injectors"][0];
        println!("[{probe_label}] 1000Hz injection stats (500ms, sampling=true): {stats}, mid_val={mid_val}");
        assert!(stats["write_count"].as_u64().unwrap() > 50, "{stats}");
        assert!(stats["actual_write_hz"].as_f64().unwrap() > 100.0, "{stats}");

        // Emergency stop must restore safe_value (0.0) without stalling.
        let d = runtime::test_dispatcher();
        let h = thread::spawn(move || d.call("ld_emergency_stop", &json!({})));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !h.is_finished() || read_f32(&r, ld_addr).to_bits() != 0.0f32.to_bits() {
            if !gui_bridge_poll(&mut r).is_empty() {
                gui_bridge_reply(&mut r, &ctx);
            }
            assert!(Instant::now() < deadline, "emergency stop did not restore safe_value");
            sleep(2);
        }
        let estop = h.join().unwrap();
        let after_stop = read_f32(&r, ld_addr);
        assert_eq!(after_stop.to_bits(), 0.0f32.to_bits());
        println!("[{probe_label}] Emergency stop restored livedebug={after_stop} ({estop})");

        // 3. Real core Halt / Resume verified via uwTick freezing and resuming.
        r.set_paused(true).expect("halt failed");
        let h0 = read_u32(&r, tick_addr);
        sleep(50);
        let h1 = read_u32(&r, tick_addr);
        println!("[{probe_label}] Halt check: uwTick {h0} -> {h1}");
        assert_eq!(h0, h1, "MCU uwTick kept advancing while halted");

        r.set_paused(false).expect("resume failed");
        let r0 = read_u32(&r, tick_addr);
        sleep(50);
        let r1 = read_u32(&r, tick_addr);
        let r_delta = r1.wrapping_sub(r0);
        println!("[{probe_label}] Resume check: uwTick {r0} -> {r1} (delta={r_delta})");
        assert!(r_delta >= 20, "MCU uwTick did not resume advancing: {r0} -> {r1}");

        // 4. Real hardware Reset (run) verified via uwTick continuing after reset.
        let before_rst = read_u32(&r, tick_addr);
        r.reset_target(false).expect("reset failed");
        sleep(150);
        let rst0 = read_u32(&r, tick_addr);
        sleep(50);
        let rst1 = read_u32(&r, tick_addr);
        let rst_delta = rst1.wrapping_sub(rst0);
        println!("[{probe_label}] Reset(run) check: before={before_rst}, after={rst0} -> {rst1} (delta={rst_delta})");
        assert!(rst_delta >= 20, "MCU uwTick stalled after reset: {rst0} -> {rst1}");
        assert!(rst0 < before_rst || before_rst < 1000, "uwTick did not reset: before={before_rst}, after={rst0}");
        write_f32(&r, ld_addr, 0.0);

        // 5. RTT control block locate check (graceful error expected if firmware lacks _SEGGER_RTT).
        let _ = r.rtt_request(
            "hw",
            &json!({"op":"locate","addr":0,"ranges":[[0x2000_0000u32, 0x20000u32]]}).to_string(),
        );
        let rtt_deadline = Instant::now() + Duration::from_secs(12);
        let rtt_out = loop {
            let res: Value = serde_json::from_str(&r.rtt_request("hw", r#"{"op":"take"}"#)).unwrap();
            if res["pending"] != true {
                break res;
            }
            assert!(Instant::now() < rtt_deadline, "RTT locate timed out");
            sleep(20);
        };
        println!("[{probe_label}] RTT locate result: {rtt_out}");

        // Clean disconnect (leaves MCU running).
        r.disconnect_in_place();
        println!("[{probe_label}] Disconnected cleanly");
    }
}
