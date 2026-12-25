//! SEGGER RTT control block parser, ANSI SGR color formatter, and JustFloat/Fixed binary decoders.
use serde_json::{json, Value};

const RTT_MAGIC: &[u8] = b"SEGGER RTT";
const JUSTFLOAT_TAIL: [u8; 4] = [0x00, 0x00, 0x80, 0x7F];

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferDesc {
    pub index: usize,
    pub direction: u8, // 0 = Up, 1 = Down
    pub name: String,
    pub desc_addr: u32,
    pub buf_addr: u32,
    pub size: u32,
    pub wr_off: u32,
    pub rd_off: u32,
    pub flags: u32,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlBlock {
    pub cb_addr: u32,
    pub max_up: u32,
    pub max_down: u32,
    pub up_buffers: Vec<BufferDesc>,
    pub down_buffers: Vec<BufferDesc>,
}

fn read_u32_le(slice: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(slice[off..off + 4].try_into().unwrap())
}

fn read_cstr(read_fn: &mut impl FnMut(u32, usize) -> Result<Vec<u8>, String>, addr: u32) -> String {
    if addr < 0x1000 {
        return String::new();
    }
    let Ok(raw) = read_fn(addr, 32) else {
        return String::new();
    };
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).trim().to_owned()
}

pub fn parse_rtt_cb(
    cb_addr: u32,
    read_fn: &mut impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
    strict: bool,
) -> Result<ControlBlock, String> {
    let hdr = read_fn(cb_addr, 24)?;
    if hdr.len() < 24 {
        return Err(format!("无法读取 0x{cb_addr:08X} 处的 RTT 控制块头"));
    }
    if !hdr[..16].starts_with(RTT_MAGIC) {
        return Err(format!("0x{cb_addr:08X} 处未检测到 SEGGER RTT 标识"));
    }
    let max_up = read_u32_le(&hdr, 16);
    let max_down = read_u32_le(&hdr, 20);
    if max_up > 16 || max_down > 16 || (max_up == 0 && max_down == 0) {
        return Err(format!("RTT 通道数异常 (up={max_up}, down={max_down})"));
    }
    let total = (max_up + max_down) as usize;
    let blob = read_fn(cb_addr.wrapping_add(24), total * 24)?;
    if blob.len() < total * 24 {
        return Err("RTT 通道描述符读取不完整".into());
    }
    let mut up_buffers = Vec::new();
    let mut down_buffers = Vec::new();
    for slot in 0..total {
        let is_up = slot < max_up as usize;
        let idx = if is_up { slot } else { slot - max_up as usize };
        let base = slot * 24;
        let s_name = read_u32_le(&blob, base);
        let p_buf = read_u32_le(&blob, base + 4);
        let size = read_u32_le(&blob, base + 8);
        let wr_off = read_u32_le(&blob, base + 12);
        let rd_off = read_u32_le(&blob, base + 16);
        let flags = read_u32_le(&blob, base + 20);
        if p_buf == 0 || size == 0 {
            continue;
        }
        if !(4..=4 * 1024 * 1024).contains(&size)
            || wr_off >= size
            || rd_off >= size
            || (strict && p_buf < 0x1000_0000)
        {
            return Err(format!("RTT 描述符越界 (p=0x{p_buf:08X}, size={size})"));
        }
        let default_name = match (is_up, idx) {
            (_, 0) => "Terminal".to_owned(),
            (true, n) => format!("Up#{n}"),
            (false, n) => format!("Down#{n}"),
        };
        let resolved = read_cstr(read_fn, s_name);
        let desc = BufferDesc {
            index: idx,
            direction: u8::from(!is_up),
            name: if resolved.is_empty() {
                default_name
            } else {
                resolved
            },
            desc_addr: cb_addr.wrapping_add(24 + (slot as u32) * 24),
            buf_addr: p_buf,
            size,
            wr_off,
            rd_off,
            flags,
        };
        if is_up {
            up_buffers.push(desc);
        } else {
            down_buffers.push(desc);
        }
    }
    if up_buffers.is_empty() && down_buffers.is_empty() {
        return Err(format!("0x{cb_addr:08X} 处 RTT 控制块无有效环形缓冲区"));
    }
    Ok(ControlBlock {
        cb_addr,
        max_up,
        max_down,
        up_buffers,
        down_buffers,
    })
}

