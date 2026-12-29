//! CMSIS-SVD XML parser, bitfield decoder, and built-in STM32 demo peripheral model.
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const MAX_SVD_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DIM_ITEMS: usize = 512;
const MAX_CLUSTER_DEPTH: u8 = 8;

#[derive(Clone)]
struct SvdField {
    name: String,
    description: String,
    bit_offset: u32,
    bit_width: u32,
    access: String,
    read_action: String,
    modified_write_values: String,
    enums: Map<String, Value>,
}

#[derive(Clone)]
struct SvdRegister {
    name: String,
    display_name: String,
    description: String,
    address_offset: u64,
    addr: u64,
    size_bits: u32,
    reset_value: Option<u64>,
    access: String,
    read_action: String,
    modified_write_values: String,
    fields: Vec<SvdField>,
}

fn parse_int(text: &str) -> Option<u64> {
    let raw: String = text.trim().chars().filter(|&c| c != '_').collect();
    if raw.is_empty() {
        return None;
    }
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).ok();
    }
    if let Some(bin) = raw.strip_prefix("0b").or_else(|| raw.strip_prefix("0B")) {
        return u64::from_str_radix(bin, 2).ok();
    }
    if let Some(hash_bin) = raw.strip_prefix('#') {
        let norm: String = hash_bin
            .chars()
            .map(|c| if c == 'x' || c == 'X' { '0' } else { c })
            .collect();
        return u64::from_str_radix(&norm, 2).ok();
    }
    raw.parse::<u64>().ok()
}

fn parse_enum_value(text: &str) -> Option<u64> {
    let raw: String = text.trim().chars().filter(|&c| c != '_').collect();
    if raw.is_empty() || raw.starts_with('#') {
        return None;
    }
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        return (!hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u64::from_str_radix(hex, 16).ok())
            .flatten();
    }
    if let Some(bin) = raw.strip_prefix("0b").or_else(|| raw.strip_prefix("0B")) {
        return (!bin.is_empty() && bin.bytes().all(|b| matches!(b, b'0' | b'1')))
            .then(|| u64::from_str_radix(bin, 2).ok())
            .flatten();
    }
    raw.parse::<u64>().ok()
}

fn child_elem<'a, 'input>(node: Node<'a, 'input>, tag: &str) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
}

fn child_text(node: Node<'_, '_>, tag: &str) -> String {
    child_elem(node, tag)
        .and_then(|n| n.text())
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

fn norm_access(raw: &str, default: &str) -> String {
    let txt = raw.trim().to_ascii_lowercase();
    if txt.is_empty() {
        return default.to_owned();
    }
    match txt.as_str() {
        "read-only" => "RO".into(),
        "write-only" => "WO".into(),
        "read-write" => "RW".into(),
        "writeonce" => "WO1".into(),
        "read-writeonce" => "RW1".into(),
        other => other.to_ascii_uppercase().chars().take(4).collect(),
    }
}

fn expand_dim_indices(dim: usize, dim_index: &str) -> Vec<String> {
    let count = dim.min(MAX_DIM_ITEMS);
    if count == 0 {
        return vec![String::new()];
    }
    let raw = dim_index.trim();
    if !raw.is_empty() {
        if raw.contains(',') {
            let items: Vec<String> = raw
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            if items.len() == count {
                return items;
            }
        }
        if let Some((lo_s, hi_s)) = raw.split_once('-') {
            let lo_s = lo_s.trim();
            let hi_s = hi_s.trim();
            if let (Ok(lo), Ok(hi)) = (lo_s.parse::<u64>(), hi_s.parse::<u64>()) {
                if hi >= lo && (hi - lo + 1) as usize == count {
                    return (lo..=hi).map(|i| i.to_string()).collect();
                }
            }
            if lo_s.len() == 1 && hi_s.len() == 1 {
                let lo = lo_s.as_bytes()[0];
                let hi = hi_s.as_bytes()[0];
                if lo.is_ascii_alphabetic()
                    && hi.is_ascii_alphabetic()
                    && hi >= lo
                    && (hi - lo + 1) as usize == count
                {
                    return (lo..=hi).map(|c| (c as char).to_string()).collect();
                }
            }
        }
    }
    (0..count).map(|i| i.to_string()).collect()
}

fn subst_dim(text: &str, idx: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    if text.contains("[%s]") {
        text.replace("[%s]", idx)
    } else if text.contains("%s") {
        text.replace("%s", idx)
    } else if idx.is_empty() {
        text.to_owned()
    } else {
        format!("{text}{idx}")
    }
}

fn parse_bit_range(raw: &str) -> Option<(u32, u32)> {
    let inner = raw.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (a_s, b_s) = inner.split_once(':')?;
    let a: u32 = a_s.trim().parse().ok()?;
    let b: u32 = b_s.trim().parse().ok()?;
    let (msb, lsb) = if a >= b { (a, b) } else { (b, a) };
    Some((lsb, msb - lsb + 1))
}

fn parse_field(node: Node<'_, '_>, parent_access: &str) -> Option<SvdField> {
    let name = child_text(node, "name");
    if name.is_empty() {
        return None;
    }
    let description = child_text(node, "description");
    let access = norm_access(&child_text(node, "access"), parent_access);
    let (bit_offset, bit_width) = parse_bit_range(&child_text(node, "bitRange"))
        .or_else(|| {
            let bo = parse_int(&child_text(node, "bitOffset"))? as u32;
            let bw = parse_int(&child_text(node, "bitWidth")).unwrap_or(1).max(1) as u32;
            Some((bo, bw))
        })
        .or_else(|| {
            let lsb = parse_int(&child_text(node, "lsb"))? as u32;
            let msb = parse_int(&child_text(node, "msb"))? as u32;
            let (hi, lo) = if msb >= lsb { (msb, lsb) } else { (lsb, msb) };
            Some((lo, hi - lo + 1))
        })?;
    if bit_width == 0 || bit_width > 64 {
        return None;
    }
    let mut enums = Map::new();
    for ev_group in node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "enumeratedValues")
    {
        for ev in ev_group
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "enumeratedValue")
        {
            let Some(iv) = parse_enum_value(&child_text(ev, "value")) else {
                continue;
            };
            let ename = {
                let n = child_text(ev, "name");
                if n.is_empty() {
                    child_text(ev, "description")
                } else {
                    n
                }
            };
            if !ename.is_empty() {
                enums.insert(iv.to_string(), json!(ename));
            }
        }
    }
    Some(SvdField {
        name,
        description,
        bit_offset,
        bit_width,
        access,
        read_action: child_text(node, "readAction"),
        modified_write_values: child_text(node, "modifiedWriteValues"),
        enums,
    })
}

