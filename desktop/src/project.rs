use crate::symbols;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

// A declaration is independent of linker ordering. Never use a saved address
// to disambiguate objects: a subsequent link may swap their addresses.
fn declaration(row: &Value) -> Option<Value> {
    if row["binding"] != "STB_LOCAL" {
        return None;
    }
    let file = row["decl_file"].as_str()?.replace('\\', "/");
    let line = row["decl_line"].as_u64()?;
    if file.is_empty() || line == 0 {
        return None;
    }
    Some(json!({"symbol":row["name"],"file":file,"line":line}))
}

fn distinguish(rows: &mut [Value]) {
    use std::collections::{HashMap, HashSet};
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter_mut().enumerate() {
        if let Some(key) = declaration(row) {
            row["declaration"] = key;
        }
        groups
            .entry(row["name"].as_str().unwrap_or_default().to_owned())
            .or_default()
            .push(i);
    }
    let mut used: HashSet<_> = groups.keys().cloned().collect();
    for (name, ids) in groups.iter().filter(|(_, v)| v.len() > 1) {
        for &i in ids {
            rows[i]["ambiguous"] = json!(true);
            let key = &rows[i]["declaration"];
            let Some(file) = key["file"].as_str() else {
                continue;
            };
            let line = &key["line"];
            let mut pieces = file.rsplit('/');
            let mut suffix = pieces.next().unwrap_or_default().to_owned();
            loop {
                let label = format!("{name} @ {suffix}:{line}");
                let unique = ids.iter().all(|&other| {
                    let peer = &rows[other]["declaration"];
                    i == other
                        || peer["line"] != *line
                        || !peer["file"]
                            .as_str()
                            .is_some_and(|p| p == suffix || p.ends_with(&format!("/{suffix}")))
                });
                if unique && used.insert(label.clone()) {
                    rows[i]["watch_name"] = json!(label);
                    rows[i]["ambiguous"] = json!(false);
                    break;
                }
                let Some(parent) = pieces.next() else { break };
                suffix = format!("{parent}/{suffix}");
            }
        }
    }
}

pub fn matches_watch(symbol: &Value, watch: &Value) -> bool {
    match watch.get("elf_declaration") {
        Some(id) => id.is_object() && symbol["declaration"] == *id,
        None => symbol["name"] == watch["name"],
    }
}

fn variables(path: &Path, code: Option<&mut crate::mcp::Code>) -> Result<Vec<Value>> {
    let bytes = std::fs::read(path)?;
    let file = object::File::parse(bytes.as_slice())?;
    if file.format() != object::BinaryFormat::Elf {
        return Err("expected ELF".into());
    }
    if let Some(index) = code {
        index.load(&file);
    }
    let mut rows = symbols::parse(&file, true)?;
    rows.sort_by(|a, b| (a.3 == "STB_LOCAL", &a.0, a.1).cmp(&(b.3 == "STB_LOCAL", &b.0, b.1)));
    let mut output: Vec<Value> = rows
        .into_iter()
        .map(|(name, addr, size, binding)| {
            json!({
                "name":name,"addr":format!("0x{addr:08X}"),"size":size,"binding":binding
            })
        })
        .collect();
    if let Err(e) = crate::layout::enrich(&file, &mut output) {
        eprintln!("DWARF unavailable: {e}");
    }
    distinguish(&mut output);
    Ok(output)
}

pub fn resolve(base: &Path, raw: &str) -> PathBuf {
    if let (Some(home), Some(rest)) = (std::env::var_os("HOME"), raw.strip_prefix("~/")) {
        return PathBuf::from(home).join(rest);
    }
    base.join(raw)
}

pub fn validate_project(path: &str) -> Result<()> {
    let path = Path::new(path);
    if !path.is_absolute() || !path.is_file() {
        return Err("请选择本地普通文件".into());
    }
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
    {
        let csv = std::fs::File::open(path)?;
        crate::Recording::read(csv).map_err(|e| format!("CSV 读取失败 · {e}"))?;
        return Ok(());
    }
    if !is_elf(path)
        && !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("livedebug"))
    {
        return Err("仅支持 .livedebug、.elf、.axf 或 .csv 文件".into());
    }
    load(path)?;
    Ok(())
}

pub fn load(path: &Path) -> Result<String> {
    load_indexed(path, None)
}
pub fn load_indexed(path: &Path, code: Option<&mut crate::mcp::Code>) -> Result<String> {
    let data: Value = if is_elf(path) {
        json!({"target":{"elf":std::fs::canonicalize(path)?}})
    } else {
        serde_json::from_reader(std::fs::File::open(path)?)?
    };
    load_profile(path, data, code)
}
pub fn load_profile(
    path: &Path,
    mut data: Value,
    code: Option<&mut crate::mcp::Code>,
) -> Result<String> {
    if !data.is_object()
        || !(data.get("target").is_some()
            || ((data["format"].is_null() || data["format"] == "live-debug-project")
                && (data.get("watch").is_some() || data.get("windows").is_some())))
    {
        return Err("invalid LiveDebug project".into());
    }
    for key in ["watch", "windows"] {
        if data[key].is_null() {
            data[key] = json!([]);
        }
        if !data[key].is_array() {
            return Err(format!("invalid {key}").into());
        }
    }
    // Older projects represented the shared math capsule as a workspace window.
    let windows = data["windows"].as_array_mut().unwrap();
    let previous = windows.len();
    windows.retain(|w| w["kind"] != "math");
    if previous != windows.len() && data["math_hud"].is_null() {
        data["math_hud"] = json!({"shown":true});
    }
    // Missing means a legacy project. An explicit empty list must stay empty.
    if data.get("hud_vars").is_none() {
        data["hud_vars"] = json!(
            data["watch"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|w| w["name"].as_str())
                .filter(|n| !["ai.", "nn.", "shadow."].iter().any(|p| n.starts_with(p)))
                .collect::<Vec<_>>()
        );
    }
    for key in ["hud_vars", "ai_vars"] {
        if let Some(names) = data.get(key) {
            serde_json::from_value::<Vec<String>>(names.clone())?;
        }
    }
    if !data["name"].is_string() {
        data["name"] = json!(path.file_stem().unwrap_or_default().to_string_lossy());
    }
    let raw = data["target"]["elf"].as_str().unwrap_or("").trim();
    let mut warning = String::new();
    let mut rows = if raw.is_empty() {
        vec![]
    } else {
        let elf = resolve(path.parent().unwrap_or(Path::new(".")), raw);
        match variables(&elf, code) {
            Ok(rows) => rows,
            Err(e) => {
                warning = format!("{} · {e}", elf.display());
                vec![]
            }
        }
    };
    for w in data["watch"].as_array().unwrap() {
        if w.get("elf_declaration").is_some() {
            for row in rows.iter_mut().filter(|row| matches_watch(row, w)) {
                row["watch_name"] = w["name"].clone();
            }
        }
    }
    Ok(json!({"source":std::path::absolute(path)?,"profile":data,"symbols":rows,"warning":warning}).to_string())
}

pub fn elf_signature(source: &str, elf_raw: &str) -> String {
    let raw = elf_raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    let base = Path::new(source).parent().unwrap_or_else(|| Path::new("."));
    let path = resolve(base, raw);
    let Ok(meta) = std::fs::metadata(&path) else {
        return String::new();
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| format!("{}.{}", d.as_secs(), d.subsec_nanos()))
        .unwrap_or_default();
    format!("{mtime}:{}", meta.len())
}

pub fn reload_symbols(snapshot: &str) -> Result<String> {
    let input: Value = serde_json::from_str(snapshot)?;
    let source = PathBuf::from(input["source"].as_str().ok_or("missing source")?);
    let raw = input["profile"]["target"]["elf"]
        .as_str()
        .unwrap_or("")
        .trim();
    let mut warning = String::new();
    let mut rows = if raw.is_empty() {
        vec![]
    } else {
        let elf = resolve(source.parent().unwrap_or(Path::new(".")), raw);
        match variables(&elf, None) {
            Ok(rows) => rows,
            Err(e) => {
                warning = format!("{} · {e}", elf.display());
                vec![]
            }
        }
    };
    for w in input["profile"]["watch"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if w.get("elf_declaration").is_some() {
            for row in rows.iter_mut().filter(|row| matches_watch(row, w)) {
                row["watch_name"] = w["name"].clone();
            }
        }
    }
    Ok(json!({"symbols": rows, "warning": warning}).to_string())
}