/// Extract unread bytes from a circular ring buffer snapshot `(wr_off, rd_off, size)`.
pub fn read_ring_slice(buf: &[u8], rd_off: usize, wr_off: usize) -> Vec<u8> {
    let size = buf.len();
    if size == 0 || rd_off >= size || wr_off >= size || rd_off == wr_off {
        return vec![];
    }
    if wr_off > rd_off {
        buf[rd_off..wr_off].to_vec()
    } else {
        let mut out = Vec::with_capacity(size - rd_off + wr_off);
        out.extend_from_slice(&buf[rd_off..]);
        out.extend_from_slice(&buf[..wr_off]);
        out
    }
}

/// Decode JustFloat frames (`N * f32 LE + 00 00 80 7F`) from a stream buffer.
pub fn decode_justfloat(stream: &mut Vec<u8>) -> Vec<Vec<f64>> {
    let mut frames = Vec::new();
    while let Some(pos) = stream.windows(4).position(|w| w == JUSTFLOAT_TAIL) {
        let payload = &stream[..pos];
        if !payload.is_empty() && payload.len().is_multiple_of(4) {
            let vals: Vec<f64> = payload
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b) as f64)
                .collect();
            if vals.iter().all(|v| v.is_finite()) {
                frames.push(vals);
            }
        }
        stream.drain(..pos + 4);
    }
    if stream.len() > 65536 {
        let drop_n = stream.len() - 4096;
        stream.drain(..drop_n);
    }
    frames
}

/// Decode Fixed binary frames (`optional sync header + channels * dtype LE`).
pub fn decode_fixed(
    stream: &mut Vec<u8>,
    header: &[u8],
    dtype: &str,
    channels: usize,
) -> Vec<Vec<f64>> {
    let width = match dtype {
        "i8" | "u8" => 1,
        "i16" | "u16" => 2,
        "f32" | "i32" | "u32" => 4,
        _ => return vec![],
    };
    let ch = channels.clamp(1, 32);
    let payload_len = ch * width;
    let frame_len = header.len() + payload_len;
    let mut frames = Vec::new();
    loop {
        if !header.is_empty() {
            let Some(pos) = stream.windows(header.len()).position(|w| w == header) else {
                let keep = header.len().saturating_sub(1);
                if stream.len() > keep {
                    let drop_n = stream.len() - keep;
                    stream.drain(..drop_n);
                }
                break;
            };
            if pos > 0 {
                stream.drain(..pos);
            }
        }
        if stream.len() < frame_len {
            break;
        }
        let payload = &stream[header.len()..frame_len];
        let vals: Vec<f64> = payload
            .chunks_exact(width)
            .map(|b| match dtype {
                "i8" => b[0] as i8 as f64,
                "u8" => b[0] as f64,
                "i16" => i16::from_le_bytes(b.try_into().unwrap()) as f64,
                "u16" => u16::from_le_bytes(b.try_into().unwrap()) as f64,
                "i32" => i32::from_le_bytes(b.try_into().unwrap()) as f64,
                "u32" => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                "f32" => f32::from_le_bytes(b.try_into().unwrap()) as f64,
                _ => 0.0,
            })
            .collect();
        if vals.iter().all(|v| v.is_finite()) {
            frames.push(vals);
        }
        stream.drain(..frame_len);
    }
    frames
}

