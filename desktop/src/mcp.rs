mod location;
pub use location::Code;
mod live;
pub use live::Live;
// Only the startup project is accessible to requests.
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

fn tools(active: bool) -> Value {
    let mut specs = json!({"tools":[
        {"name":"ld_get_code_location","description":"按 Thumb 指令地址、函数名或变量名查询启动 ELF 的源码位置","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "addr":{"type":["integer","string"]},"address":{"type":["integer","string"]},"func_name":{"type":"string"},"var_name":{"type":"string"}
        }}},
        {"name":"ld_get_state","description":"查询启动时载入的工程、监视项和窗口","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"ld_search_symbols","description":"检索 ELF 变量及成员，支持 * 和 ?，数组下标按字面匹配","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "query":{"type":"string","maxLength":256},"offset":{"type":"integer","minimum":0},
            "limit":{"type":"integer","minimum":1,"maximum":200,"default":40},
            "has_decl":{"type":"boolean"},"expand":{"type":"boolean"},
            "type_kind":{"type":"string","enum":["all","scalar","ptr","struct"]}
        }}}
    ]});
    if active {
        specs["tools"].as_array_mut().unwrap().push(json!({
            "name":"ld_probe_control","description":"查询状态或启停主机采样。停止后保留缓存，重启从新时间轴采样，不改变目标运行状态。",
            "inputSchema":{"type":"object","additionalProperties":false,"properties":{"action":{"type":"string","default":"status","enum":["status","start_polling","stop_polling","start_poll","stop_poll"]}}}
        }));
        let names = json!({"type":"array","items":{"type":"string"},"maxItems":64});
        specs["tools"].as_array_mut().unwrap().push(json!({
            "name":"ld_analyze_wave","description":"分析最近波形的统计、斜率、FFT 峰值和等距样本，数组默认返回模长，elements 可展开各元素。",
            "inputSchema":{"type":"object","additionalProperties":false,"properties":{
                "vars":names,"names":names,"elements":{"type":"boolean","default":false},"window_s":{"type":"number","default":5,"minimum":0.05,"maximum":60},
                "fft_top_k":{"type":"integer","default":5,"minimum":0,"maximum":20},
                "points":{"type":"integer","default":0,"minimum":0,"maximum":256}
            }}
        }));
        specs["tools"].as_array_mut().unwrap().push(json!({"name":"ld_read_snapshot","description":"读取启动时已验证的监视项。默认等待下一帧，模拟数据带 simulated 标识。","inputSchema":{"type":"object","additionalProperties":false,"properties":{"names":{"type":"array","items":{"type":"string"},"maxItems":64},"include_watch":{"type":"boolean"},"fresh":{"type":"boolean","default":true}}}}));
    }
    specs
}

fn state(data: &Value) -> Value {
    let p = &data["profile"];
    let list = |key: &str, fields: &[&str]| {
        p[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| {
                let mut row = json!({});
                for &field in fields {
                    if let Some(x) = v.get(field) {
                        row[field] = x.clone();
                    }
                }
                row
            })
            .collect::<Vec<_>>()
    };
    let watches = list(
        "watch",
        &[
            "name",
            "addr",
            "dtype",
            "count",
            "visible",
            "is_struct",
            "bit_offset",
            "bit_size",
            "enum_map",
        ],
    );
    let windows = list(
        "windows",
        &["win_id", "kind", "title", "minimized", "snap_zone"],
    );
    let t = &p["target"];
    json!({"ok":true,"offline":true,"connected":false,"running":false,"paused":false,"write_unlocked":false,
        "device":t["device"],"elf":t["elf"],"elf_path":t["elf"],"warning":data["warning"],
        "symbol_count":data["symbols"].as_array().map_or(0,Vec::len),"watch_count":watches.len(),
        "watch":watches,"watches":watches,"windows":windows,"window_count":windows.len()})
}

fn symbol(s: &Value) -> Value {
    let mut out = s.clone();
    out["is_struct"] = json!(matches!(s["dtype"].as_str(), Some("struct" | "union")));
    out["is_ptr"] = json!(s["dtype"] == "ptr");
    out["count"] = json!(s["count"].as_u64().unwrap_or(1));
    let file = s["decl_file"].as_str().unwrap_or_default();
    let line = s["decl_line"].as_u64().unwrap_or_default();
    out["decl"] = json!(if file.is_empty() || line == 0 {
        String::new()
    } else {
        format!("{file}:{line}")
    });
    out
}