pub fn is_elf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("elf") || s.eq_ignore_ascii_case("axf"))
}

// Only indices and explicitly chosen types cross the JS boundary. Keep the
// original Rust JSON values for unknown fields and large integer addresses.
pub fn save_copy(snapshot: &str, edits: &str) -> Result<String> {
    save_to(snapshot, edits, None)
}

pub fn save_as(snapshot: &str, edits: &str, path: &str) -> Result<String> {
    let mut dest = PathBuf::from(path);
    if !dest.is_absolute() || dest.file_name().is_none() {
        return Err("请选择本地文件".into());
    }
    if dest.extension().is_none() {
        dest.set_extension("livedebug");
    }
    if !dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("livedebug"))
    {
        return Err("文件名应以 .livedebug 结尾".into());
    }
    save_to(snapshot, edits, Some(dest))
}

fn rebase(profile: &mut Value, old: &Path, new: &Path) -> Result<()> {
    let base = new.canonicalize()?;
    // Match the verbatim Windows prefix of the destination even for missing assets.
    #[cfg(windows)]
    let old_dir = old.canonicalize().unwrap_or_else(|_| old.to_path_buf());
    #[cfg(windows)]
    let old = old_dir.as_path();
    let rewrite = |field: &mut Value| {
        let Some(raw) = field.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return;
        };
        let original = resolve(old, raw);
        // Keep unresolved references intact even when a build artifact is absent.
        let target = original.canonicalize().unwrap_or(original);
        let mut ancestor = base.as_path();
        let mut prefix = PathBuf::new();
        for _ in 0..=3 {
            if let Ok(rest) = target.strip_prefix(ancestor) {
                let relative = prefix.join(rest);
                #[cfg(windows)]
                let relative = relative.to_string_lossy().replace('\\', "/");
                *field = json!(relative);
                return;
            }
            let Some(parent) = ancestor.parent() else {
                break;
            };
            ancestor = parent;
            prefix.push("..");
        }
        *field = json!(target);
    };
    if let Some(elf) = profile.pointer_mut("/target/elf") {
        rewrite(elf);
    }
    for window in profile["windows"].as_array_mut().into_iter().flatten() {
        match window["kind"].as_str() {
            Some("svd") => {
                if let Some(path) = window.pointer_mut("/state/svd_path") {
                    rewrite(path);
                }
            }
            Some("pose") => {
                for obj in window
                    .pointer_mut("/state/pose_objects")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let Some(path) = obj.get_mut("file") {
                        rewrite(path);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn edited(snapshot: &str, edits: &str) -> Result<(PathBuf, Value)> {
    let mut input: Value = serde_json::from_str(snapshot)?;
    let patch: Value = serde_json::from_str(edits)?;
    let plan: Vec<(usize, String)> =
        serde_json::from_value(patch.get("watch").unwrap_or(&patch).clone())?;
    let source = PathBuf::from(input["source"].as_str().ok_or("missing source")?);
    let mut profile = input["profile"].take();
    if !patch["layout"].is_null() {
        let layout = patch["layout"].as_array().ok_or("invalid layout")?;
        let windows = profile["windows"].as_array_mut().ok_or("missing windows")?;
        for entry in layout.iter().skip(windows.len()) {
            let (kind, key, tag, title) = if entry["newPose"].is_string() {
                ("pose", "newPose", "3D", "3D 姿态")
            } else if entry["newWave"].is_string() {
                ("wave", "newWave", "波", "波形")
            } else if entry["newLab"].as_str().is_some_and(|s| s.starts_with("identify-")) {
                ("identify", "newLab", "辨", "系统辨识")
            } else if entry["newLab"].as_str().is_some_and(|s| s.starts_with("frequency-")) {
                ("frequency", "newLab", "频", "频率响应")
            } else if entry["newLab"].as_str().is_some_and(|s| s.starts_with("delay-")) {
                ("delay", "newLab", "延", "延迟分析")
            } else if entry["newLab"].as_str().is_some_and(|s| s.starts_with("filter-")) {
                ("filter", "newLab", "滤", "滤波器设计")
            } else if entry["newLab"].as_str().is_some_and(|s| s.starts_with("waterfall-")) {
                ("waterfall", "newLab", "时", "时频瀑布图")
            } else if entry["newResponse"].is_string() {
                ("response", "newResponse", "阶", "响应分析")
            } else if entry["newXY"].is_string() {
                ("xy", "newXY", "XY", "XY 相图")
            } else if entry["newSvd"].is_string() {
                ("svd", "newSvd", "SVD", "外设寄存器")
            } else if entry["newMem"].is_string() {
                ("mem", "newMem", "内存", "内存监视")
            } else if entry["newRtt"].is_string() {
                ("rtt", "newRtt", "RTT", "RTT 终端")
            } else {
                ("fft", "newFft", "频", "FFT 频谱")
            };
            let id = entry[key].as_str().ok_or("missing window id")?;
            let n = id
                .strip_prefix(&format!("{kind}-"))
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|n| *n > 0)
                .ok_or("invalid window id")?;
            if id != format!("{kind}-{n}") || windows.iter().any(|w| w["win_id"] == id) {
                return Err("duplicate window id".into());
            }
            windows.push(json!({"kind":kind,"win_id":id,"short_tag":format!("{tag}{n}"),"title":format!("{title} {n}"),"state":{}}));
        }
        if windows.len() != layout.len() {
            return Err("window count changed".into());
        }
        for (window, entry) in windows.iter_mut().zip(layout) {
            if entry["closed"] == true {
                continue;
            }
            let zone = &entry["snap_zone"];
            let rect: [i32; 4] = serde_json::from_value(entry["float_rect"].clone())?;
            if !window.is_object()
                || rect[2] <= 0
                || rect[3] <= 0
                || !entry["active"].is_boolean()
                || !entry["minimized"].is_boolean()
                || !(zone.is_null()
                    || matches!(
                        zone.as_str(),
                        Some(
                            "full"
                                | "left"
                                | "right"
                                | "top"
                                | "bottom"
                                | "tl"
                                | "tr"
                                | "bl"
                                | "br"
                        )
                    ))
            {
                return Err("invalid window geometry".into());
            }
            if !entry["rtt"].is_null() {
                if window["kind"] != "rtt" || !window["state"].is_object() {
                    return Err("invalid RTT window".into());
                }
                for (key, v) in entry["rtt"].as_object().ok_or("invalid RTT edits")? {
                    let valid = match key.as_str() {
                        "cb_addr" | "stream_hdr" | "stream_tail" => v.is_string(),
                        "up_idx" | "down_idx" => v.as_u64().is_some_and(|i| i < 16),
                        "ts" | "autoscroll" | "stream_enabled" | "hex_send" => v.is_boolean(),
                        "stream_proto" => matches!(v.as_str(), Some("justfloat" | "fixed" | "firewater")),
                        "stream_dtype" => {
                            matches!(v.as_str(), Some("f32" | "i32" | "u32" | "i16" | "u16" | "i8" | "u8"))
                        }
                        "stream_channels" => v.as_u64().is_some_and(|c| c <= 32),
                        "eol" => matches!(v.as_str(), Some("" | "\n" | "\r\n" | "\r")),
                        _ => false,
                    };
                    if !valid {
                        return Err("invalid RTT setting".into());
                    }
                    window["state"][key] = v.clone();
                }
            }
            if !entry["mem"].is_null() {
                if window["kind"] != "mem" || !window["state"].is_object() {
                    return Err("invalid memory window".into());
                }
                for (key, v) in entry["mem"].as_object().ok_or("invalid memory edits")? {
                    let valid = match key.as_str() {
                        "base_addr" => v.as_u64().is_some_and(|a| a <= u32::MAX as u64),
                        "page_size" => v.as_u64().is_some_and(|s| (128..=4096).contains(&s)),
                        "unit_bytes" => v.as_u64().is_some_and(|u| matches!(u, 1 | 2 | 4)),
                        "auto" => v.is_boolean(),
                        _ => false,
                    };
                    if !valid {
                        return Err("invalid memory setting".into());
                    }
                    window["state"][key] = v.clone();
                }
            }
            if !entry["svd"].is_null() {
                if window["kind"] != "svd" || !window["state"].is_object() {
                    return Err("invalid SVD window".into());
                }
                for (key, v) in entry["svd"].as_object().ok_or("invalid SVD edits")? {
                    let valid = match key.as_str() {
                        "svd_path" | "periph_name" | "search" => v.is_string(),
                        "use_mock_svd" | "auto" | "include_side_effects" => v.is_boolean(),
                        _ => false,
                    };
                    if !valid {
                        return Err("invalid SVD setting".into());
                    }
                    window["state"][key] = v.clone();
                }
            }
            if matches!(window["kind"].as_str(),Some("identify"|"frequency"|"delay"|"filter"|"waterfall")) && entry["lab"].is_object() {
                window["state"] = entry["lab"].clone();
            }
            if window["kind"] == "response" && entry["response"].is_object() {
                window["state"] = entry["response"].clone();
            }
            if !entry["xy"].is_null() {
                if window["kind"] != "xy" || !window["state"].is_object() {
                    return Err("invalid XY window".into());
                }
                for (key, v) in entry["xy"].as_object().ok_or("invalid XY edits")? {
                    let valid = match key.as_str() {
                        "x_var" | "y_var" => v.is_string(),
                        "win_secs" => v.as_f64().is_some_and(|x| (0.2..=600.).contains(&x)),
                        "lock_bounds" | "equal_aspect" => v.is_boolean(),
                        "color" => v.as_str().is_some_and(|s| {
                            s.len() == 7
                                && s.starts_with('#')
                                && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
                        }),
                        "xmin" | "xmax" | "ymin" | "ymax" => v.is_number(),
                        _ => false,
                    };
                    if !valid {
                        return Err("invalid XY setting".into());
                    }
                    window["state"][key] = v.clone();
                }
                for (low, high) in [("xmin", "xmax"), ("ymin", "ymax")] {
                    let span = window["state"][high].as_f64().unwrap_or(1.)
                        - window["state"][low].as_f64().unwrap_or(-1.);
                    if !span.is_finite() || span <= 0. {
                        return Err("invalid XY bounds".into());
                    }
                }
            }
            if !entry["fft"].is_null() {
                if window["kind"] != "fft" || !window["state"].is_object() {
                    return Err("invalid FFT window".into());
                }
                let edits = entry["fft"].as_object().ok_or("invalid FFT edits")?;
                for (key, v) in edits {
                    let valid = match key.as_str() {
                        "vars" => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
                        "win_secs" => v.as_f64().is_some_and(|x| (0.2..=60.).contains(&x)),
                        "window_fn" => {
                            matches!(v.as_str(), Some("Hann" | "Hamming" | "Blackman" | "矩形"))
                        }
                        "freq_mode" => {
                            matches!(v.as_str(), Some("自动居中" | "全频段" | "手动范围"))
                        }
                        "show_peaks" | "db_scale" | "remove_dc" => v.is_boolean(),
                        "fmin" | "fmax" => v.as_f64().is_some_and(|x| x >= 0.),
                        _ => false,
                    };
                    if !valid {
                        return Err("invalid FFT setting".into());
                    }
                    window["state"][key] = v.clone();
                }
                let state = &window["state"];
                if state["fmin"].as_f64().unwrap_or(0.) >= state["fmax"].as_f64().unwrap_or(125.) {
                    return Err("invalid frequency range".into());
                }
            }
            let axis = &entry["axis"];
            if !axis.is_null() {
                let lo = axis["ymin_custom"].as_f64().ok_or("invalid lower bound")?;
                let hi = axis["ymax_custom"].as_f64().ok_or("invalid upper bound")?;
                if window["kind"] != "wave"
                    || !window["state"].is_object()
                    || !matches!(
                        axis["yscale_mode"].as_str(),
                        Some("当前Y" | "全局Y" | "锁定Y")
                    )
                    || (axis["yscale_mode"] == "锁定Y" && (hi <= lo || !(hi - lo).is_finite()))
                    || !axis["force_normalize"].is_boolean()
                    || !axis["channel_norm"]
                        .as_object()
                        .is_some_and(|m| m.values().all(Value::is_boolean))
                {
                    return Err("invalid wave axis".into());
                }
                for key in [
                    "yscale_mode",
                    "ymin_custom",
                    "ymax_custom",
                    "force_normalize",
                    "channel_norm",
                ] {
                    window["state"][key] = axis[key].clone();
                }
            }
            if !entry["renderStyle"].is_null() {
                if window["kind"] != "wave"
                    || !window["state"].is_object()
                    || !matches!(
                        entry["renderStyle"].as_str(),
                        Some("散点" | "折线" | "阶跃")
                    )
                {
                    return Err("invalid render style".into());
                }
                window["state"]["render_style"] = entry["renderStyle"].clone();
            }
            if !entry["plots"].is_null() {
                let plots = &entry["plots"];
                let count = plots["subplot_count"]
                    .as_u64()
                    .filter(|k| (1..=4).contains(k))
                    .ok_or("invalid subplot count")?;
                let vars = plots["vars"].as_array().ok_or("invalid wave channels")?;
                let mapping = plots["channel_subplot"]
                    .as_object()
                    .ok_or("invalid subplot map")?;
                if window["kind"] != "wave"
                    || !window["state"].is_object()
                    || vars
                        .iter()
                        .any(|name| !name.as_str().is_some_and(|n| mapping.contains_key(n)))
                    || mapping
                        .values()
                        .any(|p| !p.as_u64().is_some_and(|i| i < count))
                {
                    return Err("invalid subplot assignment".into());
                }
                for key in ["vars", "subplot_count", "channel_subplot"] {
                    window["state"][key] = plots[key].clone();
                }
            }
            if !entry["waveSeconds"].is_null() {
                let seconds = entry["waveSeconds"]
                    .as_f64()
                    .ok_or("invalid wave duration")?;
                if window["kind"] != "wave"
                    || !window["state"].is_object()
                    || (seconds != 0. && !(0.2..=600.).contains(&seconds))
                {
                    return Err("invalid wave duration".into());
                }
                window["state"]["fit_width"] = json!(seconds == 0.);
                if seconds > 0. {
                    window["state"]["win_secs"] = json!(seconds);
                }
            }
            if !entry["poseObjects"].is_null() {
                let objects = entry["poseObjects"]
                    .as_array()
                    .ok_or("invalid pose objects")?;
                if window["kind"] != "pose"
                    || !window["state"].is_object()
                    || objects.len() > 10
                    || objects.iter().any(|o| !o.is_object())
                {
                    return Err("invalid pose objects".into());
                }
                window["state"]["pose_objects"] = entry["poseObjects"].clone();
            }
            let camera = &entry["camera"];
            if !camera.is_null() {
                if window["kind"] != "pose"
                    || !window["state"].is_object()
                    || !camera["az"].is_number()
                    || !camera["el"].is_number()
                    || !camera["follow_rot"].is_boolean()
                    || !camera["follow_idx"]
                        .as_i64()
                        .is_some_and(|i| (-1..10).contains(&i))
                {
                    return Err("invalid pose camera".into());
                }
                for key in ["az", "el", "follow_idx", "follow_rot"] {
                    window["state"][key] = camera[key].clone();
                }
            }
            if let Some(bounds) = entry["poseBounds"].as_object() {
                if window["kind"] != "pose" || !window["state"].is_object() {
                    return Err("invalid pose bounds".into());
                }
                for (key, v) in bounds {
                    if matches!(
                        key.as_str(),
                        "xmin" | "xmax" | "ymin" | "ymax" | "zmin" | "zmax"
                    ) && v.as_f64().is_some_and(f64::is_finite)
                    {
                        window["state"][key] = v.clone();
                    }
                }
            }
            for key in ["snap_zone", "float_rect", "active", "minimized"] {
                window[key] = entry[key].clone();
            }
        }
        // Apply removals only after all edits have used their original slots.
        let mut entries = layout.iter();
        windows.retain(|_| entries.next().unwrap()["closed"] != true);
    }
    let mut watches = Vec::new();
    for (index, kind) in plan {
        if kind.is_empty() {
            watches.push(profile["watch"].get(index).ok_or("invalid watch")?.clone());
            continue;
        }
        if let Some(spec) = kind.strip_prefix('@') {
            let parts: Vec<&str> = spec.split(':').collect();
            if parts.len() != 3 {
                return Err("invalid manual watch spec".into());
            }
            let addr_raw = parts[0].trim();
            let addr = u32::from_str_radix(
                addr_raw
                    .strip_prefix("0x")
                    .or_else(|| addr_raw.strip_prefix("0X"))
                    .unwrap_or(addr_raw),
                16,
            )?;
            let dtype = parts[1];
            let width: u64 = match dtype {
                "u8" | "i8" => 1,
                "u16" | "i16" => 2,
                "u32" | "i32" | "f32" => 4,
                "f64" => 8,
                _ => return Err("invalid manual type".into()),
            };
            let count: u64 = parts[2].parse()?;
            if !(1..=64).contains(&count) {
                return Err("invalid manual count".into());
            }
            let size = count * width;
            if addr.checked_add((size - 1) as u32).is_none() {
                return Err("manual address overflow".into());
            }
            watches.push(json!({
                "name": format!("@0x{addr:08X}"),
                "addr": addr,
                "size": size,
                "dtype": dtype,
                "count": count,
                "is_struct": false,
                "visible": true,
                "manual": true,
                "color": "#62dfce",
                "fmt": "auto",
                "normalized": false,
                "subplot_idx": 0,
                "is_sub": false
            }));
            continue;
        }
        if matches!(kind.as_str(), "struct" | "union" | "array") {
            let symbol = &input["symbols"][index];
            if symbol["ambiguous"] == true {
                return Err("ambiguous symbol".into());
            }
            let size = symbol["size"].as_u64().ok_or("invalid symbol")?;
            let addr = u32::from_str_radix(
                symbol["addr"]
                    .as_str()
                    .ok_or("missing address")?
                    .trim_start_matches("0x"),
                16,
            )?;
            let label = symbol.get("watch_name").unwrap_or(&symbol["name"]);
            let count = symbol["count"].as_u64().unwrap_or(1).max(1);
            let mut watch = json!({
                "name": label,
                "addr": addr,
                "size": size,
                "dtype": kind,
                "count": count,
                "is_struct": true,
                "visible": true,
                "manual": false,
                "color": "#62dfce",
                "fmt": "auto",
                "normalized": false,
                "subplot_idx": 0,
                "is_sub": false
            });
            if symbol.get("watch_name").is_some() {
                watch["elf_declaration"] = symbol["declaration"].clone();
            }
            watches.push(watch);
            continue;
        }
        let width = match kind.as_str() {
            "u8" | "i8" => 1,
            "u16" | "i16" => 2,
            "u32" | "i32" | "f32" => 4,
            "f64" => 8,
            _ => return Err("invalid type".into()),
        };
        let symbol = &input["symbols"][index];
        if symbol["ambiguous"] == true {
            return Err("ambiguous symbol".into());
        }
        let size = symbol["size"].as_u64().ok_or("invalid symbol")?;
        let is_dyn = symbol["is_dynamic_ptr"] == true;
        let addr = if is_dyn {
            0u32
        } else {
            u32::from_str_radix(
                symbol["addr"]
                    .as_str()
                    .ok_or("missing address")?
                    .trim_start_matches("0x"),
                16,
            )?
        };
        let bit_size = symbol["bit_size"].as_u64().unwrap_or(0);
        if size == 0
            || size > 65536
            || size % width != 0
            || (!is_dyn && addr.checked_add((size - 1) as u32).is_none())
            || (bit_size > 0 && (matches!(kind.as_str(), "f32" | "f64") || size != width))
        {
            return Err("invalid symbol size or address".into());
        }
        let label = symbol.get("watch_name").unwrap_or(&symbol["name"]);
        let mut watch = json!({"name":label,"addr":addr,"size":size,"dtype":kind,
            "count":if bit_size > 0 { 1 } else { size/width },"is_struct":false,"visible":true,"manual":false,
            "color":"#62dfce","fmt":"auto","normalized":false,"subplot_idx":0,"is_sub":false});
        if symbol["is_ptr"] == true {
            watch["is_ptr"] = json!(true);
        }
        if is_dyn {
            watch["is_dynamic_ptr"] = json!(true);
            let root = u32::from_str_radix(
                symbol["ptr_root"]
                    .as_str()
                    .ok_or("missing ptr_root")?
                    .trim_start_matches("0x"),
                16,
            )?;
            watch["ptr_root"] = json!(root);
            watch["deref_offsets"] = symbol["deref_offsets"].clone();
        }
        if bit_size > 0 {
            watch["bit_offset"] = symbol["bit_offset"].clone();
            watch["bit_size"] = json!(bit_size);
        }
        if symbol["enum_map"].is_object() {
            watch["enum_map"] = symbol["enum_map"].clone();
        }
        if symbol.get("watch_name").is_some() {
            watch["elf_declaration"] = symbol["declaration"].clone();
        }
        watches.push(watch);
    }
    if let Some(formats) = patch.get("formats") {
        let formats = formats.as_array().ok_or("invalid formats")?;
        if formats.len() != watches.len() {
            return Err("format count mismatch".into());
        }
        for (w, fmt) in watches.iter_mut().zip(formats) {
            if fmt.is_null() {
                continue;
            }
            if !matches!(
                fmt.as_str(),
                Some("auto" | "dec" | "hex" | "bin" | "ascii" | "q15" | "q24" | "q31")
            ) {
                return Err("invalid display format".into());
            }
            w["fmt"] = fmt.clone();
        }
    }
    for key in ["hud_vars", "ai_vars"] {
        if let Some(names) = patch.get(key) {
            profile[key] = json!(serde_json::from_value::<Vec<String>>(names.clone())?);
        }
    }
    if let Some(versions) = patch.get("versions") {
        profile["versions"] = versions.clone();
    }
    if let Some(groups) = patch.get("tuning") {
        profile["tuning"] = groups.clone();
    }
    if let Some(groups) = patch.get("capsules") {
        profile["capsules"] = groups.clone();
    }
    if let Some(hud) = patch.get("math_hud") {
        profile["math_hud"] = hud.clone();
    }
    if let Some(analysis) = patch.get("analysis") {
        profile["analysis"] = analysis.clone();
    }
    profile["watch"] = json!(watches);
    profile["format"] = json!("live-debug-project");
    if profile["version"].is_null() {
        profile["version"] = json!(1);
    }
    Ok((source, profile))
}

pub fn launch_session(snapshot: &str, edits: &str, mode: &str, smoke: bool) -> Result<()> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let (source, profile) = edited(snapshot, edits)?;
    let argument = if let Some(csv) = mode.strip_prefix("replay:") {
        let path = Path::new(csv);
        if !path.is_absolute()
            || !path.is_file()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
        {
            return Err("请选择本地 CSV 文件".into());
        }
        let recording = crate::Recording::read(std::fs::File::open(path)?)
            .map_err(|e| format!("CSV 读取失败 · {e}"))?;
        recording.replay_warning(profile["watch"].as_array().ok_or("invalid watches")?)?;
        format!("--replay={csv}")
    } else {
        let plan = crate::watch::Plan::project(&load_profile(&source, profile.clone(), None)?)?;
        if let Some(serial) = mode.strip_prefix("jlink:") {
            crate::jlink::validate(&plan, serial)?;
        } else if !matches!(mode, "demo" | "mock") {
            crate::probes::validate(mode)?;
        }
        format!("--monitor={mode}")
    };
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.args(["--workspace", "--session-stdin"])
        .arg(argument)
        .arg(source)
        .stdin(Stdio::piped());
    if smoke {
        cmd.arg("--smoke")
            .env_remove("LIVEDEBUG_SMOKE_MONITOR")
            .env_remove("LIVEDEBUG_SMOKE_OPEN");
    }
    let bytes = serde_json::to_vec(&profile)?;
    let mut child = cmd.spawn()?;
    let result = child
        .stdin
        .take()
        .ok_or("missing session pipe")?
        .write_all(&bytes);
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    result?;
    Ok(())
}

fn save_to(snapshot: &str, edits: &str, dest: Option<PathBuf>) -> Result<String> {
    use std::io::Write;
    let (source, mut profile) = edited(snapshot, edits)?;
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "LiveDebug".to_owned());
    if let Some(path) = &dest {
        let old_dir = if source.as_os_str().is_empty() {
            std::env::current_dir()?
        } else {
            source
                .parent()
                .ok_or("missing source directory")?
                .to_path_buf()
        };
        rebase(
            &mut profile,
            &old_dir,
            path.parent().ok_or("missing destination directory")?,
        )?;
        profile["name"] = json!(path
            .file_stem()
            .ok_or("invalid filename")?
            .to_string_lossy());
    } else if source.as_os_str().is_empty() {
        return Err("未打开工程，请使用另存为".into());
    }
    let bytes = serde_json::to_vec_pretty(&profile)?;
    for n in 1..=9999 {
        let path = dest
            .clone()
            .unwrap_or_else(|| source.with_file_name(format!("{stem}-copy-{n}.livedebug")));
        let mut file = match std::fs::File::create_new(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if dest.is_some() {
                    return Err("文件已存在，请选择新文件名".into());
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            let _ = std::fs::remove_file(&path);
            return Err(e.into());
        }
        return Ok(path.display().to_string());
    }
    Err("no free copy name".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_and_absolute_elf() {
        assert_eq!(resolve(Path::new("/a"), "b.elf"), Path::new("/a/b.elf"));
        assert_eq!(resolve(Path::new("/a"), "/b.elf"), Path::new("/b.elf"));
    }
    #[test]
    fn project_validation_and_missing_elf() {
        let p = std::env::temp_dir().join(format!("ld-{}-test.livedebug", std::process::id()));
        let mut f = std::fs::File::create_new(&p).unwrap();
        use std::io::Write;
        f.write_all(b"{}").unwrap();
        assert!(load(&p).is_err());
        std::fs::write(
            &p,
            br#"{"target":{"elf":"missing.elf"},"watch":[{"name":"x"}]}"#,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&load(&p).unwrap()).unwrap();
        std::fs::remove_file(p).unwrap();
        assert_eq!(v["profile"]["watch"][0]["name"], "x");
        assert!(!v["warning"].as_str().unwrap().is_empty());
    }
}

#[test]
fn copy_preserves_unknown_fields_and_existing_files() {
    let dir = std::env::temp_dir().join(format!("ld-copy-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let source = dir.join("test.livedebug");
    let profile = json!({"watch":[{"name":"old","opaque":u64::MAX}],"windows":[{"kind":"wave","state":{"svd_path":"../x","win_secs":12.533725479612583}}]});
    std::fs::write(&source, profile.to_string()).unwrap();
    let snapshot=json!({"profile":profile,"source":source,"symbols":[{"name":"speed","size":8,"addr":"0x20000000"}]}).to_string();
    assert!(save_copy(&snapshot, r#"[[0,"bad"]]"#).is_err());
    let first = save_copy(
        &snapshot,
        r#"{"watch":[[0,""],[0,"f32"]],"formats":[null,"hex"]}"#,
    )
    .unwrap();
    let second = save_copy(&snapshot,r#"{"watch":[],"layout":[{"snap_zone":"br","float_rect":[1,2,400,300],"active":true,"minimized":false}]}"#).unwrap();
    let changed: Value = serde_json::from_reader(std::fs::File::open(&second).unwrap()).unwrap();
    assert_eq!(
        changed["windows"][0]["state"],
        profile["windows"][0]["state"]
    );
    assert_eq!(changed["windows"][0]["snap_zone"], "br");
    assert!(save_copy(&snapshot, r#"{"watch":[],"layout":[]}"#).is_err());
    let plots = |count: u64, index: u64| {
        let plots = json!({"vars":["xyz[0]","q"],"subplot_count":count,"channel_subplot":{"xyz[0]":0,"q":index}});
        let entry = json!({"snap_zone":"br","float_rect":[1,2,400,300],"active":true,"minimized":false,"plots":plots,"renderStyle":"阶跃","axis":{"yscale_mode":"锁定Y","ymin_custom":-3,"ymax_custom":5,"force_normalize":false,"channel_norm":{"q":true}}});
        save_copy(&snapshot, &json!({"watch":[],"layout":[entry]}).to_string())
    };
    assert!(plots(5, 0).is_err());
    assert!(plots(2, 2).is_err());
    let saved_plots: Value =
        serde_json::from_reader(std::fs::File::open(plots(4, 3).unwrap()).unwrap()).unwrap();
    let state = &saved_plots["windows"][0]["state"];
    assert_eq!(state["vars"], json!(["xyz[0]", "q"]));
    assert_eq!(state["subplot_count"], 4);
    assert_eq!(state["render_style"], "阶跃");
    assert_eq!(state["yscale_mode"], "锁定Y");
    assert_eq!(state["ymin_custom"], -3);
    assert_eq!(state["channel_norm"]["q"], true);
    assert_eq!(state["channel_subplot"]["q"], 3);
    assert_eq!(
        state["win_secs"],
        profile["windows"][0]["state"]["win_secs"]
    );
    let wave = |seconds: f64| {
        save_copy(&snapshot,&json!({"watch":[],"layout":[{"snap_zone":"br","float_rect":[1,2,400,300],"active":true,"minimized":false,"waveSeconds":seconds}]}).to_string())
    };
    assert!(wave(601.).is_err());
    for seconds in [0., 2.5] {
        let copy: Value =
            serde_json::from_reader(std::fs::File::open(wave(seconds).unwrap()).unwrap()).unwrap();
        let state = &copy["windows"][0]["state"];
        assert_eq!(state["fit_width"], seconds == 0.);
        assert_eq!(
            state["win_secs"],
            if seconds == 0. {
                profile["windows"][0]["state"]["win_secs"].clone()
            } else {
                json!(seconds)
            }
        );
        assert_eq!(state["svd_path"], "../x");
    }
    let fft_copy = |id: &str, secs: f64| {
        let old =
            json!({"snap_zone":"br","float_rect":[1,2,400,300],"active":false,"minimized":false});
        let extra = json!({"newFft":id,"float_rect":[20,20,600,400],"active":true,"minimized":false,
            "fft":{"vars":["old"],"window_fn":"Hamming","win_secs":secs,"freq_mode":"手动范围","fmin":4,"fmax":90,"db_scale":true}});
        save_copy(
            &snapshot,
            &json!({"watch":[[0,""]],"layout":[old,extra]}).to_string(),
        )
    };
    assert!(fft_copy("fft-1", 0.).is_err());
    assert!(fft_copy("wave-1", 2.).is_err());
    let fft: Value =
        serde_json::from_reader(std::fs::File::open(fft_copy("fft-2", 2.).unwrap()).unwrap())
            .unwrap();
    assert_eq!(fft["windows"][0]["state"], profile["windows"][0]["state"]);
    assert_eq!(fft["windows"][1]["kind"], "fft");
    assert_eq!(fft["windows"][1]["state"]["window_fn"], "Hamming");
    assert_eq!(fft["windows"][1]["state"]["vars"], json!(["old"]));
    let pose_copy = |objects: Value| {
        let pose = json!({"newPose":"pose-2","float_rect":[1,2,500,300],"active":true,"minimized":false,
            "poseObjects":objects});
        edited(
            &snapshot,
            &json!({"watch":[],"layout":[{"closed":true},pose]}).to_string(),
        )
    };
    let object = json!({"mode":"欧拉角 (R·Y·P)","yaw":"q","custom":42});
    assert!(pose_copy(json!([])).is_ok());
    assert!(pose_copy(json!([null])).is_err());
    assert!(pose_copy(json!(vec![object.clone(); 11])).is_err());
    let (_, pose_profile) = pose_copy(json!(vec![object.clone(); 10])).unwrap();
    assert_eq!(pose_profile["windows"][0]["kind"], "pose");
    assert_eq!(
        pose_profile["windows"][0]["state"]["pose_objects"][9],
        object
    );
    let wave = json!({"newWave":"wave-2","float_rect":[1,2,500,300],"active":true,"minimized":false,
        "plots":{"vars":["xyz[0]","q"],"subplot_count":2,"channel_subplot":{"xyz[0]":0,"q":1}}});
    let existing = json!({"float_rect":[0,0,640,300],"active":false,"minimized":false});
    let (_, updated) = edited(
        &snapshot,
        &json!({"watch":[],"layout":[existing,wave]}).to_string(),
    )
    .unwrap();
    assert_eq!(updated["windows"][1]["kind"], "wave");
    assert_eq!(updated["windows"][1]["state"], wave["plots"]);
    let (_, remaining) = edited(
        &snapshot,
        &json!({"watch":[],"layout":[{"closed":true},wave]}).to_string(),
    )
    .unwrap();
    assert_eq!(remaining["windows"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["windows"][0], updated["windows"][1]);
    let xy_copy = |high: f64| {
        let old = json!({"float_rect":[0,0,640,300],"active":false,"minimized":false});
        let xy = json!({"newXY":"xy-1","float_rect":[1,2,500,300],"active":true,"minimized":false,
            "xy":{"x_var":"a","y_var":"b","equal_aspect":true,"color":"#abc012","xmin":0,"xmax":high}});
        save_copy(
            &snapshot,
            &json!({"watch":[],"layout":[old,xy]}).to_string(),
        )
    };
    assert!(xy_copy(-1.).is_err());
    let xy: Value =
        serde_json::from_reader(std::fs::File::open(xy_copy(10.).unwrap()).unwrap()).unwrap();
    assert_eq!(xy["windows"][1]["kind"], "xy");
    assert_eq!(xy["windows"][1]["state"]["equal_aspect"], true);
    assert_eq!(xy["windows"][1]["state"]["y_var"], "b");
    let svd_copy = |state: Value| {
        let old = json!({"float_rect":[0,0,640,300],"active":false,"minimized":false});
        let svd = json!({"newSvd":"svd-1","float_rect":[10,20,740,460],"active":true,"minimized":false,"svd":state});
        save_copy(&snapshot, &json!({"watch":[],"layout":[old,svd]}).to_string())
    };
    assert!(svd_copy(json!({"unknown_key": 1})).is_err());
    let svd: Value = serde_json::from_reader(
        std::fs::File::open(
            svd_copy(json!({"svd_path":"mcu.svd","use_mock_svd":false,"periph_name":"TIM1","search":"CNT","auto":true,"include_side_effects":false})).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(svd["windows"][1]["kind"], "svd");
    assert_eq!(svd["windows"][1]["win_id"], "svd-1");
    assert_eq!(svd["windows"][1]["state"]["periph_name"], "TIM1");
    assert_eq!(svd["windows"][1]["state"]["svd_path"], "mcu.svd");
    assert_eq!(svd["windows"][1]["state"]["use_mock_svd"], false);
    let mem_copy = |state: Value| {
        let old = json!({"float_rect":[0,0,640,300],"active":false,"minimized":false});
        let mem = json!({"newMem":"mem-1","float_rect":[12,24,760,440],"active":true,"minimized":false,"mem":state});
        save_copy(&snapshot, &json!({"watch":[],"layout":[old,mem]}).to_string())
    };
    assert!(mem_copy(json!({"unit_bytes": 3})).is_err());
    let mem: Value = serde_json::from_reader(
        std::fs::File::open(
            mem_copy(json!({"base_addr": 0x20000000u64, "page_size": 512, "unit_bytes": 4, "auto": true})).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(mem["windows"][1]["kind"], "mem");
    assert_eq!(mem["windows"][1]["state"]["page_size"], 512);
    assert_eq!(mem["windows"][1]["state"]["unit_bytes"], 4);
    let rtt_copy = |state: Value| {
        let old = json!({"float_rect":[0,0,640,300],"active":false,"minimized":false});
        let rtt = json!({"newRtt":"rtt-1","float_rect":[16,24,740,440],"active":true,"minimized":false,"rtt":state});
        save_copy(&snapshot, &json!({"watch":[],"layout":[old,rtt]}).to_string())
    };
    assert!(rtt_copy(json!({"stream_proto": "bad"})).is_err());
    assert!(rtt_copy(json!({"down_idx":16})).is_err());
    let rtt: Value = serde_json::from_reader(
        std::fs::File::open(
            rtt_copy(json!({"up_idx":1,"down_idx":2,"stream_tail":"0D0A","cb_addr":"0x20001000","stream_enabled":true,"stream_proto":"fixed","stream_dtype":"i16","stream_channels":4})).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(rtt["windows"][1]["kind"], "rtt");
    assert_eq!(rtt["windows"][1]["state"]["stream_proto"], "fixed");
    assert_eq!(rtt["windows"][1]["state"]["stream_channels"], 4);
    assert_eq!(rtt["windows"][1]["state"]["up_idx"], 1);
    assert_eq!(rtt["windows"][1]["state"]["down_idx"], 2);
    assert_eq!(rtt["windows"][1]["state"]["stream_tail"], "0D0A");
    assert_ne!(first, second);
    let saved: Value = serde_json::from_reader(std::fs::File::open(first).unwrap()).unwrap();
    assert_eq!(saved["windows"], profile["windows"]);
    assert_eq!(saved["watch"][0], profile["watch"][0]);
    assert_eq!(saved["watch"][1]["count"], 2);
    assert_eq!(saved["watch"][1]["fmt"], "hex");
    assert!(save_copy(&snapshot, r#"{"watch":[[0,""]],"formats":["invalid"]}"#).is_err());
    assert_eq!(saved["watch"][1]["addr"], 0x20000000);
    assert_eq!(
        std::fs::read_to_string(source).unwrap(),
        profile.to_string()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn local_objects_use_address_specific_types_and_declarations() {
    use std::process::Command;
    let dir = std::env::temp_dir().join(format!("ld-static-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.c"),"static volatile float same;\nstatic volatile unsigned unique_counter;\nint get(void){return same+unique_counter;}").unwrap();
    std::fs::write(
        dir.join("b.c"),
        "static volatile unsigned same;\nint main(void){return same;}",
    )
    .unwrap();
    let elf = dir.join("static.elf");
    assert!(Command::new("cc")
        .current_dir(&dir)
        .args(["-g", "-O0", "a.c", "b.c", "-o", "static.elf"])
        .status()
        .unwrap()
        .success());
    let rows = variables(&elf, None).unwrap();
    let locals: Vec<_> = rows.iter().filter(|r| r["name"] == "same").collect();
    assert_eq!(locals.len(), 2);
    for (file, dtype) in [("a.c", "f32"), ("b.c", "u32")] {
        let row = locals
            .iter()
            .find(|r| r["decl_file"].as_str().is_some_and(|s| s.ends_with(file)))
            .unwrap();
        assert_eq!(row["dtype"], dtype);
        assert_eq!(row["ambiguous"], false);
        assert_eq!(row["watch_name"], format!("same @ {file}:1"));
        assert_eq!(row["binding"], "STB_LOCAL");
    }
    let snapshot = load(&elf).unwrap();
    let edits: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r["name"] == "same")
        .map(|(i, r)| json!([i, r["dtype"]]))
        .collect();
    let copy = save_copy(&snapshot, &json!(edits).to_string()).unwrap();
    let first = crate::watch::Plan::project(&load(Path::new(&copy)).unwrap()).unwrap();
    assert_ne!(first.names[0], first.names[1]);
    assert!(Command::new("cc")
        .current_dir(&dir)
        .args(["-g", "-O0", "b.c", "a.c", "-o", "static.elf"])
        .status()
        .unwrap()
        .success());
    let reloaded = load(Path::new(&copy)).unwrap();
    let second = crate::watch::Plan::project(&reloaded).unwrap();
    assert_eq!(first.names, second.names);
    assert_ne!(first.regions[0].address, second.regions[0].address);
    let current = variables(&elf, None).unwrap();
    for (label, region) in second.names.iter().zip(&second.regions) {
        let matched = current.iter().find(|r| r["watch_name"] == *label).unwrap();
        assert_eq!(matched["addr"], format!("0x{:08X}", region.address));
    }
    let mut invalid: Value = serde_json::from_str(&reloaded).unwrap();
    invalid["profile"]["watch"][0]["elf_declaration"]["line"] = json!(99);
    assert!(crate::watch::Plan::project(&invalid.to_string()).is_err());
    invalid["profile"]["watch"][0]
        .as_object_mut()
        .unwrap()
        .remove("elf_declaration");
    invalid["profile"]["watch"][0]["name"] = json!("same");
    assert!(crate::watch::Plan::project(&invalid.to_string()).is_err());
    let unique = rows.iter().find(|r| r["name"] == "unique_counter").unwrap();
    assert_eq!(unique["decl_line"], 2);
    assert_eq!(unique["dtype"], "u32");
    let bytes = std::fs::read(&elf).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    assert!(!symbols::parse(&file, false)
        .unwrap()
        .iter()
        .any(|s| s.0 == "unique_counter"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repeated_basenames_use_distinct_suffixes_and_reject_identical_sites() {
    let local =
        |file: &str| json!({"name":"counter","binding":"STB_LOCAL","decl_file":file,"decl_line":8});
    let mut rows = [
        local("/src/a/task.c"),
        local("/src/b/task.c"),
        local("/src/b/task.c"),
    ];
    distinguish(&mut rows);
    assert_eq!(rows[0]["watch_name"], "counter @ a/task.c:8");
    for row in &rows[1..] {
        assert_eq!(row["ambiguous"], true);
        assert!(row["watch_name"].is_null());
    }
}

#[test]
fn save_as_rebases_known_assets_and_refuses_overwrites() {
    let dir = std::env::temp_dir().join(format!("ld-rebase-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let old = dir.join("old");
    let new = dir.join("新 工程");
    std::fs::create_dir(&old).unwrap();
    std::fs::create_dir(&new).unwrap();
    let profile = json!({"watch":[],"target":{"elf":"missing.elf"},"windows":[
        {"kind":"svd","state":{"svd_path":"device.svd"}},
        {"kind":"pose","state":{"pose_objects":[{"file":"model.stl"},{"file":""}]}},
        {"kind":"wave","state":{"file":"unknown"}}
    ]});
    let source = old.join("test.livedebug");
    std::fs::write(&source, profile.to_string()).unwrap();
    std::fs::write(old.join("device.svd"), "asset").unwrap();
    let snapshot = load(&source).unwrap();
    let output = new.join("云台");
    let save = |path: &Path| save_as(&snapshot, "[]", path.to_str().unwrap());
    let path = save(&output).unwrap();
    assert!(save(&output).is_err());
    assert!(save(&source).is_err());
    assert!(save(&new.join("bad.elf")).is_err());
    let v: Value = serde_json::from_str(&load(Path::new(&path)).unwrap()).unwrap();
    let p = &v["profile"];
    assert_eq!(p["name"], "云台");
    assert_eq!(p["target"]["elf"], "../old/missing.elf");
    assert_eq!(p["windows"][0]["state"]["svd_path"], "../old/device.svd");
    assert_eq!(
        p["windows"][1]["state"]["pose_objects"][0]["file"],
        "../old/model.stl"
    );
    assert_eq!(p["windows"][1]["state"]["pose_objects"][1]["file"], "");
    assert_eq!(p["windows"][2], profile["windows"][2]);
    assert_eq!(
        std::fs::read_to_string(source).unwrap(),
        profile.to_string()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn session_applies_current_watches_without_writing_files() {
    let original = json!({"source":"/unused.livedebug","profile":{"target":{"device":"STM32F407IG"},"watch":[{"name":"removed"}],"windows":[],"opaque":u64::MAX},"symbols":[{"name":"new","addr":"0x20000004","size":4,"dtype":"u32"}]});
    let (path, profile) = edited(
        &original.to_string(),
        r#"{"watch":[[0,"u32"]],"formats":["hex"],"layout":[]}"#,
    )
    .unwrap();
    assert_eq!(path, Path::new("/unused.livedebug"));
    assert_eq!(profile["opaque"], u64::MAX);
    assert_eq!(profile["watch"][0]["name"], "new");
    assert_eq!(profile["watch"][0]["fmt"], "hex");
    assert_eq!(profile["watch"].as_array().unwrap().len(), 1);
    let moved = json!({"profile":profile,"symbols":[{"name":"new","addr":"0x20000008","size":4,"dtype":"u32"}]});
    let plan = crate::watch::Plan::project(&moved.to_string()).unwrap();
    assert_eq!(plan.regions[0].address, 0x20000008);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn compiled_elf_enums_and_bitfields_roundtrip_and_sample() {
    use std::process::Command;
    let dir = std::env::temp_dir().join(format!("ld-enum-bf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bf.c"),
        r#"
#include <stdint.h>
typedef enum { STATE_IDLE = 0, STATE_ARMED = 1, STATE_RUN = 2 } MotorState;
typedef enum { ERR_FAIL = -1, ERR_OK = 0, ERR_WARN = 1 } ErrCode;
typedef struct {
    uint32_t enable : 1;
    MotorState mode : 3;
    int32_t trim : 4;
} CtrlReg;
volatile MotorState g_state = STATE_RUN;
volatile ErrCode g_err = ERR_FAIL;
volatile CtrlReg g_ctrl = { 1, STATE_RUN, -3 };
int main(void) { return (int)g_state + (int)g_err + (int)g_ctrl.trim; }
"#,
    )
    .unwrap();
    let elf = dir.join("bf.elf");
    assert!(Command::new("cc")
        .current_dir(&dir)
        .args(["-g", "-O0", "bf.c", "-o", "bf.elf"])
        .status()
        .unwrap()
        .success());
    let snapshot = load(&elf).unwrap();
    let parsed: Value = serde_json::from_str(&snapshot).unwrap();
    let symbols = parsed["symbols"].as_array().unwrap();
    let find = |name: &str| {
        symbols
            .iter()
            .enumerate()
            .find(|(_, s)| s["name"] == name)
            .unwrap()
    };
    let (i_state, s_state) = find("g_state");
    assert_eq!(s_state["enum_map"]["2"], "STATE_RUN");
    let (i_err, s_err) = find("g_err");
    assert_eq!(s_err["dtype"], "i32");
    assert_eq!(s_err["enum_map"]["-1"], "ERR_FAIL");
    let (i_en, s_en) = find("g_ctrl.enable");
    let (i_mode, s_mode) = find("g_ctrl.mode");
    let (i_trim, s_trim) = find("g_ctrl.trim");
    assert_eq!(s_en["bit_size"], 1);
    assert_eq!(s_mode["bit_size"], 3);
    assert_eq!(s_mode["enum_map"]["2"], "STATE_RUN");
    assert_eq!(s_trim["bit_size"], 4);
    assert_eq!(s_trim["dtype"], "i32");

    let edits = json!([
        [i_state, s_state["dtype"]],
        [i_err, s_err["dtype"]],
        [i_en, s_en["dtype"]],
        [i_mode, s_mode["dtype"]],
        [i_trim, s_trim["dtype"]]
    ]);
    let copy = save_copy(&snapshot, &edits.to_string()).unwrap();
    let reloaded = load(Path::new(&copy)).unwrap();
    let mut plan = crate::watch::Plan::project(&reloaded).unwrap();
    assert_eq!(
        plan.names,
        [
            "g_state",
            "g_err",
            "g_ctrl.enable",
            "g_ctrl.mode",
            "g_ctrl.trim"
        ]
    );
    // Reject adding a bitfield as float
    assert!(save_copy(&snapshot, &json!([[i_trim, "f32"]]).to_string()).is_err());

    let state_addr = plan.regions[0].address;
    let err_addr = plan.regions[1].address;
    let ctrl_addr = plan.regions[2].address;
    let ctrl_word: u32 = (1u32 << plan.regions[2].bit_offset)
        | (2u32 << plan.regions[3].bit_offset)
        | (0b1101u32 << plan.regions[4].bit_offset);
    let values = plan
        .sample(|addr, out| {
            if addr == state_addr {
                out.copy_from_slice(&2u32.to_le_bytes()[..out.len()]);
            } else if addr == err_addr {
                out.copy_from_slice(&(-1i32).to_le_bytes()[..out.len()]);
            } else if addr == ctrl_addr {
                out.copy_from_slice(&ctrl_word.to_le_bytes()[..out.len()]);
            } else {
                return Err(format!("unexpected addr 0x{addr:08X}"));
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(values, [2., -1., 1., 2., -3.]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn pointer_chasing_manual_watch_and_elf_hot_reload() {
    use std::process::Command;
    let dir = std::env::temp_dir().join(format!("ld-ptr-hot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("p.c"),
        r#"
#include <stdint.h>
typedef struct Node { int32_t val; struct Node *next; } Node;
Node g_node = { 99, 0 };
Node * volatile g_ptr = &g_node;
int main(void) { return g_ptr->val; }
"#,
    )
    .unwrap();
    let elf = dir.join("p.elf");
    assert!(Command::new("cc")
        .current_dir(&dir)
        .args(["-g", "-O0", "p.c", "-o", "p.elf"])
        .status()
        .unwrap()
        .success());
    let snap = load(&elf).unwrap();
    let v: Value = serde_json::from_str(&snap).unwrap();
    let syms = v["symbols"].as_array().unwrap();
    let (idx, row) = syms
        .iter()
        .enumerate()
        .find(|(_, s)| s["name"] == "g_ptr->val")
        .expect("pointer member g_ptr->val expanded");
    assert_eq!(row["is_dynamic_ptr"], true);
    assert_eq!(row["deref_offsets"], json!([0]));
    // Cycle-safe: g_ptr->next is expanded, and stops cleanly
    assert!(syms.iter().any(|s| s["name"] == "g_ptr->next"));
    // Save both pointer watch and manual address watch
    let copy = save_copy(
        &snap,
        &json!([[idx, "i32"], [0, "@0x20000100:f32:2"]]).to_string(),
    )
    .unwrap();
    let saved: Value = serde_json::from_reader(std::fs::File::open(&copy).unwrap()).unwrap();
    assert_eq!(saved["watch"][0]["is_dynamic_ptr"], true);
    assert_eq!(saved["watch"][1]["name"], "@0x20000100");
    assert_eq!(saved["watch"][1]["manual"], true);
    assert_eq!(saved["watch"][1]["count"], 2);
    // ELF signature & hot reload
    let sig1 = elf_signature(copy.as_str(), saved["target"]["elf"].as_str().unwrap());
    assert!(!sig1.is_empty());
    let reloaded: Value = serde_json::from_str(&reload_symbols(&load(Path::new(&copy)).unwrap()).unwrap()).unwrap();
    assert!(reloaded["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["name"] == "g_ptr->val"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn analysis_windows_round_trip() {
    let snap=load_profile(Path::new("test.livedebug"),json!({"watch":[],"windows":[]}),None).unwrap();
    for kind in ["identify","frequency","delay","filter","waterfall"] {
        let cfg=json!({"config":{"input":"a","nfft":1024},"trials":[]});
        let patch=json!({"watch":[],"layout":[{"newLab":format!("{kind}-1"),"lab":cfg,"float_rect":[1,2,800,500],"active":true,"minimized":false}]});
        let (_,p)=edited(&snap,&patch.to_string()).unwrap();
        assert_eq!(p["windows"][0]["state"],cfg);
        assert_eq!(p["windows"][0]["kind"],kind);
    }
}

#[test]
fn response_and_tuning_round_trip() {
    let snapshot = load_profile(
        Path::new("test.livedebug"),
        json!({"watch":[],"windows":[]}),
        None,
    )
    .unwrap();
    let state =
        json!({"config":{"target":"ref","feedback":"y"},"experiments":[{"id":1,"pinned":true}]});
    let groups = json!([{"number":1,"title":"PID","rows":[]}]);
    let patch = json!({"watch":[],"versions":[{"id":3}],"tuning":groups,"layout":[{"newResponse":"response-1","response":state,"float_rect":[1,2,800,500],"active":true,"minimized":false}]});
    let (path, saved) = edited(&snapshot, &patch.to_string()).unwrap();
    let reopened: Value = serde_json::from_str(&load_profile(&path, saved, None).unwrap()).unwrap();
    assert_eq!(reopened["profile"]["versions"][0]["id"], 3);
    assert_eq!(reopened["profile"]["tuning"], groups);
    assert_eq!(reopened["profile"]["windows"][0]["state"], state);
}

#[test]
fn capsule_order_empty_and_legacy_membership() {
    let profile = json!({"watch":[{"name":"a"},{"name":"ai.v"},{"name":"b"}],"windows":[]});
    let snapshot = load_profile(Path::new("legacy.livedebug"), profile, None).unwrap();
    let loaded: Value = serde_json::from_str(&snapshot).unwrap();
    assert_eq!(loaded["profile"]["hud_vars"], json!(["a", "b"]));
    for names in [json!(["b", "a"]), json!([])] {
        let patch = json!({"watch":[[0,""],[2,""]],"hud_vars":names,"ai_vars":["a"]});
        let (path, saved) = edited(&snapshot, &patch.to_string()).unwrap();
        let reopened: Value =
            serde_json::from_str(&load_profile(&path, saved, None).unwrap()).unwrap();
        assert_eq!(reopened["profile"]["hud_vars"], names);
        assert_eq!(reopened["profile"]["ai_vars"], json!(["a"]));
        assert_eq!(reopened["profile"]["watch"][0]["name"], "a");
    }
    assert!(edited(&snapshot, r#"{"watch":[],"hud_vars":[42]}"#).is_err());
}

#[test]
fn scope_settings_round_trip_without_creating_a_probe_watch() {
    let project = json!({"watch":[{"name":"sensor"}],"windows":[{"kind":"math"}]});
    let snapshot = load_profile(Path::new("scope.livedebug"), project, None).unwrap();
    let analysis = json!({"version":1, "math":[{"name":"d","inputs":["sensor"],"expr":"diff(A)"}],
                          "trigger":{"mode":"single","kind":"fall","source":"d","level":-1.25}});
    let hud = json!({"shown":true,"x":320,"y":80,"collapsed":true});
    let groups = json!([{"number":2,"math":false,"members":["sensor"]},
                        {"number":2,"math":true,"members":[]}]);
    let patch = json!({"watch":[[0,""]],"analysis":analysis,"math_hud":hud,"capsules":groups});
    let (path, saved) = edited(&snapshot, &patch.to_string()).unwrap();
    let reopened: Value = serde_json::from_str(&load_profile(&path, saved, None).unwrap()).unwrap();
    assert_eq!(reopened["profile"]["analysis"], analysis);
    assert_eq!(reopened["profile"]["windows"], json!([]));
    assert_eq!(reopened["profile"]["math_hud"], hud);
    assert_eq!(reopened["profile"]["capsules"], groups);
    assert_eq!(reopened["profile"]["watch"].as_array().unwrap().len(), 1);
}
