//! Persistent Material Design 3 UI configuration and 12 curated theme palettes matching `live_debug/core.py`.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

fn parse_hex(hex: &str) -> (u8, u8, u8) {
    let h = hex.trim_start_matches('#');
    if h.len() != 6 {
        return (0, 0, 0);
    }
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
    (r, g, b)
}

fn mix_hex(a: &str, b: &str, t: f64) -> String {
    let (ra, ga, ba) = parse_hex(a);
    let (rb, gb, bb) = parse_hex(b);
    let blend = |x: u8, y: u8| -> u8 {
        ((x as f64) * (1.0 - t) + (y as f64) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format!(
        "#{:02X}{:02X}{:02X}",
        blend(ra, rb),
        blend(ga, gb),
        blend(ba, bb)
    )
}

#[allow(clippy::too_many_arguments)]
fn build_theme(
    theme_id: &str,
    label: &str,
    polarity: &str,
    win_bg: &str,
    plot_bg: &str,
    surface: &str,
    fg: &str,
    primary: &str,
    container: &str,
) -> Value {
    let is_dark = polarity == "dark";
    json!({
        "theme_id": theme_id,
        "label": label,
        "theme": polarity,
        "win_bg": win_bg,
        "fg": fg,
        "entry_bg": mix_hex(surface, if is_dark { fg } else { win_bg }, if is_dark { 0.08 } else { 0.18 }),
        "plot_bg": plot_bg,
        "plot_fg": fg,
        "grid": mix_hex(plot_bg, fg, if is_dark { 0.11 } else { 0.13 }),
        "btn_bg": mix_hex(surface, if is_dark { fg } else { "#8E9AAF" }, if is_dark { 0.13 } else { 0.18 }),
        "btn_active": mix_hex(surface, primary, 0.28),
        "accent": primary,
        "primary": primary,
        "primary_active": mix_hex(primary, if is_dark { "#FFFFFF" } else { "#000000" }, 0.18),
        "on_primary": if is_dark { "#0A101C" } else { "#FFFFFF" },
        "primary_container": container,
        "on_primary_container": mix_hex(fg, if is_dark { "#FFFFFF" } else { "#000000" }, if is_dark { 0.35 } else { 0.25 }),
        "head_bg": surface,
        "side_bg": surface,
        "tab_bg": mix_hex(surface, win_bg, 0.25),
        "sel_bg": container,
        "status_bg": mix_hex(win_bg, surface, 0.65),
        "hover": mix_hex(surface, primary, 0.18),
        "muted": mix_hex(fg, plot_bg, if is_dark { 0.35 } else { 0.32 }),
        "border": mix_hex(surface, fg, if is_dark { 0.24 } else { 0.22 }),
        "ok": if is_dark { "#4ADE80" } else { "#15803D" },
        "warn": if is_dark { "#FBBF24" } else { "#B45309" },
        "danger": if is_dark { "#F87171" } else { "#DC2626" },
        "axis": mix_hex(fg, plot_bg, 0.42),
    })
}

pub fn theme_presets() -> Vec<Value> {
    vec![
        json!({
            "theme_id": "dark",
            "label": "深邃暮蓝 · Dark",
            "theme": "dark",
            "win_bg": "#10131A",
            "fg": "#E6EAF4",
            "entry_bg": "#23293A",
            "plot_bg": "#131722",
            "plot_fg": "#E6EAF4",
            "grid": "#212737",
            "btn_bg": "#2B3348",
            "btn_active": "#36405A",
            "accent": "#8AB4F8",
            "primary": "#8AB4F8",
            "primary_active": "#A6C6FA",
            "on_primary": "#062B66",
            "primary_container": "#264170",
            "on_primary_container": "#DCE8FF",
            "head_bg": "#191E2B",
            "side_bg": "#191E2B",
            "tab_bg": "#23293A",
            "sel_bg": "#264170",
            "status_bg": "#161B26",
            "hover": "#2E364B",
            "muted": "#A4AEC4",
            "border": "#3E4761",
            "ok": "#7AD49B",
            "warn": "#FAD46B",
            "danger": "#F29D9A",
            "axis": "#8792AA",
        }),
        build_theme("neon", "赛博霓虹 · Neon", "dark", "#0F172A", "#131C31", "#1E293B", "#E2E8F0", "#38BDF8", "#1E4268"),
        build_theme("cyber", "深灰青脉 · Cyber", "dark", "#0B0C10", "#10161E", "#1F2833", "#E8F0F2", "#66FCF1", "#1F4F52"),
        build_theme("ide", "代码极客 · VS Dark", "dark", "#18191B", "#1E1E1E", "#252526", "#E2E4E9", "#3794FF", "#1E466E"),
        build_theme("crypto", "电光暗紫 · Violet", "dark", "#09090B", "#111116", "#18181B", "#F4F4F5", "#A78BFA", "#4C1D95"),
        build_theme("forest", "暗林护眼 · Forest", "dark", "#062013", "#0A2B1B", "#123D26", "#DCFCE7", "#4ADE80", "#166534"),
        json!({
            "theme_id": "light",
            "label": "柔雾晴空 · Light",
            "theme": "light",
            "win_bg": "#BAC2D0",
            "fg": "#181D27",
            "entry_bg": "#B0B9C9",
            "plot_bg": "#C5CCD9",
            "plot_fg": "#181D27",
            "grid": "#B1BACB",
            "btn_bg": "#A6B1C4",
            "btn_active": "#98A4BA",
            "accent": "#2855AC",
            "primary": "#2855AC",
            "primary_active": "#1E448F",
            "on_primary": "#FFFFFF",
            "primary_container": "#A2B7E4",
            "on_primary_container": "#082254",
            "head_bg": "#B4BDCD",
            "side_bg": "#B4BDCD",
            "tab_bg": "#AAB4C6",
            "sel_bg": "#A2B7E4",
            "status_bg": "#ADB7C8",
            "hover": "#9EAAC0",
            "muted": "#3F485A",
            "border": "#8894AA",
            "ok": "#136D32",
            "warn": "#8A5000",
            "danger": "#AE231B",
            "axis": "#535C6E",
        }),
        build_theme("indigo", "靛蓝仪表 · Indigo", "light", "#B6BECE", "#C2C9D8", "#AEBACF", "#1A2334", "#4338CA", "#A3B0DE"),
        build_theme("teal", "水鸭青润 · Teal", "light", "#B0C7C4", "#BCD0CD", "#A6C0BD", "#112C29", "#0F766E", "#96C7BF"),
        build_theme("ocean", "海空澄蓝 · Ocean", "light", "#B1C4D3", "#BCCEDB", "#A7BCCC", "#0C3F5E", "#0284C7", "#9CC2DE"),
        build_theme("paper", "暖纸阅读 · Paper", "light", "#C3B9A5", "#CCC3AF", "#B8AE9A", "#38302C", "#7C6A58", "#B2A087"),
        build_theme("lavender", "薰衣淡紫 · Lavender", "light", "#BEB7CF", "#C7C0D8", "#B4ACCB", "#26163B", "#6D28D9", "#B2A4D8"),
    ]
}

pub fn default_config() -> Map<String, Value> {
    let mut m = Map::new();
    for key in [
        "last_dir",
        "last_dir_elf",
        "last_dir_project",
        "last_dir_csv",
        "last_dir_model",
        "last_dir_svd",
        "last_dir_bg",
    ] {
        m.insert(key.into(), json!(""));
    }
    m.insert("custom_themes".into(), json!([]));
    m.insert("ui_contrast".into(), json!(100));
    m.insert("glass_opacity".into(), json!(92));
    m.insert("panel_anim_ms".into(), json!(240));
    m.insert("theme_id".into(), json!("dark"));
    m.insert("bg_image".into(), json!(""));
    m.insert("bg_fit".into(), json!("cover"));
    m.insert("bg_blur".into(), json!(0));
    m.insert("bg_opacity".into(), json!(0.85));
    m.insert("bg_dim".into(), json!(0.25));
    m.insert("bg_win_opacity".into(), json!(1.0));
    m.insert("win_opacity".into(), json!(1.0));
    m.insert("recent_svds".into(), json!([]));
    m.insert("animations".into(), json!(true));
    m.insert("ui_font".into(), json!("Noto Sans CJK SC"));
    m.insert("ui_font_size".into(), json!(10));
    m.insert("log_font_size".into(), json!(8));
    m.insert("wave_style".into(), json!("散点"));
    m.insert("wave_line_width".into(), json!(1.0));
    m.insert("default_speed_khz".into(), json!(4000));
    m.insert("default_poll_ms".into(), json!(0.5));
    m.insert("prefer_hss".into(), json!(true));
    m.insert("adaptive_poll_pace".into(), json!(true));
    m.insert("auto_reload_elf".into(), json!(true));
    m.insert("wave_max_hz".into(), json!(1000));
    m.insert("wave_quality_marks".into(), json!(false));
    m.insert("exact_cache_s".into(), json!(300));
    m.insert("archive_compress".into(), json!(false));
    m.insert("session_enabled".into(), json!(true));
    m.insert("session_gb".into(), json!(5.0));
    m.insert("session_days".into(), json!(30));
    m.insert("csv_mode".into(), json!("等间隔重采样 (Ozone)"));
    m.insert("csv_decimals".into(), json!(9));
    m.insert("auto_check_update".into(), json!(true));
    m.insert("skipped_update_version".into(), json!(""));
    m.insert("workspace_presets".into(), json!({}));
    m.insert("hud_x".into(), json!(16));
    m.insert("hud_y".into(), json!(44));
    m.insert("hud_collapsed".into(), json!(true));
    m
}

pub fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

pub fn cwd_dir() -> String {
    std::env::current_dir()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .unwrap_or_else(home_dir)
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.2} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn file_type_label(path: &Path, is_dir: bool) -> &'static str {
    if is_dir {
        return "Folder";
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "elf" | "axf" | "out" => "可执行文件",
        "3mf" | "zip" => "Zip 归档文件",
        "stl" => "3D 模型文件",
        "svd" | "xml" => "XML 文档",
        "livedebug" | "json" | "csv" | "txt" | "md" | "c" | "h" | "cpp" => "纯文本文档",
        "png" | "jpg" | "jpeg" | "webp" | "bmp" => "图像文件",
        _ => "文件",
    }
}

pub fn list_directory_json(dir_path: &str, exts_csv: &str) -> String {
    let requested = if dir_path.trim().is_empty() {
        PathBuf::from(cwd_dir())
    } else {
        PathBuf::from(dir_path.trim())
    };
    let dir = if requested.is_dir() {
        requested
    } else {
        requested
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(home_dir()))
    };
    let exts: Vec<String> = exts_csv
        .split([',', ';', ' '])
        .map(|s| s.trim().trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut entries: Vec<(bool, String, Value)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let meta = entry.metadata().ok();
            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
            if !is_dir && !exts.is_empty() {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !exts.iter().any(|e| e == &ext) {
                    continue;
                }
            }
            let size_bytes = if is_dir { 0 } else { meta.as_ref().map_or(0, |m| m.len()) };
            let mtime_secs = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            entries.push((
                !is_dir,
                name.to_ascii_lowercase(),
                json!({
                    "name": name,
                    "path": path.to_string_lossy(),
                    "is_dir": is_dir,
                    "size_bytes": size_bytes,
                    "size_text": if is_dir { String::new() } else { format_size(size_bytes) },
                    "type_label": file_type_label(&path, is_dir),
                    "mtime": mtime_secs,
                }),
            ));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let parent = dir
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_else(|_| "home".into());
    let home = PathBuf::from(home_dir());
    let mut places = vec![
        json!({"icon":"🖥","label":"Computer (/)","path":"/"}),
        json!({"icon":"📁","label":user,"path":home}),
    ];
    for label in ["桌面", "Desktop", "下载", "Downloads"] {
        let path = home.join(label);
        if path.is_dir() {
            places.push(json!({"icon":"📁","label":label,"path":path}));
        }
    }
    json!({
        "dir": dir.to_string_lossy(),
        "parent": parent,
        "home": home_dir(),
        "places": places,
        "user": user,
        "entries": entries.into_iter().map(|(_, _, v)| v).collect::<Vec<_>>(),
    })
    .to_string()
}

pub fn create_directory(path: &str) -> Result<String, String> {
    let p = Path::new(path.trim());
    if path.trim().is_empty() {
        return Err("目录名不能为空".into());
    }
    std::fs::create_dir_all(p).map_err(|e| format!("创建文件夹失败: {e}"))?;
    Ok(p.to_string_lossy().to_string())
}

pub fn save_text_file(path: &str, content: &str) -> Result<String, String> {
    let p = Path::new(path.trim());
    if path.trim().is_empty() {
        return Err("文件路径不能为空".into());
    }
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(p, content).map_err(|e| format!("写入文件失败: {e}"))?;
    Ok(p.to_string_lossy().to_string())
}

pub fn reset_ui_config() -> Result<String, String> {
    let defaults = Value::Object(default_config()).to_string();
    save_ui_config(&defaults)
}

pub(crate) fn config_path() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("LiveDebug").join("quick_config.json");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home)
            .join(".config")
            .join("LiveDebug")
            .join("quick_config.json");
    }
    PathBuf::from("quick_config.json")
}