#[allow(clippy::too_many_arguments)]
fn parse_registers_container(
    container: Node<'_, '_>,
    base_address: u64,
    prefix: &str,
    offset_bias: u64,
    default_size: u32,
    default_reset: Option<u64>,
    default_access: &str,
    depth: u8,
) -> Vec<SvdRegister> {
    if depth > MAX_CLUSTER_DEPTH {
        return vec![];
    }
    let mut out = Vec::new();
    let mut by_name: HashMap<String, SvdRegister> = HashMap::new();
    for child in container.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "register" => {
                let raw_name = child_text(child, "name");
                let Some(off) = parse_int(&child_text(child, "addressOffset")) else {
                    continue;
                };
                if raw_name.is_empty() {
                    continue;
                }
                let tmpl = child
                    .attribute("derivedFrom")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .and_then(|d| by_name.get(d))
                    .cloned();
                let size_bits = parse_int(&child_text(child, "size"))
                    .map(|v| v as u32)
                    .or_else(|| tmpl.as_ref().map(|t| t.size_bits))
                    .unwrap_or(default_size)
                    .clamp(1, 64);
                let reset_value = parse_int(&child_text(child, "resetValue"))
                    .or_else(|| tmpl.as_ref().and_then(|t| t.reset_value))
                    .or(default_reset);
                let access = norm_access(
                    &child_text(child, "access"),
                    tmpl.as_ref()
                        .map_or(default_access, |t| t.access.as_str()),
                );
                let mut modified_write_values = child_text(child, "modifiedWriteValues");
                if modified_write_values.is_empty() {
                    if let Some(t) = &tmpl {
                        modified_write_values.clone_from(&t.modified_write_values);
                    }
                }
                let read_action = {
                    let ra = child_text(child, "readAction");
                    if ra.is_empty() {
                        tmpl.as_ref().map_or_else(String::new, |t| t.read_action.clone())
                    } else {
                        ra
                    }
                };
                let description = {
                    let d = child_text(child, "description");
                    if d.is_empty() {
                        tmpl.as_ref().map_or_else(String::new, |t| t.description.clone())
                    } else {
                        d
                    }
                };
                let disp = child_text(child, "displayName");
                let mut fields = if let Some(fnode) = child_elem(child, "fields") {
                    fnode
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().name() == "field")
                        .filter_map(|f| parse_field(f, &access))
                        .collect()
                } else if let Some(t) = &tmpl {
                    t.fields.clone()
                } else {
                    vec![]
                };
                fields.sort_by_key(|f| f.bit_offset);

                let dim = parse_int(&child_text(child, "dim")).unwrap_or(0) as usize;
                let dim_inc = parse_int(&child_text(child, "dimIncrement"))
                    .unwrap_or_else(|| u64::from(size_bits.div_ceil(8).max(1)));
                let dim_idx = child_text(child, "dimIndex");
                if dim > 0 {
                    for (k, idx_lbl) in expand_dim_indices(dim, &dim_idx).into_iter().enumerate() {
                        let r_off = offset_bias
                            .saturating_add(off)
                            .saturating_add((k as u64).saturating_mul(dim_inc));
                        let r_name = format!("{prefix}{}", subst_dim(&raw_name, &idx_lbl));
                        let r_disp = if disp.is_empty() {
                            r_name.clone()
                        } else {
                            subst_dim(&disp, &idx_lbl)
                        };
                        let reg = SvdRegister {
                            name: r_name.clone(),
                            display_name: r_disp,
                            description: description.clone(),
                            address_offset: r_off,
                            addr: base_address.saturating_add(r_off),
                            size_bits,
                            reset_value,
                            access: access.clone(),
                            read_action: read_action.clone(),
                            modified_write_values: modified_write_values.clone(),
                            fields: fields.clone(),
                        };
                        by_name.insert(r_name, reg.clone());
                        out.push(reg);
                    }
                } else {
                    let r_off = offset_bias.saturating_add(off);
                    let r_name = format!("{prefix}{raw_name}");
                    let reg = SvdRegister {
                        name: r_name.clone(),
                        display_name: if disp.is_empty() {
                            r_name.clone()
                        } else {
                            disp
                        },
                        description,
                        address_offset: r_off,
                        addr: base_address.saturating_add(r_off),
                        size_bits,
                        reset_value,
                        access,
                        read_action,
                        modified_write_values,
                        fields,
                    };
                    by_name.insert(raw_name, reg.clone());
                    by_name.insert(r_name, reg.clone());
                    out.push(reg);
                }
            }
            "cluster" => {
                let cname = child_text(child, "name");
                let Some(coff) = parse_int(&child_text(child, "addressOffset")) else {
                    continue;
                };
                if cname.is_empty() {
                    continue;
                }
                let dim = parse_int(&child_text(child, "dim")).unwrap_or(0) as usize;
                let dim_inc = parse_int(&child_text(child, "dimIncrement")).unwrap_or(0);
                let dim_idx = child_text(child, "dimIndex");
                let c_size = parse_int(&child_text(child, "size"))
                    .map(|v| v as u32)
                    .unwrap_or(default_size);
                let c_reset = parse_int(&child_text(child, "resetValue")).or(default_reset);
                let c_access = norm_access(&child_text(child, "access"), default_access);
                if dim > 0 {
                    for (k, idx_lbl) in expand_dim_indices(dim, &dim_idx).into_iter().enumerate() {
                        let sub_p = format!("{prefix}{}_", subst_dim(&cname, &idx_lbl));
                        out.extend(parse_registers_container(
                            child,
                            base_address,
                            &sub_p,
                            offset_bias
                                .saturating_add(coff)
                                .saturating_add((k as u64).saturating_mul(dim_inc)),
                            c_size,
                            c_reset,
                            &c_access,
                            depth + 1,
                        ));
                    }
                } else {
                    let sub_p = format!("{prefix}{cname}_");
                    out.extend(parse_registers_container(
                        child,
                        base_address,
                        &sub_p,
                        offset_bias.saturating_add(coff),
                        c_size,
                        c_reset,
                        &c_access,
                        depth + 1,
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

pub fn parse_xml(xml: &str) -> Result<Value, String> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: true,
            ..ParsingOptions::default()
        },
    )
    .map_err(|e| format!("SVD XML 解析失败: {e}"))?;
    let root = doc.root_element();
    let dev_name = {
        let n = child_text(root, "name");
        if n.is_empty() {
            "UnknownMCU".into()
        } else {
            n
        }
    };
    let dev_ver = child_text(root, "version");
    let dev_desc = child_text(root, "description");
    let cpu_name = child_elem(root, "cpu")
        .map(|c| child_text(c, "name"))
        .unwrap_or_default();
    let dev_size = parse_int(&child_text(root, "size"))
        .map(|v| v as u32)
        .unwrap_or(32)
        .clamp(1, 64);
    let dev_reset = parse_int(&child_text(root, "resetValue"));
    let dev_access = norm_access(&child_text(root, "access"), "RW");

    let Some(periphs_node) = child_elem(root, "peripherals") else {
        return Ok(json!({
            "ok": true,
            "name": dev_name,
            "version": dev_ver,
            "description": dev_desc,
            "cpu_name": cpu_name,
            "peripherals": []
        }));
    };
    let mut periph_nodes = Vec::new();
    let mut by_name: HashMap<String, Node<'_, '_>> = HashMap::new();
    for p in periphs_node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "peripheral")
    {
        let pname = child_text(p, "name");
        if !pname.is_empty() {
            by_name.insert(pname, p);
            periph_nodes.push(p);
        }
    }

    let mut peripherals = Vec::new();
    for p_el in periph_nodes {
        let pname = child_text(p_el, "name");
        let Some(base_addr) = parse_int(&child_text(p_el, "baseAddress")) else {
            continue;
        };
        let mut chain = vec![p_el];
        let mut seen = HashSet::from([pname.clone()]);
        let mut cur = p_el;
        for _ in 0..8 {
            let Some(drv) = cur
                .attribute("derivedFrom")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                break;
            };
            if !seen.insert(drv.to_owned()) {
                break;
            }
            let Some(&next) = by_name.get(drv) else {
                break;
            };
            cur = next;
            chain.push(cur);
        }

        let mut desc = String::new();
        let mut grp = String::new();
        let mut regs_node = None;
        let mut p_size = dev_size;
        let mut p_reset = dev_reset;
        let mut p_access = dev_access.clone();
        for node in chain.into_iter().rev() {
            let d = child_text(node, "description");
            if !d.is_empty() {
                desc = d;
            }
            let g = child_text(node, "groupName");
            if !g.is_empty() {
                grp = g;
            }
            if let Some(sz) = parse_int(&child_text(node, "size")) {
                p_size = (sz as u32).clamp(1, 64);
            }
            if let Some(rst) = parse_int(&child_text(node, "resetValue")) {
                p_reset = Some(rst);
            }
            let acc = child_text(node, "access");
            if !acc.is_empty() {
                p_access = norm_access(&acc, &p_access);
            }
            if let Some(rn) = child_elem(node, "registers") {
                regs_node = Some(rn);
            }
        }

        let mut regs = regs_node
            .map(|rn| {
                parse_registers_container(rn, base_addr, "", 0, p_size, p_reset, &p_access, 0)
            })
            .unwrap_or_default();
        regs.sort_by(|a, b| (a.address_offset, &a.name).cmp(&(b.address_offset, &b.name)));

        let reg_json: Vec<Value> = regs
            .into_iter()
            .map(|r| {
                let fields_json: Vec<Value> = r
                    .fields
                    .into_iter()
                    .map(|f| {
                        let mut item = json!({
                            "name": f.name,
                            "description": f.description,
                            "bit_offset": f.bit_offset,
                            "bit_width": f.bit_width,
                            "access": f.access,
                            "read_action": f.read_action,
                            "modified_write_values": f.modified_write_values,
                        });
                        if !f.enums.is_empty() {
                            item["enums"] = Value::Object(f.enums);
                        }
                        item
                    })
                    .collect();
                json!({
                    "name": r.name,
                    "display_name": r.display_name,
                    "description": r.description,
                    "address_offset": r.address_offset,
                    "addr": r.addr,
                    "size_bits": r.size_bits,
                    "reset_value": r.reset_value,
                    "access": r.access,
                    "read_action": r.read_action,
                    "modified_write_values": r.modified_write_values,
                    "fields": fields_json,
                })
            })
            .collect();
        peripherals.push((
            pname.clone(),
            json!({
                "name": pname,
                "description": desc,
                "base_address": base_addr,
                "group_name": grp,
                "registers": reg_json,
            }),
        ));
    }
    peripherals.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(json!({
        "ok": true,
        "name": dev_name,
        "version": dev_ver,
        "description": dev_desc,
        "cpu_name": cpu_name,
        "peripherals": peripherals.into_iter().map(|(_, p)| p).collect::<Vec<_>>(),
    }))
}

