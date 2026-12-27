mod location;
pub use location::Code;
pub(crate) mod live;
pub use live::Live;
// Only the startup project is accessible to requests.
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

fn tools(active: bool) -> Value {
    let mut specs = json!({"tools":[
        {"name":"ld_get_code_location","description":"按 Thumb 指令地址、函数名或变量名查询启动 ELF 的源码位置","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "addr":{"type":["integer","string"]},"address":{"type":["integer","string"]},"func_name":{"type":"string"},"var_name":{"type":"string"}
        }}},
        {"name":"ld_manage_math","description":"只读列出启动工程的数学输出及输入。编辑运行中窗口请连接 GUI /mcp。","inputSchema":{"type":"object","properties":{"action":{"type":"string","enum":["list"]}},"additionalProperties":false}},
        {"name":"ld_get_state","description":"查询启动时载入的工程、监视项和窗口","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"ld_search_symbols","description":"检索 ELF 变量及成员，支持 * 和 ?，数组下标按字面匹配","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "query":{"type":"string","maxLength":256},"offset":{"type":"integer","minimum":0},
            "limit":{"type":"integer","minimum":1,"maximum":200,"default":40},
            "has_decl":{"type":"boolean"},"expand":{"type":"boolean"},
            "type_kind":{"type":"string","enum":["all","scalar","ptr","struct"]}
        }}},
        {"name":"ld_list_svd_peripherals","description":"列出工程或内置示例 CMSIS-SVD 的外设与寄存器概要（只读）","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "svd_path":{"type":"string"},"query":{"type":"string","maxLength":128},"include_registers":{"type":"boolean","default":false}
        }}},
        {"name":"ld_read_svd_register","description":"只读解析 SVD 寄存器位域与枚举值（模拟/离线模式，默认跳过 readAction 副作用寄存器）","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "svd_path":{"type":"string"},"peripheral":{"type":"string"},"register":{"type":"string"},"include_side_effects":{"type":"boolean","default":false}
        }}},
        {"name":"ld_diagnose_fault","description":"解码 Cortex-M HardFault / BusFault / MemManage / UsageFault 状态位并关联 ELF 源码位置（只读/模拟）","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "scenario":{"type":"string","default":"bfsr_preciserr"}
        }}},
        {"name":"ld_read_rtt","description":"查看 _SEGGER_RTT 控制块信息并读取模拟 RTT 日志与二进制流预览（只读）","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "proto":{"type":"string","enum":["justfloat","fixed"],"default":"justfloat"},"channels":{"type":"integer","minimum":1,"maximum":16,"default":3}
        }}},
        {"name":"ld_eval_shadow","description":"安全影子计算引擎：求值信号发生器(const/sine/square/triangle/step/chirp)、expr 表达式、LQR 矩阵控制律或 MLP 策略（layers 或 .npz/.json model_path，linear/none/identity、tanh、relu、sigmoid、gelu），带硬限幅，不写入目标内存","inputSchema":{"type":"object","additionalProperties":true,"properties":{
            "mode":{"type":"string","enum":["signal","lqr","mlp","expr"],"default":"signal"},
            "inputs":{"type":"array","items":{"type":"string"}},"state":{"type":"array","items":{"type":"number"}},"t":{"type":"number"},
            "expr":{"type":"string"},"exprs":{"type":"array","items":{"type":"string"},"maxItems":64},"model_path":{"type":"string"},"layers":{"type":"array","items":{"type":"object"}},"params":{"type":"object"}
        }}},
        {"name":"ld_discover_probes","description":"扫描本机已连接的 USB 调试探针（J-Link、ST-Link、CMSIS-DAP 及可选 probe-rs 探针，只读不占用）","inputSchema":{"type":"object","additionalProperties":false,"properties":{}}},
        {"name":"ld_read_memory","description":"只读查看指定地址段的内存十六进制与 ASCII 转储（模拟模式，支持 8/16/32-bit LE）","inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "base_addr":{"type":["integer","string"],"default":536870912},
            "page_size":{"type":"integer","minimum":16,"maximum":4096,"default":256},
            "unit_bytes":{"type":"integer","enum":[1,2,4],"default":4}
        }}}
    ]});
    if active {
        specs["tools"].as_array_mut().unwrap().push(json!({
            "name":"ld_fit_curve","description":"对最近实时波形历史执行 8 模型时间函数拟合（linear/poly/sine/damped_sine/exp/log/power/gaussian）","inputSchema":{"type":"object","additionalProperties":false,"properties":{
                "var":{"type":"string"},"method":{"type":"string","enum":["linear","poly","sine","damped_sine","exp","log","power","gaussian"],"default":"linear"},
                "window_s":{"type":"number","default":5,"minimum":0.05,"maximum":60},
                "degree":{"type":"integer","minimum":1,"maximum":10,"default":2},
                "with_offset":{"type":"boolean"},"x_shift":{"type":"number"}
            }}
        }));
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
        "math":p["analysis"]["math"],"trigger":p["analysis"]["trigger"],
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

pub(crate) fn search(data: &Value, a: &Value) -> Result<Value, &'static str> {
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
    let allow_extra = spec["inputSchema"]["additionalProperties"] == true;
    for (key, v) in a.as_object().ok_or("expected arguments object")? {
        let field = &spec["inputSchema"]["properties"][key];
        if field.is_null() {
            if allow_extra {
                continue;
            }
            return Err("invalid tool argument");
        }
        let valid = match field["type"].as_str() {
            Some("string") => {
                v.is_string()
                    && field["enum"]
                        .as_array()
                        .is_none_or(|options| options.contains(v))
            }
            Some("object") => v.is_object(),
            Some("array") => v.as_array().is_some_and(|items| {
                items.len() as u64 <= field["maxItems"].as_u64().unwrap_or(u64::MAX)
                    && items.iter().all(|item| match field["items"]["type"].as_str() {
                        Some("number") => item.is_number(),
                        Some("object") => item.is_object(),
                        Some("string") => item.is_string(),
                        _ => false,
                    })
            }),
            Some("boolean") => v.is_boolean(),
            Some("integer") => v.as_u64().is_some_and(|n| {
                n >= field["minimum"].as_u64().unwrap_or(0)
                    && n <= field["maximum"].as_u64().unwrap_or(u64::MAX)
            }),
            Some("number") => v.as_f64().is_some_and(|x| {
                x.is_finite()
                    && x >= field["minimum"].as_f64().unwrap_or(f64::NEG_INFINITY)
                    && x <= field["maximum"].as_f64().unwrap_or(f64::INFINITY)
            }),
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
    if p["name"] == "ld_manage_math" {
        return Ok(json!({"ok":true,"read_only":true,"math":data["profile"]["analysis"]["math"].as_array().cloned().unwrap_or_default()}));
    }
    if p["name"] == "ld_get_state" {
        Ok(live.map_or_else(|| state(data), |l| l.state(state(data))))
    } else if p["name"] == "ld_list_svd_peripherals" {
        Ok(svd_list(data, a))
    } else if p["name"] == "ld_read_svd_register" {
        Ok(svd_read(data, a))
    } else if p["name"] == "ld_diagnose_fault" {
        let device = data["profile"]["target"]["device"]
            .as_str()
            .unwrap_or("STM32F407IG");
        let scenario = a["scenario"].as_str().unwrap_or("bfsr_preciserr");
        let ctx = crate::fault::mock_context(scenario, device);
        Ok(crate::fault::decode_context(&ctx, Some(code)))
    } else if p["name"] == "ld_read_rtt" {
        let proto = a["proto"].as_str().unwrap_or("justfloat");
        let channels = a["channels"].as_u64().unwrap_or(3) as u32;
        let poll: Value =
            serde_json::from_str(&crate::rtt::demo_rtt_poll(0, 0.5, proto, channels))
                .unwrap_or_else(|_| json!({"ok": false}));
        Ok(json!({
            "ok": true,
            "simulated": true,
            "cb": crate::rtt::demo_rtt_cb_summary(),
            "line": poll["line_plain"],
            "stream": poll["stream"],
        }))
    } else if p["name"] == "ld_eval_shadow" {
        Ok(crate::ai_engine::eval_shadow(a))
    } else if p["name"] == "ld_discover_probes" {
        let probes: Value =
            serde_json::from_str(&crate::probes::discover_probes()).unwrap_or_else(|_| json!([]));
        Ok(json!({
            "ok": true,
            "count": probes.as_array().map_or(0, Vec::len),
            "probes": probes,
        }))
    } else if p["name"] == "ld_read_memory" {
        let base_addr = if let Some(n) = a["base_addr"].as_u64() {
            n as u32
        } else if let Some(s) = a["base_addr"].as_str() {
            let t = s.trim();
            if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                u32::from_str_radix(h, 16).unwrap_or(0x2000_0000)
            } else {
                t.parse::<u32>().unwrap_or(0x2000_0000)
            }
        } else {
            0x2000_0000
        };
        let page_size = a["page_size"].as_u64().unwrap_or(256).clamp(16, 4096) as u32;
        let unit_bytes = a["unit_bytes"].as_u64().unwrap_or(4) as u32;
        let res: Value = serde_json::from_str(&crate::memory::read_demo_memory(
            base_addr, page_size, unit_bytes, 0.5, "",
        ))
        .unwrap_or_else(|_| json!({"ok": false}));
        Ok(res)
    } else if p["name"] == "ld_fit_curve" {
        Ok(live.ok_or("offline")?.fit(data, a))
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

fn resolve_svd_path(data: &Value, a: &Value) -> String {
    if let Some(p) = a["svd_path"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return p.to_owned();
    }
    for w in data["profile"]["windows"].as_array().into_iter().flatten() {
        if w["kind"] == "svd" {
            if let Some(p) = w["state"]["svd_path"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return p.to_owned();
            }
        }
    }
    String::new()
}

pub(crate) fn svd_list(data: &Value, a: &Value) -> Value {
    let dev = svd_device(data, a);
    if dev["ok"] != true {
        return dev;
    }
    let q = a["query"].as_str().unwrap_or("").trim().to_ascii_lowercase();
    let include_regs = a["include_registers"] == true;
    let mut out = Vec::new();
    for p in dev["peripherals"].as_array().into_iter().flatten() {
        let pname = p["name"].as_str().unwrap_or("");
        let pdesc = p["description"].as_str().unwrap_or("");
        if !q.is_empty()
            && !pname.to_ascii_lowercase().contains(&q)
            && !pdesc.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        let mut row = json!({
            "name": pname,
            "base_address": format!("0x{:08X}", p["base_address"].as_u64().unwrap_or(0)),
            "description": pdesc,
            "register_count": p["registers"].as_array().map_or(0, Vec::len),
        });
        if include_regs {
            row["registers"] = json!(p["registers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| json!({
                    "name": r["name"],
                    "addr": format!("0x{:08X}", r["addr"].as_u64().unwrap_or(0)),
                    "access": r["access"],
                    "read_action": r["read_action"],
                }))
                .collect::<Vec<_>>());
        }
        out.push(row);
    }
    json!({
        "ok": true,
        "device": dev["name"],
        "cpu_name": dev["cpu_name"],
        "mock": dev["mock"],
        "count": out.len(),
        "peripherals": out,
    })
}

fn svd_read(data: &Value, a: &Value) -> Value {
    let dev = svd_device(data, a);
    svd_register(&dev, a, None)
}

pub(crate) fn svd_device(data: &Value, a: &Value) -> Value {
    let source = data["source"].as_str().unwrap_or("");
    let svd_path = resolve_svd_path(data, a);
    serde_json::from_str(&crate::svd::load_svd(source, &svd_path))
        .unwrap_or_else(|_| json!({"ok": false, "error": "SVD 解析失败"}))
}

pub(crate) fn svd_register(
    dev: &Value,
    a: &Value,
    port: Option<&crate::stream::MemoryPort>,
) -> Value {
    if dev["ok"] != true {
        return dev.clone();
    }
    let pname = a["peripheral"].as_str().unwrap_or("").trim();
    let rname = a["register"].as_str().unwrap_or("").trim();
    let include_side = a["include_side_effects"] == true;
    let Some(periph) = dev["peripherals"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| {
            p["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(pname))
        })
    else {
        return json!({"ok": false, "error": format!("未找到外设: {pname}")});
    };
    let Some(reg) = periph["registers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| {
            r["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(rname))
        })
    else {
        return json!({"ok": false, "error": format!("未找到寄存器: {pname}.{rname}")});
    };
    let access = reg["access"].as_str().unwrap_or("RW");
    if matches!(access, "WO" | "WO1") {
        return json!({"ok": false, "error": format!("{pname}.{rname} 为只写寄存器 ({access})")});
    }
    let read_action = reg["read_action"].as_str().unwrap_or("");
    if !read_action.is_empty() && !include_side {
        return json!({
            "ok": false,
            "error": format!("{pname}.{rname} 带有读副作用 ({read_action})，默认跳过；如需读取请传 include_side_effects=true")
        });
    }
    let addr = reg["addr"].as_u64().unwrap_or(0);
    let raw = if let Some(port) = port {
        match port.read_mem(addr as u32, 4) {
            Ok(b) if b.len() == 4 => u32::from_le_bytes(b.try_into().unwrap()) as u64,
            _ => return json!({"ok":false,"error":"SVD read failed"}),
        }
    } else {
        let demo_vals: Value =
            serde_json::from_str(&crate::svd::demo_registers(0.25)).unwrap_or(Value::Null);
        demo_vals
            .get(addr.to_string())
            .and_then(Value::as_u64)
            .or_else(|| reg["reset_value"].as_u64())
            .unwrap_or(0)
    };
    let fields: Vec<Value> = reg["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            let bo = f["bit_offset"].as_u64().unwrap_or(0);
            let bw = f["bit_width"].as_u64().unwrap_or(1).clamp(1, 64);
            let mask = if bw >= 64 { u64::MAX } else { (1u64 << bw) - 1 };
            let fv = raw.checked_shr(bo as u32).unwrap_or(0) & mask;
            let enum_name = f["enums"].get(fv.to_string()).and_then(Value::as_str);
            json!({
                "name": f["name"],
                "bits": if bw <= 1 { format!("[{bo}]") } else { format!("[{}:{bo}]", bo + bw - 1) },
                "value": fv,
                "enum": enum_name,
                "access": f["access"],
            })
        })
        .collect();
    json!({
        "ok": true,
        "simulated": port.is_none(),
        "peripheral": periph["name"],
        "register": reg["name"],
        "addr": format!("0x{addr:08X}"),
        "raw": raw,
        "hex": format!("0x{raw:08X}"),
        "access": access,
        "read_action": read_action,
        "fields": fields,
    })
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
pub(crate) fn reply(data: &Value, code: &Code, live: Option<&Live>, req: Value) -> Option<Value> {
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

    #[test]
    fn extended_readonly_and_shadow_mcp_tools() {
        let data = json!({"source":"","profile":{"target":{"device":"STM32F407IG"},"watch":[],"windows":[]},"symbols":[]});
        let code = Code::default();
        let svds = call(&data, &code, None, &json!({"name":"ld_list_svd_peripherals","arguments":{"query":"RCC","include_registers":true}})).unwrap();
        assert_eq!(svds["ok"], true);
        assert_eq!(svds["count"], 1);

        let cfgr = call(&data, &code, None, &json!({"name":"ld_read_svd_register","arguments":{"peripheral":"RCC","register":"CFGR"}})).unwrap();
        assert_eq!(cfgr["ok"], true);
        assert!(cfgr["fields"].as_array().unwrap().iter().any(|f| f["name"] == "SWS" && f["enum"] == "PLL"));

        let dr_skip = call(&data, &code, None, &json!({"name":"ld_read_svd_register","arguments":{"peripheral":"USART1","register":"DR"}})).unwrap();
        assert_eq!(dr_skip["ok"], false);
        let dr_ok = call(&data, &code, None, &json!({"name":"ld_read_svd_register","arguments":{"peripheral":"USART1","register":"DR","include_side_effects":true}})).unwrap();
        assert_eq!(dr_ok["ok"], true);

        let fault = call(&data, &code, None, &json!({"name":"ld_diagnose_fault","arguments":{"scenario":"ufsr_divzero"}})).unwrap();
        assert_eq!(fault["in_fault"], true);

        let rtt = call(&data, &code, None, &json!({"name":"ld_read_rtt","arguments":{"proto":"justfloat","channels":3}})).unwrap();
        assert_eq!(rtt["ok"], true);
        assert_eq!(rtt["stream"].as_array().unwrap().len(), 3);

        let shadow = call(&data, &code, None, &json!({"name":"ld_eval_shadow","arguments":{"mode":"lqr","K":[[1.0,2.0]],"state":[1.0,0.5]}})).unwrap();
        assert_eq!(shadow["ok"], true);
        assert_eq!(shadow["output"][0], -2.0);
        for args in [
            json!({"mode":"expr","params":{"expr":"2*x0"},"state":[2]}),
            json!({"mode":"mlp","layers":[{"W":[[2]]}],"state":[2]}),
        ] {
            let result = call(&data, &code, None, &json!({"name":"ld_eval_shadow","arguments":args})).unwrap();
            assert_eq!(result["output"][0], 4.);
        }
    }
}