fn merge_config(merged: &mut Map<String, Value>, patch: &Map<String, Value>) {
    merged.extend(patch.clone());
    // Accept older Quick configurations and keep both spellings in sync.
    if let Some(opacity) = patch
        .get("win_opacity")
        .or_else(|| patch.get("bg_win_opacity"))
    {
        merged.insert("win_opacity".into(), opacity.clone());
        merged.insert("bg_win_opacity".into(), opacity.clone());
    }
    if let Some(paths) = patch.get("recent_svds") {
        let mut recent = Vec::new();
        for path in paths
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !path.trim().is_empty() && !recent.contains(&path) {
                recent.push(path);
                if recent.len() == 12 {
                    break;
                }
            }
        }
        merged.insert("recent_svds".into(), json!(recent));
    }
}

fn custom_theme(raw: &Value) -> Result<Value, String> {
    let field = |key: &str| {
        raw[key]
            .as_str()
            .ok_or_else(|| format!("缺少主题字段 {key}"))
    };
    let id = field("theme_id")?;
    let label = field("label")?.trim();
    let mode = field("theme")?;
    if id.is_empty()
        || id.len() > 96
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        || label.is_empty()
        || label.chars().count() > 48
        || label.chars().any(char::is_control)
        || !matches!(mode, "dark" | "light")
    {
        return Err("主题标识、名称或模式无效".into());
    }
    let color = |key: &str| {
        let s = field(key)?;
        if s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(s)
        } else {
            Err(format!("主题颜色 {key} 必须为 #RRGGBB"))
        }
    };
    let mut theme = build_theme(
        id,
        label,
        mode,
        color("win_bg")?,
        color("plot_bg")?,
        color("head_bg")?,
        color("fg")?,
        color("primary")?,
        color("primary_container")?,
    );
    // Validate optional palette entries too, but always derive them from the seeds.
    for key in theme.as_object().unwrap().keys() {
        if !matches!(key.as_str(), "theme_id" | "label" | "theme") && raw.get(key).is_some() {
            color(key)?;
        }
    }
    theme["builtin"] = json!(false);
    Ok(theme)
}