fn ansi_16_color(code: u32) -> Option<&'static str> {
    Some(match code {
        30 => "#4A5268",
        31 => "#F28B82",
        32 => "#81C995",
        33 => "#FDD663",
        34 => "#8AB4F8",
        35 => "#C58AF9",
        36 => "#78D9EC",
        37 => "#E2E6F2",
        90 => "#7F88A0",
        91 => "#FF9E96",
        92 => "#9EE5B0",
        93 => "#FFE380",
        94 => "#AECBFA",
        95 => "#D9B3FF",
        96 => "#9AE8F7",
        97 => "#FFFFFF",
        _ => return None,
    })
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br/>"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

/// Convert ANSI SGR escape sequences into safe HTML spans for QML `Text.RichText`.
pub fn ansi_to_html(input: &str) -> String {
    let mut out = String::new();
    let mut fg: Option<String> = None;
    let mut bold = false;
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut seg_start = 0usize;

    let flush = |out: &mut String, text: &str, fg: &Option<String>, bold: bool| {
        if text.is_empty() {
            return;
        }
        let esc = escape_html(text);
        if fg.is_some() || bold {
            out.push_str("<span style=\"");
            if let Some(c) = fg {
                out.push_str("color:");
                out.push_str(c);
                out.push(';');
            }
            if bold {
                out.push_str("font-weight:bold;");
            }
            out.push_str("\">");
            out.push_str(&esc);
            out.push_str("</span>");
        } else {
            out.push_str(&esc);
        }
    };

    while i < bytes.len() {
        if bytes[i] == 0x1B && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            flush(&mut out, &input[seg_start..i], &fg, bold);
            let mut j = i + 2;
            while j < bytes.len() && !bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'm' {
                let codes: Vec<u32> = input[i + 2..j]
                    .split(';')
                    .filter_map(|s| if s.is_empty() { Some(0) } else { s.parse().ok() })
                    .collect();
                let mut k = 0;
                while k < codes.len() {
                    match codes[k] {
                        0 => {
                            fg = None;
                            bold = false;
                        }
                        1 => bold = true,
                        22 => bold = false,
                        39 => fg = None,
                        38 if k + 4 < codes.len() && codes[k + 1] == 2 => {
                            fg = Some(format!(
                                "#{:02X}{:02X}{:02X}",
                                codes[k + 2].min(255),
                                codes[k + 3].min(255),
                                codes[k + 4].min(255)
                            ));
                            k += 4;
                        }
                        c => {
                            if let Some(hex) = ansi_16_color(c) {
                                fg = Some(hex.to_owned());
                            }
                        }
                    }
                    k += 1;
                }
            }
            i = (j + 1).min(bytes.len());
            seg_start = i;
        } else {
            i += 1;
        }
    }
    flush(&mut out, &input[seg_start..], &fg, bold);
    out
}

/// Build a realistic 32-bit `_SEGGER_RTT` control block + ring buffer snapshot and parse it
/// through `parse_rtt_cb` & `read_ring_slice` (read-only demo simulation).
pub fn demo_rtt_cb_summary() -> Value {
    let mut mem = [0u8; 160];
    mem[..10].copy_from_slice(RTT_MAGIC);
    mem[16..20].copy_from_slice(&2u32.to_le_bytes()); // max_up
    mem[20..24].copy_from_slice(&1u32.to_le_bytes()); // max_down
    // Up#0 Terminal
    mem[28..32].copy_from_slice(&0x2000_1000u32.to_le_bytes());
    mem[32..36].copy_from_slice(&2048u32.to_le_bytes());
    // Up#1 Stream
    mem[52..56].copy_from_slice(&0x2000_1800u32.to_le_bytes());
    mem[56..60].copy_from_slice(&4096u32.to_le_bytes());
    // Down#0 Terminal
    mem[76..80].copy_from_slice(&0x2000_2800u32.to_le_bytes());
    mem[80..84].copy_from_slice(&256u32.to_le_bytes());
    let cb = parse_rtt_cb(
        0x2000_0900,
        &mut |addr, len| {
            let off = addr.saturating_sub(0x2000_0900) as usize;
            Ok(mem.get(off..off + len).unwrap_or(&[]).to_vec())
        },
        true,
    );
    match cb {
        Ok(cb) => json!({
            "cb_addr": format!("0x{:08X}", cb.cb_addr),
            "up": cb.up_buffers.iter().map(|b| json!({"index": b.index, "name": b.name, "size": b.size, "buf_addr": format!("0x{:08X}", b.buf_addr)})).collect::<Vec<_>>(),
            "down": cb.down_buffers.iter().map(|b| json!({"index": b.index, "name": b.name, "size": b.size, "buf_addr": format!("0x{:08X}", b.buf_addr)})).collect::<Vec<_>>(),
        }),
        Err(e) => json!({"error": e}),
    }
}