pub fn load_svd(source: &str, path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return match parse_xml(MOCK_SVD_XML) {
            Ok(mut dev) => {
                dev["mock"] = json!(true);
                dev["path"] = json!("");
                dev.to_string()
            }
            Err(e) => json!({"ok": false, "error": e}).to_string(),
        };
    }
    let base = Path::new(source).parent().unwrap_or_else(|| Path::new("."));
    let resolved = crate::project::resolve(base, trimmed);
    let meta = match std::fs::metadata(&resolved) {
        Ok(m) if m.is_file() => m,
        Ok(_) => return json!({"ok": false, "error": "SVD 路径不是普通文件"}).to_string(),
        Err(e) => {
            return json!({"ok": false, "error": format!("无法打开 {}: {e}", resolved.display())})
                .to_string()
        }
    };
    if meta.len() > MAX_SVD_BYTES {
        return json!({"ok": false, "error": "SVD 文件超过 32 MiB 上限"}).to_string();
    }
    let bytes = match std::fs::read(&resolved) {
        Ok(b) => b,
        Err(e) => {
            return json!({"ok": false, "error": format!("读取失败: {e}")}).to_string();
        }
    };
    let xml = String::from_utf8_lossy(&bytes);
    match parse_xml(&xml) {
        Ok(mut dev) => {
            dev["mock"] = json!(false);
            dev["path"] = json!(resolved
                .canonicalize()
                .unwrap_or(resolved)
                .display()
                .to_string());
            dev.to_string()
        }
        Err(e) => json!({"ok": false, "error": e}).to_string(),
    }
}

