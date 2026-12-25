//! Read-only Memory Hex Dump formatting, simulated demo RAM/MMIO, and .bin/.txt export.
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

const MAX_PAGE_BYTES: usize = 4096;

/// Deterministic read-only demo memory covering SRAM (`0x2000_0000+`) and mock STM32 peripherals.
pub fn demo_bytes(base_addr: u32, size: usize, elapsed_s: f64) -> Vec<u8> {
    let len = size.clamp(16, MAX_PAGE_BYTES);
    let t = if elapsed_s.is_finite() && elapsed_s >= 0.0 {
        elapsed_s
    } else {
        0.0
    };
    let mut buf = vec![0u8; len];
    let tick = (t * 1000.0) as u32;
    let wave = (t * 6.0).sin() as f32;
    let regs_json: Value = serde_json::from_str(&crate::svd::demo_registers(t)).unwrap_or(Value::Null);
    let banner = b"LiveDebug Rust Memory Hex View\0";

    for (i, byte) in buf.iter_mut().enumerate() {
        let addr = base_addr.wrapping_add(i as u32);
        let word_addr = addr & !3;
        let lane = (addr & 3) as usize;
        if let Some(v) = regs_json.get(word_addr.to_string()).and_then(Value::as_u64) {
            *byte = ((v >> (lane * 8)) & 0xFF) as u8;
            continue;
        }
        if (0x2000_0000..0x2002_0000).contains(&addr) {
            let off = (addr - 0x2000_0000) as usize;
            if off < 4 {
                *byte = tick.to_le_bytes()[off];
            } else if (4..8).contains(&off) {
                *byte = wave.to_le_bytes()[off - 4];
            } else if (16..16 + banner.len()).contains(&off) {
                *byte = banner[off - 16];
            } else {
                *byte = ((off.wrapping_mul(37) ^ (off >> 4)) & 0xFF) as u8;
            }
        } else {
            *byte = ((addr.wrapping_mul(17) >> 3) & 0xFF) as u8;
        }
    }
    buf
}

pub(crate) fn format_rows(base_addr: u32, bytes: &[u8], prev: &[u8], unit_bytes: usize) -> Vec<Value> {
    let unit = match unit_bytes {
        2 => 2,
        4 => 4,
        _ => 1,
    };
    let mut rows = Vec::new();
    for (row_idx, chunk) in bytes.chunks(16).enumerate() {
        let row_addr = base_addr.wrapping_add((row_idx * 16) as u32);
        let prev_row = prev
            .get(row_idx * 16..((row_idx * 16) + chunk.len()).min(prev.len()))
            .unwrap_or(&[]);
        let mut cells = Vec::new();
        for (u_idx, slice) in chunk.chunks(unit).enumerate() {
            let text = match unit {
                4 if slice.len() == 4 => {
                    format!("{:08X}", u32::from_le_bytes(slice.try_into().unwrap()))
                }
                2 if slice.len() == 2 => {
                    format!("{:04X}", u16::from_le_bytes(slice.try_into().unwrap()))
                }
                _ => slice.iter().map(|b| format!("{b:02X}")).collect::<String>(),
            };
            let prev_slice = prev_row
                .get(u_idx * unit..((u_idx * unit) + slice.len()).min(prev_row.len()))
                .unwrap_or(&[]);
            let changed = prev_slice.len() == slice.len() && prev_slice != slice;
            cells.push(json!({"text": text, "changed": changed}));
        }
        let ascii: String = chunk
            .iter()
            .map(|&b| if (0x20..=0x7E).contains(&b) { b as char } else { '.' })
            .collect();
        rows.push(json!({
            "addr": format!("0x{row_addr:08X}"),
            "cells": cells,
            "ascii": ascii,
        }));
    }
    rows
}

pub(crate) fn parse_hex_bytes(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        if let Ok(s) = std::str::from_utf8(pair) {
            if let Ok(b) = u8::from_str_radix(s, 16) {
                out.push(b);
            }
        }
    }
    out
}

pub(crate) fn encode_hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

