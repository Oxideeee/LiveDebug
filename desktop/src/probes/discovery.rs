use serde_json::{json, Value};
use std::{fs, path::Path};
pub(super) fn normalize_probe_id(id: &str) -> Option<&'static str> {
    Some(
        match id
            .trim()
            .to_ascii_lowercase()
            .replace(['-', '_'], "")
            .as_str()
        {
            "jlink" | "segger" => "jlink",
            "stlink" => "stlink",
            "cmsisdap" | "daplink" | "picoprobe" => "cmsis-dap",
            "probers" => "probe-rs",
            "openocd" => "openocd",
            "pyocd" => "pyocd",
            "gdbserver" | "gdb" => "gdb",
            "demo" | "mock" => "mock",
            "multi" => "multi",
            _ => return None,
        },
    )
}
pub(super) fn parse_host_port(s: &str) -> Option<(&str, u16)> {
    let s = s.trim();
    let (h, p) = s.rsplit_once(':').unwrap_or(("", s));
    let h = h.trim();
    let h = if h.is_empty() {
        "127.0.0.1"
    } else if h.starts_with('[') {
        h.strip_prefix('[')?.strip_suffix(']')?
    } else {
        h
    };
    Some((h, p.parse::<u16>().ok().filter(|p| *p != 0)?))
}
pub(super) fn resolve_openocd_target_script(device: &str, scripts: Option<&Path>) -> String {
    let d = device.trim();
    if d.ends_with(".cfg") {
        return d.into();
    }
    let lower = d.to_ascii_lowercase();
    let mut names = vec![];
    for prefix in [
        "stm32l4r", "stm32l4s", "stm32l4p", "stm32l4q", "stm32c0", "stm32f0", "stm32f1", "stm32f2",
        "stm32f3", "stm32f4", "stm32f7", "stm32g0", "stm32g4", "stm32h5", "stm32h7", "stm32l0",
        "stm32l1", "stm32l4", "stm32l5", "stm32u0", "stm32u5", "stm32wba", "stm32wb", "stm32wl",
        "nrf52", "nrf51", "rp2040", "rp2350", "gd32f1", "gd32f3", "gd32f4", "gd32e23", "lpc55",
    ] {
        if lower.starts_with(prefix) {
            match prefix {
                "stm32l4r" | "stm32l4s" | "stm32l4p" | "stm32l4q" => {
                    names.extend(["stm32l4plusx".into(), "stm32l4x".into()])
                }
                "nrf52" | "nrf51" | "rp2040" | "rp2350" => names.push(prefix.into()),
                "lpc55" => names.push("lpc55xx".into()),
                _ => {
                    names.push(format!("{prefix}x"));
                    if matches!(prefix, "stm32l0" | "stm32l1") {
                        names.push(prefix.into())
                    } else if prefix.starts_with("gd32f") {
                        names.push(format!("{}x", prefix.replace("gd", "stm")))
                    }
                }
            }
            break;
        }
    }
    if names.is_empty() {
        names.push("stm32f4x".into())
    }
    let paths: Vec<_> = names.iter().map(|n| format!("target/{n}.cfg")).collect();
    paths
        .iter()
        .find(|p| scripts.is_some_and(|s| s.join(p).is_file()))
        .unwrap_or(&paths[0])
        .clone()
}
pub(super) fn resolve_probe_rs_chip(device: &str) -> Vec<String> {
    let d = device.trim();
    if d.is_empty() {
        return vec!["STM32F407IGTx".into()];
    }
    let mut c = vec![d.into()];
    let upper = d.to_ascii_uppercase();
    let stem = upper.strip_suffix("TR").unwrap_or(&upper);
    if stem.starts_with("STM32")
        && stem.len() >= 11
        && stem.bytes().all(|b| b.is_ascii_alphanumeric())
        && stem.as_bytes()[stem.len() - 2].is_ascii_alphabetic()
    {
        c.extend(["Tx", "T6", "Hx"].map(|s| format!("{stem}{s}")))
    }
    c
}
pub(super) fn classify(vid: &str, pid: &str, product: &str) -> Option<&'static str> {
    let name = product.to_lowercase();
    match (vid, pid) {
        ("1366", _) => Some("jlink"),
        ("0483", p) if p.starts_with("37") => Some("stlink"),
        ("0d28", "0204") | ("2e8a", "000c") | ("c251", "f001") | ("1fc9", "0143") => {
            Some("cmsis-dap")
        }
        _ if ["cmsis-dap", "cmsisdap", "daplink"]
            .iter()
            .any(|s| name.contains(s)) =>
        {
            Some("cmsis-dap")
        }
        ("1a86", "8010") | ("303a", "1001") => Some("probe-rs"),
        _ => None,
    }
}
fn info(kind: &str, serial: &str, vid: &str, pid: &str, label: &str) -> Value {
    let serial = if kind == "stlink" && serial.len() < 4 {
        ""
    } else {
        serial
    };
    let target = if kind == "probe-rs" && serial.is_empty() {
        format!("{vid}:{pid}")
    } else if kind == "probe-rs" {
        format!("{vid}:{pid}:{serial}")
    } else {
        serial.to_owned()
    };
    json!({"driver":kind,"probe_id":kind,"mode":format!("{kind}:{target}"),"serial":serial,"vid":vid,"pid":pid,"label":format!("{kind} {label} {serial}")})
}
pub(super) fn scan(root: &Path) -> Vec<Value> {
    let mut dirs: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .filter_map(|p| {
            let get = |k: &str| {
                fs::read_to_string(p.join(k))
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            };
            let vid = get("idVendor").to_lowercase();
            let pid = get("idProduct").to_lowercase();
            if vid.len() != 4 || pid.len() != 4 {
                return None;
            }
            let product = get("product");
            let kind = classify(&vid, &pid, &product)?;
            Some(info(kind, &get("serial"), &vid, &pid, &product))
        })
        .collect()
}
pub(super) fn merge(items: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for mut item in items {
        if item["driver"] == "jlink" {
            if let Some(sn) = item["serial"].as_str().and_then(|s| s.parse::<u32>().ok()) {
                item["serial"] = json!(sn.to_string());
                item["mode"] = json!(format!("jlink:{sn}"))
            }
            item["probe_id"] = json!("jlink");
            item["vid"] = json!("1366");
            if item["pid"].is_null() {
                item["pid"] = json!("")
            }
        }
        if let Some(old) = out
            .iter_mut()
            .find(|v| v["driver"] == item["driver"] && v["serial"] == item["serial"])
        {
            if old["pid"] == "" {
                old["pid"] = item["pid"].clone()
            }
        } else {
            out.push(item)
        }
    }
    out
}
pub fn discover_all_probes() -> String {
    let mut items: Vec<Value> =
        serde_json::from_str(&crate::jlink::discover_probes()).unwrap_or_default();
    items.extend(scan(Path::new("/sys/bus/usb/devices")));
    #[cfg(feature = "probe-rs")]
    for p in probe_rs::probe::list::Lister::new().list_all() {
        let vid = format!("{:04x}", p.vendor_id);
        let pid = format!("{:04x}", p.product_id);
        let kind = classify(&vid, &pid, &format!("{} {}", p.identifier, p.probe_type()))
            .unwrap_or("probe-rs");
        items.push(info(
            kind,
            p.serial_number.as_deref().unwrap_or_default(),
            &vid,
            &pid,
            &p.identifier,
        ))
    }
    json!(merge(items)).to_string()
}