/// Discover local CMSIS-SVD files in the project directory and common toolchain folders.
pub fn discover_svds(source: &str, device_hint: &str) -> String {
    let hint = device_hint.trim().to_ascii_uppercase();
    let mut dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Some(parent) = Path::new(source).parent().filter(|p| p.is_dir()) {
        dirs.push(("工程目录".into(), parent.to_path_buf()));
    }
    // Scan SEGGER Ozone & STM32CubeIDE & /usr/share
    if let Ok(entries) = std::fs::read_dir("/opt/SEGGER") {
        for e in entries.flatten() {
            let p = e.path().join("Config/Peripherals");
            if p.is_dir() {
                dirs.push(("Ozone".into(), p));
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/opt/st") {
        for e in entries.flatten() {
            let plugins = e.path().join("plugins");
            if let Ok(pe) = std::fs::read_dir(plugins) {
                for p in pe.flatten() {
                    let cand = p.path().join("resources/cmsis/STMicroelectronics_CMSIS_SVD");
                    if cand.is_dir() {
                        dirs.push(("CubeIDE".into(), cand));
                    }
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/usr/share") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("cmsis-svd") && e.path().is_dir() {
                dirs.push(("系统".into(), e.path()));
            }
        }
    }
    let mut seen = HashSet::new();
    let mut found: Vec<(u8, String, String)> = Vec::new();
    for (tag, dir) in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                continue;
            };
            if !ext.eq_ignore_ascii_case("svd") && !ext.eq_ignore_ascii_case("xml") {
                continue;
            }
            if entry.metadata().is_err_and(|_| true)
                || entry.metadata().is_ok_and(|m| m.len() < 256)
            {
                continue;
            }
            let canon = path.canonicalize().unwrap_or(path);
            let key = canon.display().to_string();
            if !seen.insert(key.clone()) {
                continue;
            }
            let stem = canon
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_uppercase();
            let score = if hint.is_empty() || stem.is_empty() {
                0
            } else if stem == hint {
                3
            } else if stem.len() >= 7 && hint.starts_with(&stem) {
                2
            } else if hint.len() >= 7 && stem.starts_with(&hint[..hint.len().min(9)]) {
                1
            } else {
                0
            };
            let fname = canon.file_name().unwrap_or_default().to_string_lossy();
            let label = if score > 0 {
                format!("匹配 · {fname} ({tag})")
            } else {
                format!("{fname} ({tag})")
            };
            found.push((score, label, key));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let items: Vec<Value> = found
        .into_iter()
        .take(200)
        .map(|(_, label, path)| json!({"label": label, "path": path}))
        .collect();
    json!(items).to_string()
}

/// Read-only simulated STM32 peripheral values matching `live_debug/backend.py::_seed_demo_peripherals`.
pub fn demo_registers(elapsed_s: f64) -> String {
    let t = if elapsed_s.is_finite() && elapsed_s >= 0. {
        elapsed_s
    } else {
        0.
    };
    let cnt = ((t * 1000.0) as u64) % 1000;
    let gpio_in = 1u64 | ((((t * 2.0) as u64) & 1) << 1);
    let usart_sr = 0x00C0u64 | ((((t * 3.0) as u64) & 1) << 5);
    let regs = json!({
        // RCC
        "1073887232": 0x0303_7583u64, // 0x4002_3800 CR
        "1073887240": 0x0000_940Au64, // 0x4002_3808 CFGR
        "1073887280": 0x0020_0001u64, // 0x4002_3830 AHB1ENR
        // GPIOA
        "1073872896": 0xA800_0005u64, // 0x4002_0000 MODER
        "1073872912": gpio_in,        // 0x4002_0010 IDR
        "1073872916": 0x0000_0001u64, // 0x4002_0014 ODR
        // TIM1
        "1073807360": 0x0001u64,      // 0x4001_0000 CR1
        "1073807396": cnt,            // 0x4001_0024 CNT
        "1073807400": 0x00A7u64,      // 0x4001_0028 PSC
        "1073807404": 0x03E7u64,      // 0x4001_002C ARR
        "1073807412": 0x01F4u64,      // 0x4001_0034 CCR1
        "1073807416": 0x00FAu64,      // 0x4001_0038 CCR2
        // USART1
        "1073811456": usart_sr,       // 0x4001_1000 SR
        "1073811460": 0x0041u64,      // 0x4001_1004 DR
        "1073811464": 0x02D9u64,      // 0x4001_1008 BRR
    });
    regs.to_string()
}

const MOCK_SVD_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<device schemaVersion="1.1">
  <name>STM32F407_Demo</name>
  <version>1.0</version>
  <description>内置 Mock 示范 MCU 外设描述 (RCC / GPIOA / TIM1 / USART1)</description>
  <cpu><name>CM4</name></cpu>
  <size>32</size>
  <access>read-write</access>
  <resetValue>0x00000000</resetValue>
  <peripherals>
    <peripheral>
      <name>RCC</name>
      <groupName>RCC</groupName>
      <description>复位与时钟控制器</description>
      <baseAddress>0x40023800</baseAddress>
      <registers>
        <register>
          <name>CR</name>
          <description>时钟控制寄存器</description>
          <addressOffset>0x00</addressOffset>
          <resetValue>0x00000083</resetValue>
          <fields>
            <field><name>HSION</name><description>内部高速时钟使能</description><bitOffset>0</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>HSIRDY</name><description>内部高速时钟就绪</description><bitOffset>1</bitOffset><bitWidth>1</bitWidth><access>read-only</access></field>
            <field><name>HSEON</name><description>外部高速时钟使能</description><bitOffset>16</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>HSERDY</name><description>外部高速时钟就绪</description><bitOffset>17</bitOffset><bitWidth>1</bitWidth><access>read-only</access></field>
            <field><name>PLLON</name><description>主锁相环使能</description><bitOffset>24</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>PLLRDY</name><description>主锁相环锁定</description><bitOffset>25</bitOffset><bitWidth>1</bitWidth><access>read-only</access></field>
          </fields>
        </register>
        <register>
          <name>CFGR</name>
          <description>时钟配置寄存器</description>
          <addressOffset>0x08</addressOffset>
          <resetValue>0x00000000</resetValue>
          <fields>
            <field>
              <name>SW</name>
              <description>系统时钟源切换</description>
              <bitRange>[1:0]</bitRange>
              <enumeratedValues>
                <enumeratedValue><name>HSI</name><value>0</value></enumeratedValue>
                <enumeratedValue><name>HSE</name><value>1</value></enumeratedValue>
                <enumeratedValue><name>PLL</name><value>2</value></enumeratedValue>
              </enumeratedValues>
            </field>
            <field>
              <name>SWS</name>
              <description>系统时钟状态</description>
              <bitRange>[3:2]</bitRange>
              <access>read-only</access>
              <enumeratedValues>
                <enumeratedValue><name>HSI</name><value>0</value></enumeratedValue>
                <enumeratedValue><name>HSE</name><value>1</value></enumeratedValue>
                <enumeratedValue><name>PLL</name><value>2</value></enumeratedValue>
              </enumeratedValues>
            </field>
            <field><name>PPRE1</name><description>APB1 预分频</description><bitOffset>10</bitOffset><bitWidth>3</bitWidth></field>
            <field><name>PPRE2</name><description>APB2 预分频</description><bitOffset>13</bitOffset><bitWidth>3</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>AHB1ENR</name>
          <description>AHB1 外设时钟使能寄存器</description>
          <addressOffset>0x30</addressOffset>
          <resetValue>0x00100000</resetValue>
          <fields>
            <field><name>GPIOAEN</name><description>IO 端口 A 时钟使能</description><bitOffset>0</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>GPIOBEN</name><description>IO 端口 B 时钟使能</description><bitOffset>1</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>DMA1EN</name><description>DMA1 时钟使能</description><bitOffset>21</bitOffset><bitWidth>1</bitWidth></field>
          </fields>
        </register>
      </registers>
    </peripheral>
    <peripheral>
      <name>GPIOA</name>
      <groupName>GPIO</groupName>
      <description>通用输入输出端口 A</description>
      <baseAddress>0x40020000</baseAddress>
      <registers>
        <register>
          <name>MODER</name>
          <description>端口模式寄存器</description>
          <addressOffset>0x00</addressOffset>
          <resetValue>0xA8000000</resetValue>
          <fields>
            <field>
              <name>MODER0</name>
              <description>Pin 0 模式</description>
              <bitOffset>0</bitOffset>
              <bitWidth>2</bitWidth>
              <enumeratedValues>
                <enumeratedValue><name>Input</name><value>0</value></enumeratedValue>
                <enumeratedValue><name>Output</name><value>1</value></enumeratedValue>
                <enumeratedValue><name>Alternate</name><value>2</value></enumeratedValue>
                <enumeratedValue><name>Analog</name><value>3</value></enumeratedValue>
              </enumeratedValues>
            </field>
            <field><name>MODER1</name><description>Pin 1 模式</description><bitOffset>2</bitOffset><bitWidth>2</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>IDR</name>
          <description>端口输入数据寄存器</description>
          <addressOffset>0x10</addressOffset>
          <access>read-only</access>
          <fields>
            <field><name>IDR0</name><description>Pin 0 电平</description><bitOffset>0</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>IDR1</name><description>Pin 1 电平</description><bitOffset>1</bitOffset><bitWidth>1</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>ODR</name>
          <description>端口输出数据寄存器</description>
          <addressOffset>0x14</addressOffset>
          <fields>
            <field><name>ODR0</name><description>Pin 0 输出</description><bitOffset>0</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>ODR1</name><description>Pin 1 输出</description><bitOffset>1</bitOffset><bitWidth>1</bitWidth></field>
          </fields>
        </register>
      </registers>
    </peripheral>
    <peripheral>
      <name>TIM1</name>
      <groupName>TIM</groupName>
      <description>高级控制定时器 TIM1</description>
      <baseAddress>0x40010000</baseAddress>
      <registers>
        <register>
          <name>CR1</name>
          <description>控制寄存器 1</description>
          <addressOffset>0x00</addressOffset>
          <fields>
            <field><name>CEN</name><description>计数器使能</description><bitOffset>0</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>DIR</name><description>计数方向 (0=向上, 1=向下)</description><bitOffset>4</bitOffset><bitWidth>1</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>CNT</name>
          <description>实时计数器当前值</description>
          <addressOffset>0x24</addressOffset>
          <fields>
            <field><name>CNT</name><description>16位计数值</description><bitOffset>0</bitOffset><bitWidth>16</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>PSC</name>
          <description>预分频器</description>
          <addressOffset>0x28</addressOffset>
          <fields>
            <field><name>PSC</name><description>分频系数 (PSC+1)</description><bitOffset>0</bitOffset><bitWidth>16</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>ARR</name>
          <description>自动重装载寄存器</description>
          <addressOffset>0x2C</addressOffset>
          <resetValue>0xFFFFFFFF</resetValue>
          <fields>
            <field><name>ARR</name><description>周期值</description><bitOffset>0</bitOffset><bitWidth>16</bitWidth></field>
          </fields>
        </register>
        <register>
          <dim>2</dim>
          <dimIncrement>4</dimIncrement>
          <dimIndex>1,2</dimIndex>
          <name>CCR%s</name>
          <description>捕获/比较通道 %s 占空比寄存器</description>
          <addressOffset>0x34</addressOffset>
          <fields>
            <field><name>CCR</name><description>比较阈值</description><bitOffset>0</bitOffset><bitWidth>16</bitWidth></field>
          </fields>
        </register>
      </registers>
    </peripheral>
    <peripheral>
      <name>USART1</name>
      <groupName>USART</groupName>
      <description>同步/异步串口通信控制器 1</description>
      <baseAddress>0x40011000</baseAddress>
      <registers>
        <register>
          <name>SR</name>
          <description>状态寄存器</description>
          <addressOffset>0x00</addressOffset>
          <resetValue>0x00C00000</resetValue>
          <fields>
            <field><name>RXNE</name><description>接收数据非空</description><bitOffset>5</bitOffset><bitWidth>1</bitWidth><access>read-only</access></field>
            <field><name>TC</name><description>发送完成</description><bitOffset>6</bitOffset><bitWidth>1</bitWidth></field>
            <field><name>TXE</name><description>发送寄存器空</description><bitOffset>7</bitOffset><bitWidth>1</bitWidth><access>read-only</access></field>
          </fields>
        </register>
        <register>
          <name>DR</name>
          <description>数据寄存器（读取会清除 RXNE / 弹出硬件 FIFO）</description>
          <addressOffset>0x04</addressOffset>
          <readAction>clear</readAction>
          <fields>
            <field><name>DR</name><description>收发字节</description><bitOffset>0</bitOffset><bitWidth>9</bitWidth></field>
          </fields>
        </register>
        <register>
          <name>BRR</name>
          <description>波特率寄存器</description>
          <addressOffset>0x08</addressOffset>
          <fields>
            <field><name>DIV_Fraction</name><description>小数分频</description><bitOffset>0</bitOffset><bitWidth>4</bitWidth></field>
            <field><name>DIV_Mantissa</name><description>整数分频</description><bitOffset>4</bitOffset><bitWidth>12</bitWidth></field>
          </fields>
        </register>
      </registers>
    </peripheral>
  </peripherals>
</device>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_svd_matches_expected_layout_and_demo_values() {
        let dev: Value = serde_json::from_str(&load_svd("", "")).unwrap();
        assert_eq!(dev["ok"], true);
        assert_eq!(dev["mock"], true);
        assert_eq!(dev["name"], "STM32F407_Demo");
        assert_eq!(dev["cpu_name"], "CM4");
        let periphs = dev["peripherals"].as_array().unwrap();
        let names: Vec<_> = periphs.iter().map(|p| p["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["GPIOA", "RCC", "TIM1", "USART1"]);
        let tim1 = periphs.iter().find(|p| p["name"] == "TIM1").unwrap();
        let regs = tim1["registers"].as_array().unwrap();
        assert!(regs.iter().any(|r| r["name"] == "CCR1" && r["addr"] == 0x4001_0034u64));
        assert!(regs.iter().any(|r| r["name"] == "CCR2" && r["addr"] == 0x4001_0038u64));
        let usart = periphs.iter().find(|p| p["name"] == "USART1").unwrap();
        let dr = usart["registers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == "DR")
            .unwrap();
        assert_eq!(dr["read_action"], "clear");
        let vals: Value = serde_json::from_str(&demo_registers(0.25)).unwrap();
        assert_eq!(vals["1073807396"], 250);
    }

    #[test]
    fn field_side_effects_are_exposed_to_the_editor() {
        let dev = parse_xml(r#"<device><peripherals><peripheral><name>P</name>
            <baseAddress>0x40000000</baseAddress><registers><register><name>R</name>
            <addressOffset>0</addressOffset><modifiedWriteValues>oneToClear</modifiedWriteValues>
            <fields><field><name>F</name><bitOffset>0</bitOffset><bitWidth>1</bitWidth>
            <readAction>clear</readAction><modifiedWriteValues>oneToSet</modifiedWriteValues>
            </field></fields></register></registers></peripheral></peripherals></device>"#).unwrap();
        let r = &dev["peripherals"][0]["registers"][0];
        assert_eq!(r["modified_write_values"], "oneToClear");
        assert_eq!(r["fields"][0]["read_action"], "clear");
        assert_eq!(r["fields"][0]["modified_write_values"], "oneToSet");
    }

    #[test]
    fn parses_derived_peripherals_clusters_and_lsb_msb_fields() {
        let xml = r#"
        <device>
          <name>TestMCU</name>
          <size>32</size>
          <peripherals>
            <peripheral>
              <name>DMA1</name>
              <baseAddress>0x40026000</baseAddress>
              <registers>
                <cluster>
                  <dim>2</dim>
                  <dimIncrement>0x18</dimIncrement>
                  <dimIndex>A-B</dimIndex>
                  <name>CH%s</name>
                  <addressOffset>0x10</addressOffset>
                  <register>
                    <name>CR</name>
                    <addressOffset>0x0</addressOffset>
                    <fields>
                      <field><name>EN</name><lsb>0</lsb><msb>0</msb></field>
                      <field><name>PL</name><lsb>16</lsb><msb>17</msb>
                        <enumeratedValues>
                          <enumeratedValue><name>Low</name><value>0x0</value></enumeratedValue>
                          <enumeratedValue><name>VeryHigh</name><value>0b11</value></enumeratedValue>
                          <enumeratedValue><name>DontCare</name><value>#0x</value></enumeratedValue>
                        </enumeratedValues>
                      </field>
                    </fields>
                  </register>
                </cluster>
              </registers>
            </peripheral>
            <peripheral derivedFrom="DMA1">
              <name>DMA2</name>
              <baseAddress>0x40026400</baseAddress>
            </peripheral>
          </peripherals>
        </device>"#;
        let dev = parse_xml(xml).unwrap();
        let dma2 = dev["peripherals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "DMA2")
            .unwrap();
        let regs = dma2["registers"].as_array().unwrap();
        assert_eq!(regs.len(), 2);
        assert_eq!(regs[0]["name"], "CHA_CR");
        assert_eq!(regs[0]["addr"], 0x4002_6410u64);
        assert_eq!(regs[1]["name"], "CHB_CR");
        assert_eq!(regs[1]["addr"], 0x4002_6428u64);
        let pl = &regs[0]["fields"][1];
        assert_eq!(pl["bit_offset"], 16);
        assert_eq!(pl["bit_width"], 2);
        assert_eq!(pl["enums"]["3"], "VeryHigh");
        assert!(pl["enums"].get("0").is_some());
        assert_eq!(pl["enums"].as_object().unwrap().len(), 2);
    }
}