fn search(data: &Value, a: &Value) -> Result<Value, &'static str> {
    let rows = data["symbols"].as_array().ok_or("missing symbol index")?;
    let q = a["query"].as_str().unwrap_or("").trim().to_lowercase();
    let limit = a["limit"].as_u64().unwrap_or(40);
    let offset = a["offset"].as_u64().unwrap_or(0);
    if !(1..=200).contains(&limit) || q.chars().count() > 256 {
        return Err("invalid query or limit");
    }
    let pattern = if q.contains(['*', '?']) {
        let re = regex::escape(&q).replace(r"\*", ".*").replace(r"\?", ".");
        Some(regex::Regex::new(&format!("^{re}$")).map_err(|_| "invalid pattern")?)
    } else {
        None
    };
    let mut hits = Vec::new();
    for s in rows {
        if a["has_decl"] == true
            && (s["decl_line"].as_u64().unwrap_or(0) == 0
                || s["decl_file"].as_str().unwrap_or("").is_empty())
        {
            continue;
        }
        let dtype = s["dtype"].as_str().unwrap_or("");
        let structure = matches!(dtype, "struct" | "union");
        let keep = match a["type_kind"].as_str().unwrap_or("all") {
            "all" => true,
            "struct" => structure,
            "ptr" => dtype == "ptr",
            "scalar" => !structure && dtype != "array" && s["count"].as_u64().unwrap_or(1) == 1,
            _ => return Err("invalid type_kind"),
        };
        if !keep {
            continue;
        }
        let name = s["name"].as_str().unwrap_or("").to_lowercase();
        if pattern
            .as_ref()
            .map_or_else(|| name.contains(&q), |r| r.is_match(&name))
        {
            hits.push((name != q, name, s));
        }
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut page = Vec::new();
    for (_, _, s) in hits.iter().skip(offset as usize).take(limit as usize) {
        let mut out = symbol(s);
        if a["expand"] == true
            && (out["is_struct"] == true || out["count"] != 1 || out["dtype"] == "array")
        {
            let prefix = s["name"].as_str().unwrap_or("");
            let children: Vec<_> = rows
                .iter()
                .filter(|r| {
                    if r["member"] != true
                        || r["decl_file"] != s["decl_file"]
                        || r["decl_line"] != s["decl_line"]
                    {
                        return false;
                    }
                    r["name"]
                        .as_str()
                        .and_then(|n| n.strip_prefix(prefix))
                        .is_some_and(|tail| {
                            tail.strip_prefix(['.', '['])
                                .is_some_and(|field| !field.contains(['.', '[']))
                        })
                })
                .take(32)
                .map(symbol)
                .collect();
            out["children"] = json!(children);
        }
        page.push(out);
    }
    Ok(
        json!({"ok":true,"total":hits.len(),"offset":offset,"limit":limit,"symbols":page,"warning":data["warning"]}),
    )
}