pub fn import_theme(path: &str) -> Result<String, String> {
    use std::io::Read;
    if !Path::new(path)
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 65536)
    {
        return Err("请选择不超过 64 KiB 的主题文件".into());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let raw =
        serde_json::from_reader(file.take(65537)).map_err(|e| format!("主题 JSON 无效: {e}"))?;
    Ok(custom_theme(&raw)?.to_string())
}

fn normalize(config: &mut Map<String, Value>, strict: bool) -> Result<Vec<Value>, String> {
    for (key, min, max, default) in [
        ("ui_contrast", 80, 140, 100),
        ("glass_opacity", 45, 100, 92),
        ("panel_anim_ms", 0, 600, 240),
    ] {
        let n = config[key].as_i64().unwrap_or(default).clamp(min, max);
        config.insert(key.into(), json!(n));
    }
    let mut presets = theme_presets();
    for p in &mut presets {
        p["builtin"] = json!(true);
    }
    let count = presets.len();
    let mut ids: std::collections::HashSet<Value> =
        presets.iter().map(|p| p["theme_id"].clone()).collect();
    if strict && !config["custom_themes"].is_array() {
        return Err("自定义主题必须为数组".into());
    }
    for raw in config["custom_themes"].as_array().into_iter().flatten() {
        match custom_theme(raw) {
            Ok(p) if ids.insert(p["theme_id"].clone()) => presets.push(p),
            Ok(_) if strict => return Err("主题标识重复".into()),
            Err(e) if strict => return Err(e),
            _ => (),
        }
    }
    config.insert("custom_themes".into(), json!(&presets[count..]));
    if !ids.contains(&config["theme_id"]) {
        config.insert("theme_id".into(), json!("dark"));
    }
    Ok(presets)
}