/// Produce one simulated RTT poll batch (colored ANSI log + JustFloat/Fixed decoded preview).
pub fn demo_rtt_poll(seq: u32, elapsed_s: f64, proto: &str, channels: u32) -> String {
    let t = if elapsed_s.is_finite() && elapsed_s >= 0.0 {
        elapsed_s
    } else {
        0.0
    };
    let n = (channels as usize).clamp(1, 16);
    let mut ring = Vec::new();
    let vals: Vec<f32> = (0..n)
        .map(|k| ((t * 4.0 + k as f64 * 0.9).sin() * (1.0 + 0.3 * k as f64)) as f32)
        .collect();
    if proto == "fixed" {
        for &v in &vals {
            ring.extend_from_slice(&v.to_le_bytes());
        }
    } else {
        for &v in &vals {
            ring.extend_from_slice(&v.to_le_bytes());
        }
        ring.extend_from_slice(&JUSTFLOAT_TAIL);
    }
    // Exercise circular ring-buffer extraction on the demo frame
    let cap = ring.len() + 8;
    let mut padded = vec![0u8; cap];
    let rd = 4;
    let wr = (rd + ring.len()) % cap;
    for (k, &b) in ring.iter().enumerate() {
        padded[(rd + k) % cap] = b;
    }
    let mut raw = read_ring_slice(&padded, rd, wr);
    let decoded = if proto == "fixed" {
        decode_fixed(&mut raw, &[], "f32", n)
    } else {
        decode_justfloat(&mut raw)
    };
    let cb = if seq == 0 {
        Some(demo_rtt_cb_summary())
    } else {
        None
    };
    let line = match seq % 4 {
        0 => format!(
            "\x1b[32m[INFO]\x1b[0m t={t:.3}s loop=1000Hz ch0={:.3}",
            vals[0]
        ),
        1 => format!(
            "\x1b[36m[CTRL]\x1b[0m yaw_err={:.3} rad iq={:.2} A",
            vals[0] * 0.15,
            vals[0] * 4.2
        ),
        2 => format!(
            "\x1b[33m[WARN]\x1b[0m motor_temp={:.1} C",
            42.0 + vals[0].abs() * 8.0
        ),
        _ => format!("\x1b[94m[STAT]\x1b[0m rtt_up0 ok seq={seq}"),
    };
    let mut out = json!({
        "ok": true,
        "line_plain": format!("[RTT #{seq}] t={t:.3}s ch0={:.3}", vals[0]),
        "line_html": ansi_to_html(&line),
        "stream": decoded.into_iter().next().unwrap_or_default(),
    });
    if let Some(info) = cb {
        out["cb"] = info;
    }
    out.to_string()
}