fn call(data: &Value, code: &Code, live: Option<&Live>, p: &Value) -> Result<Value, &'static str> {
    let specs = tools(live.is_some());
    let spec = specs["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == p["name"])
        .ok_or("unknown tool")?;
    let empty = json!({});
    let a = p.get("arguments").unwrap_or(&empty);
    for (key, v) in a.as_object().ok_or("expected arguments object")? {
        let field = &spec["inputSchema"]["properties"][key];
        let valid = match field["type"].as_str() {
            Some("string") => {
                v.is_string()
                    && field["enum"]
                        .as_array()
                        .is_none_or(|options| options.contains(v))
            }
            Some("array") => v
                .as_array()
                .is_some_and(|names| names.len() <= 64 && names.iter().all(Value::is_string)),
            Some("boolean") => v.is_boolean(),
            Some("integer") => v.as_u64().is_some_and(|n| {
                n >= field["minimum"].as_u64().unwrap_or(0)
                    && n <= field["maximum"].as_u64().unwrap_or(u64::MAX)
            }),
            Some("number") => v.as_f64().is_some_and(|x| (0.05..=60.).contains(&x)),
            None if field["type"].is_array() => v.is_string() || v.is_u64(),
            _ => false,
        };
        if !valid {
            return Err("invalid tool argument");
        }
    }
    if p["name"] == "ld_get_code_location" {
        return code.query(data, a);
    }
    if p["name"] == "ld_get_state" {
        Ok(live.map_or_else(|| state(data), |l| l.state(state(data))))
    } else if p["name"] == "ld_probe_control" {
        Ok(live
            .ok_or("offline")?
            .control(data, a["action"].as_str().unwrap_or("status")))
    } else if p["name"] == "ld_analyze_wave" {
        Ok(live.ok_or("offline")?.analyze(data, a))
    } else if p["name"] == "ld_read_snapshot" {
        Ok(live.ok_or("offline")?.snapshot(data, a))
    } else {
        search(data, a)
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn reply(data: &Value, code: &Code, live: Option<&Live>, req: Value) -> Option<Value> {
    let id = &req["id"];
    if req["jsonrpc"] != "2.0"
        || !req["method"].is_string()
        || !(id.is_null() || id.is_string() || id.is_number())
    {
        return Some(error(&Value::Null, -32600, "Invalid Request"));
    }
    req.get("id")?;
    let result = match req["method"].as_str()? {
        "initialize" => {
            json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"livedebug-quick","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => tools(live.is_some()),
        "tools/call" => match call(data, code, live, &req["params"]) {
            Ok(value) => {
                json!({"content":[{"type":"text","text":value.to_string()}],"isError":value["ok"]==false})
            }
            Err(e) => return Some(error(id, -32602, e)),
        },
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub fn serve(
    data: &Value,
    code: &Code,
    live: Option<&Live>,
    mut input: impl BufRead,
    mut out: impl Write,
) -> io::Result<()> {
    const MAX: u64 = 1024 * 1024;
    loop {
        let mut line = Vec::new();
        let n = input.by_ref().take(MAX + 1).read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        let response = if n as u64 > MAX {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Some(error(&Value::Null, -32600, "Request too large"))
        } else {
            match serde_json::from_slice(&line) {
                Ok(req) => reply(data, code, live, req),
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            }
        };
        if let Some(msg) = response {
            writeln!(out, "{msg}")?;
            out.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_errors_and_notifications() {
        let mut input = vec![b'x'; 1024 * 1024 + 20];
        input.extend_from_slice(
            br#"
bad
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","method":"tools/call","id":2,"params":{"name":"ld_write_vars"}}
{"jsonrpc":"2.0","method":"ping","id":"ok"}
"#,
        );
        let mut out = Vec::new();
        serve(
            &json!({}),
            &Code::default(),
            None,
            input.as_slice(),
            &mut out,
        )
        .unwrap();
        let replies: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0]["error"]["code"], -32600);
        assert_eq!(replies[1]["error"]["code"], -32700);
        assert_eq!(replies[2]["error"]["code"], -32602);
        assert_eq!(replies[3]["id"], "ok");
    }
    #[test]
    fn filter_and_expand() {
        let data = json!({"symbols":[
            {"name":"motor","dtype":"struct","decl_file":"m.c","decl_line":2},
            {"name":"motor.rpm","member":true,"dtype":"f32","decl_file":"m.c","decl_line":2},
            {"name":"motor.vec","member":true,"dtype":"f32","count":3,"decl_file":"m.c","decl_line":2},
            {"name":"motor.vec[0]","member":true,"dtype":"f32","decl_file":"m.c","decl_line":2},
            {"name":"motor.other","member":true,"decl_file":"n.c","decl_line":2}
        ]});
        let result = search(
            &data,
            &json!({"query":"MO?OR*","expand":true,"limit":1,"has_decl":true}),
        )
        .unwrap();
        assert_eq!(result["total"], 5);
        assert_eq!(
            result["symbols"][0]["children"].as_array().unwrap().len(),
            2
        );
        assert_eq!(
            search(&data, &json!({"query":"vec[0]"})).unwrap()["total"],
            1
        );
        assert_eq!(
            search(&data, &json!({"type_kind":"scalar","offset":1})).unwrap()["symbols"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        for args in [
            json!({"limit":0}),
            json!({"type_kind":"bad"}),
            json!({"query":42}),
            json!({"path":"other.elf"}),
        ] {
            assert!(call(
                &data,
                &Code::default(),
                None,
                &json!({"name":"ld_search_symbols","arguments":args})
            )
            .is_err());
        }
    }
}