pub fn read_demo_memory(
    base_addr: u32,
    page_size: u32,
    unit_bytes: u32,
    elapsed_s: f64,
    prev_hex: &str,
) -> String {
    let bytes = demo_bytes(base_addr, page_size as usize, elapsed_s);
    let prev = parse_hex_bytes(prev_hex);
    let rows = format_rows(base_addr, &bytes, &prev, unit_bytes as usize);
    json!({
        "ok": true,
        "base_addr": base_addr,
        "page_size": bytes.len(),
        "unit_bytes": match unit_bytes { 2 => 2, 4 => 4, _ => 1 },
        "raw_hex": encode_hex_bytes(&bytes),
        "rows": rows,
    })
    .to_string()
}

pub fn export_memory(
    path: &str,
    base_addr: u32,
    raw_hex: &str,
    unit_bytes: u32,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let dest = Path::new(path);
    if !dest.is_absolute() || dest.file_name().is_none() {
        return Err("请选择本地文件路径".into());
    }
    let bytes = parse_hex_bytes(raw_hex);
    if bytes.is_empty() {
        return Err("没有可导出的内存数据".into());
    }
    let mut file = std::fs::File::create_new(dest).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "文件已存在，请选择新文件名".to_owned()
        } else {
            e.to_string()
        }
    })?;
    let write_res = if dest
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("bin"))
    {
        file.write_all(&bytes)
    } else {
        let rows = format_rows(base_addr, &bytes, &[], unit_bytes as usize);
        let mut text = String::new();
        for row in rows {
            let addr = row["addr"].as_str().unwrap_or("");
            let cells: Vec<&str> = row["cells"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["text"].as_str())
                .collect();
            let ascii = row["ascii"].as_str().unwrap_or("");
            text.push_str(&format!("{addr}  {}  |{ascii}|\n", cells.join(" ")));
        }
        file.write_all(text.as_bytes())
    };
    if let Err(e) = write_res.and_then(|_| file.sync_all()) {
        let _ = std::fs::remove_file(dest);
        return Err(e.into());
    }
    Ok(dest.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_widths_detects_deltas_and_exports() {
        let first: Value =
            serde_json::from_str(&read_demo_memory(0x2000_0000, 128, 4, 0.0, "")).unwrap();
        assert_eq!(first["ok"], true);
        assert_eq!(first["rows"].as_array().unwrap().len(), 8);
        assert_eq!(first["rows"][0]["addr"], "0x20000000");
        assert!(first["rows"][1]["ascii"]
            .as_str()
            .unwrap()
            .starts_with("LiveDebug Rust M"));

        let second: Value = serde_json::from_str(&read_demo_memory(
            0x2000_0000,
            128,
            4,
            0.25,
            first["raw_hex"].as_str().unwrap(),
        ))
        .unwrap();
        // Tick word at 0x20000000 changed from 0 to 250 (0x000000FA)
        assert_eq!(second["rows"][0]["cells"][0]["text"], "000000FA");
        assert_eq!(second["rows"][0]["cells"][0]["changed"], true);
        assert_eq!(second["rows"][1]["cells"][0]["changed"], false);

        let dir = std::env::temp_dir().join(format!("ld-mem-exp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let txt_path = dir.join("dump.txt");
        let bin_path = dir.join("dump.bin");
        export_memory(
            txt_path.to_str().unwrap(),
            0x2000_0000,
            second["raw_hex"].as_str().unwrap(),
            4,
        )
        .unwrap();
        export_memory(
            bin_path.to_str().unwrap(),
            0x2000_0000,
            second["raw_hex"].as_str().unwrap(),
            1,
        )
        .unwrap();
        // Refuses overwrite
        assert!(export_memory(
            bin_path.to_str().unwrap(),
            0x2000_0000,
            second["raw_hex"].as_str().unwrap(),
            1
        )
        .is_err());
        assert_eq!(std::fs::read(&bin_path).unwrap().len(), 128);
        assert!(std::fs::read_to_string(&txt_path)
            .unwrap()
            .contains("0x20000000  000000FA"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