fn load_from(path: &Path) -> Value {
    let mut merged = default_config();
    if let Ok(raw) = std::fs::read_to_string(path) {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw) {
            merge_config(&mut merged, &obj);
        }
    }
    let presets = normalize(&mut merged, false).expect("lenient configuration recovery");
    json!({
        "config": Value::Object(merged),
        "presets": presets,
    })
}

fn save_to(path: &Path, patch_json: &str) -> Result<Value, String> {
    let patch: Value =
        serde_json::from_str(patch_json).map_err(|e| format!("配置 JSON 无效: {e}"))?;
    let Some(obj) = patch.as_object() else {
        return Err("配置必须为 JSON 对象".into());
    };
    let mut merged = match load_from(path)["config"].clone() {
        Value::Object(m) => m,
        _ => default_config(),
    };
    merge_config(&mut merged, obj);
    let presets = normalize(&mut merged, true)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let text =
        serde_json::to_string_pretty(&Value::Object(merged.clone())).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| format!("写入配置失败: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("替换配置文件失败: {e}"))?;
    Ok(json!({
        "ok": true,
        "config": Value::Object(merged),
        "presets": presets,
    }))
}

pub fn load_ui_config() -> String {
    load_from(&config_path()).to_string()
}

pub fn save_ui_config(patch_json: &str) -> Result<String, String> {
    save_to(&config_path(), patch_json).map(|v| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_theme_roundtrip_and_limits() {
        let dir = std::env::temp_dir().join(format!("ld_custom_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let file = dir.join("theme.json");
        let mut seed = json!({"theme_id":"custom-1","label":"薄荷","theme":"dark","win_bg":"#101010","plot_bg":"#111111","head_bg":"#222222","fg":"#FFFFFF","primary":"#99FFCC","primary_container":"#334455"});
        let patch = json!({"theme_id":"custom-1","custom_themes":[seed],"ui_contrast":145,"glass_opacity":20,"panel_anim_ms":800});
        save_to(&path, &patch.to_string()).unwrap();
        let loaded = load_from(&path);
        let c = &loaded["config"];
        assert_eq!(c["theme_id"], "custom-1");
        assert_eq!(
            (&c["ui_contrast"], &c["glass_opacity"], &c["panel_anim_ms"]),
            (&json!(140), &json!(45), &json!(600))
        );
        assert_eq!(loaded["presets"][0]["builtin"], true);
        let p = &loaded["presets"][12];
        assert_eq!(p["builtin"], false);
        assert!(p["border"].is_string());
        save_text_file(file.to_str().unwrap(), &p.to_string()).unwrap();
        assert_eq!(import_theme(file.to_str().unwrap()).unwrap(), p.to_string());
        seed["primary"] = json!("#abcdef");
        let updated = save_to(
            &path,
            &json!({"custom_themes":[seed],"ui_contrast":0,"glass_opacity":101,"panel_anim_ms":-1})
                .to_string(),
        )
        .unwrap();
        assert_eq!(updated["presets"][12]["accent"], "#abcdef");
        let c = &updated["config"];
        assert_eq!(
            (&c["ui_contrast"], &c["glass_opacity"], &c["panel_anim_ms"]),
            (&json!(80), &json!(100), &json!(0))
        );
        for bad in [json!("red"), json!("#12zz99"), json!("#汉字"), Value::Null] {
            seed["primary"] = bad;
            save_text_file(file.to_str().unwrap(), &seed.to_string()).unwrap();
            assert!(import_theme(file.to_str().unwrap()).is_err());
            assert!(save_to(&path, &json!({"custom_themes":[seed]}).to_string()).is_err());
        }
        save_text_file(file.to_str().unwrap(), "{broken").unwrap();
        assert!(import_theme(file.to_str().unwrap()).is_err());
        assert!(save_to(&path, r#"{"custom_themes":{}}"#).is_err());
        assert!(save_to(&path, &json!({"custom_themes":[p,p]}).to_string()).is_err());
        assert_eq!(load_from(&path)["config"]["theme_id"], "custom-1");
        let removed = save_to(&path, r#"{"custom_themes":[]}"#).unwrap();
        assert_eq!(removed["config"]["theme_id"], "dark");
        assert_eq!(removed["presets"].as_array().unwrap().len(), 12);
        let corrupt = json!({"custom_themes":[null,seed,p],"theme_id":"missing"});
        std::fs::write(&path, corrupt.to_string()).unwrap();
        let recovered = load_from(&path);
        assert_eq!(recovered["config"]["theme_id"], "dark");
        assert_eq!(recovered["presets"].as_array().unwrap().len(), 13);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn persists_export_and_display_settings_and_limits_recent_svds() {
        let path = std::env::temp_dir().join(format!("ld_svd_cfg_{}.json", std::process::id()));
        let mut paths = vec![json!("a.svd"), json!(""), json!(42), json!("a.svd")];
        paths.extend((0..15).map(|i| json!(format!("{i}.svd"))));
        let patch = json!({"recent_svds": paths, "bg_blur": 25, "win_opacity": 0.7,
            "csv_mode": "raw", "csv_decimals": 12, "animations": false});
        save_to(&path, &patch.to_string()).unwrap();
        let cfg = &load_from(&path)["config"];
        for key in [
            "bg_blur",
            "win_opacity",
            "csv_mode",
            "csv_decimals",
            "animations",
        ] {
            assert_eq!(cfg[key], patch[key]);
        }
        assert_eq!(cfg["bg_win_opacity"], 0.7);
        let recent = cfg["recent_svds"].as_array().unwrap();
        assert_eq!(recent.len(), 12);
        assert_eq!(recent[0], "a.svd");
        assert_eq!(recent[1], "0.svd");
        assert_eq!(recent[11], "10.svd");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn generates_twelve_m3_presets_and_persists_config_atomically() {
        let presets = theme_presets();
        assert_eq!(presets.len(), 12);
        assert_eq!(presets[0]["theme_id"], "dark");
        assert_eq!(presets[6]["theme_id"], "light");
        assert_eq!(presets[11]["theme_id"], "lavender");

        let dir = std::env::temp_dir().join(format!(
            "ld_cfg_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("quick_config.json");
        let initial = load_from(&path);
        assert_eq!(initial["config"]["theme_id"], "dark");
        assert_eq!(initial["config"]["skipped_update_version"], "");
        assert_eq!(initial["config"]["wave_quality_marks"], false);
        save_to(&path, r#"{"wave_quality_marks":true}"#).unwrap();
        save_to(&path, r#"{"skipped_update_version":"v2.0.0"}"#).unwrap();
        let saved = save_to(
            &path,
            r#"{"theme_id":"cyber","bg_win_opacity":0.85,"animations":false}"#,
        )
        .unwrap();
        assert_eq!(saved["config"]["theme_id"], "cyber");
        assert_eq!(saved["config"]["bg_win_opacity"], 0.85);
        assert_eq!(saved["config"]["animations"], false);

        let reloaded = load_from(&path);
        assert_eq!(reloaded["config"]["theme_id"], "cyber");
        assert_eq!(reloaded["config"]["skipped_update_version"], "v2.0.0");
        assert_eq!(reloaded["config"]["default_speed_khz"], 4000);
        assert_eq!(reloaded["config"]["wave_quality_marks"], true);

        // Verify directory listing and text export helper used by ThemedFileDialog / FaultDialog
        let txt_path = dir.join("report.txt");
        let elf_path = dir.join("fw.elf");
        save_text_file(txt_path.to_str().unwrap(), "hello fault").unwrap();
        save_text_file(elf_path.to_str().unwrap(), "ELF").unwrap();
        let listed: Value =
            serde_json::from_str(&list_directory_json(dir.to_str().unwrap(), "elf")).unwrap();
        assert_eq!(listed["places"][0]["path"], "/");
        assert_eq!(listed["places"][1]["path"], home_dir());
        assert_eq!(initial["config"]["last_dir_elf"], "");
        save_to(&path, r#"{"last_dir_elf":"/fw","last_dir_model":"/parts"}"#).unwrap();
        save_to(&path, r#"{"last_dir_csv":"/logs"}"#).unwrap();
        let dirs = &load_from(&path)["config"];
        assert_eq!(dirs["last_dir_elf"], "/fw");
        assert_eq!(dirs["last_dir_model"], "/parts");
        assert_eq!(dirs["last_dir_csv"], "/logs");
        let entries = listed["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["name"], "fw.elf");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