/// Simulated demo RTT downlink command echo (never touches real hardware).
pub fn demo_rtt_send(text: &str, hex_mode: bool) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return json!({"ok": false, "error": "输入为空"}).to_string();
    }
    let reply = if hex_mode {
        let bytes: Result<Vec<u8>, _> = trimmed
            .split_whitespace()
            .map(|tok| u8::from_str_radix(tok.trim_start_matches("0x"), 16))
            .collect();
        match bytes {
            Ok(b) => format!(
                "\x1b[35m[TX HEX]\x1b[0m {} ({} B) -> \x1b[32mACK\x1b[0m",
                b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" "),
                b.len()
            ),
            Err(_) => return json!({"ok": false, "error": "无效的十六进制字节序列"}).to_string(),
        }
    } else if trimmed.eq_ignore_ascii_case("help") {
        "\x1b[36m[DEMO]\x1b[0m 可用命令: help, status, ping".to_owned()
    } else if trimmed.eq_ignore_ascii_case("status") {
        "\x1b[32m[DEMO]\x1b[0m RTT Up#0 Terminal (2048B) · Up#1 Stream (4096B) · Down#0 OK"
            .to_owned()
    } else {
        format!("\x1b[35m[TX]\x1b[0m {trimmed}  \x1b[90m(demo echo)\x1b[0m")
    };
    json!({"ok": true, "line_html": ansi_to_html(&reply), "line_plain": trimmed}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_control_block_and_wraps_ring_buffer() {
        let mut mem = vec![0u8; 256];
        mem[..10].copy_from_slice(RTT_MAGIC);
        mem[16..20].copy_from_slice(&1u32.to_le_bytes()); // max_up
        mem[20..24].copy_from_slice(&1u32.to_le_bytes()); // max_down
        // Up#0 desc at offset 24: sName=0, pBuffer=0x20000100, size=64, wr=4, rd=60, flags=0
        mem[28..32].copy_from_slice(&0x2000_0100u32.to_le_bytes());
        mem[32..36].copy_from_slice(&64u32.to_le_bytes());
        mem[36..40].copy_from_slice(&4u32.to_le_bytes());
        mem[40..44].copy_from_slice(&60u32.to_le_bytes());
        // Down#0 desc at offset 48: pBuffer=0x20000200, size=32
        mem[52..56].copy_from_slice(&0x2000_0200u32.to_le_bytes());
        mem[56..60].copy_from_slice(&32u32.to_le_bytes());

        let cb = parse_rtt_cb(
            0x2000_0000,
            &mut |addr, len| {
                let off = (addr - 0x2000_0000) as usize;
                Ok(mem[off..off + len].to_vec())
            },
            true,
        )
        .unwrap();
        assert_eq!(cb.up_buffers.len(), 1);
        assert_eq!(cb.up_buffers[0].name, "Terminal");
        assert_eq!(cb.down_buffers.len(), 1);

        let ring: Vec<u8> = (0u8..64).collect();
        assert_eq!(read_ring_slice(&ring, 60, 4), vec![60, 61, 62, 63, 0, 1, 2, 3]);
    }

    #[test]
    fn decodes_justfloat_fixed_and_ansi_colors() {
        let mut jf = Vec::new();
        jf.extend_from_slice(&1.5f32.to_le_bytes());
        jf.extend_from_slice(&(-2.25f32).to_le_bytes());
        jf.extend_from_slice(&JUSTFLOAT_TAIL);
        jf.extend_from_slice(&[0xAA, 0xBB]); // trailing partial
        let frames = decode_justfloat(&mut jf);
        assert_eq!(frames, vec![vec![1.5, -2.25]]);
        assert_eq!(jf, vec![0xAA, 0xBB]);

        let mut fx = vec![0x00, 0xAA, 0x55];
        fx.extend_from_slice(&(-100i16).to_le_bytes());
        fx.extend_from_slice(&250i16.to_le_bytes());
        let fx_frames = decode_fixed(&mut fx, &[0xAA, 0x55], "i16", 2);
        assert_eq!(fx_frames, vec![vec![-100.0, 250.0]]);
        assert!(fx.is_empty());

        let html = ansi_to_html("\x1b[32mOK\x1b[0m <tag>");
        assert_eq!(html, "<span style=\"color:#81C995;\">OK</span> &lt;tag&gt;");
    }
}
