//! SEGGER RTT discovery, serialized SWD ring transactions, terminal and telemetry decoding.
use serde_json::{json, Value};

const RTT_MAGIC: &[u8] = b"SEGGER RTT\0\0\0\0\0\0";
const JUSTFLOAT_TAIL: [u8; 4] = [0x00, 0x00, 0x80, 0x7F];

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
    cb_addr.checked_add(24).ok_or("RTT 地址溢出")?;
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
    cb_addr
        .checked_add(24 + total as u32 * 24)
        .ok_or("RTT 描述符地址溢出")?;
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
            || p_buf.checked_add(size).is_none()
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

const DEFAULT_RANGES: &[(u32, usize)] = &[
    (0x2000_0000, 128 * 1024),
    (0x2400_0000, 64 * 1024),
    (0x1000_0000, 64 * 1024),
];

pub fn scan_rtt_cb(
    ranges: &[(u32, usize)],
    chunk_size: usize,
    read: &mut impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
) -> Result<ControlBlock, String> {
    let step = chunk_size.clamp(1, 4096 - 16);
    for &(base, len) in ranges {
        for off in (0..len).step_by(step) {
            let Some(addr) = u32::try_from(off).ok().and_then(|n| base.checked_add(n)) else {
                break;
            };
            let want = (len - off).min(step + 16);
            if addr.checked_add(want as u32 - 1).is_none() {
                break;
            }
            let Ok(data) = read(addr, want) else { break };
            for (i, w) in data.windows(16).take(step).enumerate() {
                if w == RTT_MAGIC {
                    if let Ok(cb) = parse_rtt_cb(addr + i as u32, read, true) {
                        return Ok(cb);
                    }
                }
            }
            if data.len() < want {
                break;
            }
        }
    }
    Err("未在 SRAM 中找到有效 SEGGER RTT 控制块".into())
}

fn summary(cb: &ControlBlock) -> Value {
    let list = |buffers: &[BufferDesc]| {
        buffers.iter().map(|b|json!({"index":b.index,"name":b.name,"size":b.size,"buf_addr":format!("0x{:08X}",b.buf_addr),"rd_off":b.rd_off,"wr_off":b.wr_off})).collect::<Vec<_>>()
    };
    let up = list(&cb.up_buffers);
    let down = list(&cb.down_buffers);
    json!({"ok":true,"cb_addr":format!("0x{:08X}",cb.cb_addr),"up_buffers":up,"down_buffers":down,"up":up,"down":down})
}

fn read_up(
    d: &mut BufferDesc,
    mut read: impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
    mut write: impl FnMut(u32, Vec<u8>) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let n = ((d.size + d.wr_off - d.rd_off) % d.size).min(16384);
    let mut bytes = Vec::with_capacity(n as usize);
    let mut rd = d.rd_off;
    while bytes.len() < n as usize {
        let count = (n - bytes.len() as u32).min(d.size - rd).min(4096);
        let part = read(d.buf_addr + rd, count as usize)?;
        if part.len() > count as usize {
            return Err("RTT 读取长度异常".into());
        }
        rd = (rd + part.len() as u32) % d.size;
        bytes.extend_from_slice(&part);
        if part.len() < count as usize {
            break;
        }
    }
    if !bytes.is_empty() {
        write(d.desc_addr + 16, rd.to_le_bytes().to_vec())?;
        d.rd_off = rd;
    }
    Ok(bytes)
}

fn write_down(
    d: &mut BufferDesc,
    payload: &[u8],
    mut write: impl FnMut(u32, Vec<u8>) -> Result<(), String>,
) -> Result<usize, String> {
    let free = (d.size + d.rd_off - d.wr_off - 1) % d.size;
    let n = payload.len().min(free as usize);
    let mut wr = d.wr_off;
    let mut sent = 0;
    while sent < n {
        let len = (n - sent).min((d.size - wr) as usize).min(4096);
        write(d.buf_addr + wr, payload[sent..sent + len].to_vec())?;
        wr = (wr + len as u32) % d.size;
        sent += len;
    }
    if n > 0 {
        write(d.desc_addr + 12, wr.to_le_bytes().to_vec())?;
        d.wr_off = wr;
    }
    Ok(n)
}

fn decode_justfloat(buf: &mut Vec<u8>, channels: usize) -> Vec<Vec<f64>> {
    let mut frames = vec![];
    let mut pos = 0;
    while let Some(span) = buf[pos..].windows(4).position(|w| w == JUSTFLOAT_TAIL) {
        let tail = pos + span;
        let size = if channels == 0 { span } else { channels * 4 };
        if size <= span && (4..=128).contains(&size) && size.is_multiple_of(4) {
            let values: Vec<_> = buf[tail - size..tail]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b) as f64)
                .collect();
            if values.iter().all(|v| v.is_finite()) {
                frames.push(values)
            }
        }
        pos = tail + 4;
    }
    buf.drain(..pos.max(buf.len().saturating_sub(131)));
    frames
}

fn decode_fixed(
    buf: &mut Vec<u8>,
    header: &[u8],
    tail: &[u8],
    dtype: &str,
    channels: usize,
) -> Vec<Vec<f64>> {
    let width = match dtype {
        "i8" | "u8" => 1,
        "i16" | "u16" => 2,
        _ => 4,
    };
    let size = header.len() + channels.clamp(1, 32) * width + tail.len();
    let mut frames = vec![];
    let mut pos = 0;
    while buf.len() - pos >= size {
        let frame = &buf[pos..pos + size];
        if !frame.starts_with(header) || !frame.ends_with(tail) {
            pos += 1;
            continue;
        }
        let values: Vec<_> = frame[header.len()..size - tail.len()]
            .chunks_exact(width)
            .map(|b| match dtype {
                "i8" => b[0] as i8 as f64,
                "u8" => b[0] as f64,
                "i16" => i16::from_le_bytes(b.try_into().unwrap()) as f64,
                "u16" => u16::from_le_bytes(b.try_into().unwrap()) as f64,
                "i32" => i32::from_le_bytes(b.try_into().unwrap()) as f64,
                "u32" => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                _ => f32::from_le_bytes(b.try_into().unwrap()) as f64,
            })
            .collect();
        if values.iter().all(|v| v.is_finite()) {
            frames.push(values)
        }
        pos += size;
    }
    buf.drain(..pos);
    frames
}

fn hex_bytes(s: &str) -> Result<Vec<u8>, String> {
    let compact: String = s
        .split_whitespace()
        .map(|v| {
            v.strip_prefix("0x")
                .or_else(|| v.strip_prefix("0X"))
                .unwrap_or(v)
        })
        .collect();
    if !compact.len().is_multiple_of(2) || !compact.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("无效 HEX 字节序列".into());
    }
    Ok(crate::memory::parse_hex_bytes(&compact))
}

#[derive(Default)]
pub struct RttStreamDecoder {
    config: Value,
    buf: Vec<u8>,
}
impl RttStreamDecoder {
    fn feed(&mut self, cfg: &Value, bytes: &[u8]) -> Result<Vec<Vec<f64>>, String> {
        if self.config != *cfg {
            self.buf.clear();
            self.config = cfg.clone()
        }
        let channels = cfg["channels"].as_u64().unwrap_or(0).min(32) as usize;
        Ok(match cfg["proto"].as_str() {
            Some("fixed") => {
                let hdr = hex_bytes(cfg["header"].as_str().unwrap_or(""))?;
                let tail = hex_bytes(cfg["tail"].as_str().unwrap_or(""))?;
                self.buf.extend_from_slice(bytes);
                decode_fixed(
                    &mut self.buf,
                    &hdr,
                    &tail,
                    cfg["dtype"].as_str().unwrap_or("f32"),
                    channels,
                )
            }
            Some("firewater") => {
                self.buf.extend_from_slice(bytes);
                let mut frames = Vec::new();
                let mut pos = 0;
                while let Some(len) = self.buf[pos..].iter().position(|&b| b == b'\n') {
                    if let Ok(line) = std::str::from_utf8(&self.buf[pos..pos + len]) {
                        let data = line.rsplit_once(':').map_or(line, |(_, s)| s);
                        if let Ok(v) = data
                            .split(',')
                            .take(33)
                            .map(|n| n.trim().parse::<f64>())
                            .collect::<Result<Vec<_>, _>>()
                        {
                            if v.len() <= 32 && v.iter().all(|n| n.is_finite()) {
                                frames.push(v)
                            }
                        }
                    }
                    pos += len + 1;
                }
                self.buf.drain(..pos);
                if self.buf.len() > 65536 {
                    self.buf.clear()
                }
                frames
            }
            _ => {
                self.buf.extend_from_slice(bytes);
                decode_justfloat(&mut self.buf, channels)
            }
        })
    }
}

fn plain(s: &str) -> String {
    static ANSI: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    ANSI.get_or_init(|| regex::Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap())
        .replace_all(s, "")
        .into_owned()
}
pub fn export_rtt_log(path: &str, log: &str) -> Result<(), String> {
    use std::io::Write;
    if log.is_empty() {
        return Err("暂无 RTT 日志".into());
    }
    let mut file = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
    writeln!(file, "{}", plain(log).trim_end_matches('\n'))
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())
}

use crate::stream::MemoryPort;
use std::{collections::HashMap, sync::mpsc};

pub struct Batch {
    pub info: Value,
    pub frames: Vec<Vec<f64>>,
}
type Reply = Result<Batch, String>;
struct Job {
    client: String,
    request: Value,
    reply: mpsc::Sender<Reply>,
}

/// One queue per probe, so multiple terminals cannot interleave ring transactions.
#[derive(Default)]
pub struct Session {
    worker: Option<mpsc::Sender<Option<Job>>>,
    pending: HashMap<String, mpsc::Receiver<Reply>>,
    demo: HashMap<String, RttStreamDecoder>,
}
impl Session {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.demo.clear();
        if let Some(tx) = &self.worker {
            let _ = tx.send(None);
        }
    }
    pub fn request(
        &mut self,
        stream: &crate::stream::Stream,
        client: &str,
        request: Value,
        time: f64,
    ) -> Result<Option<Batch>, String> {
        if request["op"] == "take" {
            let rx = self.pending.get(client).ok_or("RTT 请求已重置")?;
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(_) => Err("RTT 后台任务已停止".into()),
            };
            self.pending.remove(client);
            return result.map(Some);
        }
        if !stream.hardware {
            return transact(
                None,
                &request,
                self.demo.entry(client.to_owned()).or_default(),
                time,
            )
            .map(Some);
        }
        if self.pending.contains_key(client) {
            return Err("RTT 请求处理中".into());
        }
        let worker = self.worker.get_or_insert_with(|| {
            let port = stream.memory_port();
            let (tx, rx) = mpsc::channel::<Option<Job>>();
            std::thread::spawn(move || {
                let mut decoders = HashMap::<String, RttStreamDecoder>::new();
                for job in rx {
                    let Some(job) = job else {
                        decoders.clear();
                        continue;
                    };
                    let decoder = decoders.entry(job.client).or_default();
                    let _ = job
                        .reply
                        .send(transact(Some(&port), &job.request, decoder, 0.));
                }
            });
            tx
        });
        let (reply, rx) = mpsc::channel();
        worker
            .send(Some(Job {
                client: client.to_owned(),
                request,
                reply,
            }))
            .map_err(|_| "RTT 后台任务不可用")?;
        self.pending.insert(client.to_owned(), rx);
        Ok(None)
    }
}

fn demo_bytes(cfg: &Value, t: f64) -> Result<Vec<u8>, String> {
    let n = cfg["channels"]
        .as_u64()
        .filter(|&n| n > 0)
        .unwrap_or(3)
        .min(32);
    let vals: Vec<_> = (0..n)
        .map(|i| ((t * 4. + i as f64 * 0.9).sin() * (1. + 0.3 * i as f64)) as f32)
        .collect();
    if cfg["proto"] == "firewater" {
        return Ok(format!(
            "imu:{}\n",
            vals.iter()
                .map(f32::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
        .into_bytes());
    }
    let fixed = cfg["proto"] == "fixed";
    let mut bytes = vec![];
    if fixed {
        bytes.extend(hex_bytes(cfg["header"].as_str().unwrap_or(""))?)
    }
    for v in vals {
        let i = (v * 10.) as i32;
        match if fixed { cfg["dtype"].as_str() } else { None } {
            Some("i8" | "u8") => bytes.push(i as u8),
            Some("i16" | "u16") => bytes.extend((i as i16).to_le_bytes()),
            Some("i32" | "u32") => bytes.extend(i.to_le_bytes()),
            _ => bytes.extend(v.to_le_bytes()),
        }
    }
    if fixed {
        bytes.extend(hex_bytes(cfg["tail"].as_str().unwrap_or(""))?)
    } else {
        bytes.extend(JUSTFLOAT_TAIL)
    }
    Ok(bytes)
}

fn transact(
    port: Option<&MemoryPort>,
    req: &Value,
    decoder: &mut RttStreamDecoder,
    t: f64,
) -> Reply {
    let op = req["op"].as_str().ok_or("缺少 RTT 操作")?;
    let cfg = &req["config"];
    let addr = req["addr"].as_u64().unwrap_or(0) as u32;
    let idx = req["index"].as_u64().unwrap_or(0) as usize;
    let mut frames = vec![];
    let mut info = if let Some(port) = port {
        let mut read = |a, n| port.read_mem(a, n);
        let write = |a, b| port.write_mem(a, b);
        let mut cb = if op == "locate" {
            *decoder = Default::default();
            let ranges: Vec<(u32, usize)> =
                serde_json::from_value(req["ranges"].clone()).unwrap_or_default();
            let hint = if addr == 0 {
                Err("无地址".into())
            } else {
                parse_rtt_cb(addr, &mut read, true)
            };
            hint.or_else(|_| {
                scan_rtt_cb(
                    if ranges.is_empty() {
                        DEFAULT_RANGES
                    } else {
                        &ranges
                    },
                    4080,
                    &mut read,
                )
            })?
        } else {
            parse_rtt_cb(addr, &mut read, true)?
        };
        match op {
            "locate" => summary(&cb),
            "send" => {
                let d = cb
                    .down_buffers
                    .iter_mut()
                    .find(|b| b.index == idx)
                    .ok_or_else(|| format!("未找到 Down#{idx}"))?;
                let text = req["text"].as_str().unwrap_or("");
                let payload = if req["hex"] == true {
                    hex_bytes(text)?
                } else {
                    text.as_bytes().to_vec()
                };
                let n = write_down(d, &payload, write)?;
                if n == 0 {
                    return Err("Down 缓冲区已满或发送内容为空".into());
                }
                json!({"ok":true,"bytes":n,"total":payload.len(),"line_plain":format!("> {}",text.trim_end()),"line_html":ansi_to_html(&format!("> {}",text.trim_end()))})
            }
            "poll" => {
                let Some(d) = cb.up_buffers.iter_mut().find(|b| b.index == idx) else {
                    let mut result = summary(&cb);
                    result["error"] = json!(format!("未找到 Up#{idx}"));
                    result["ok"] = json!(false);
                    return Ok(Batch {
                        info: result,
                        frames,
                    });
                };
                // Validate before acknowledging target bytes, even while editing a HEX field.
                if cfg["proto"] == "fixed" {
                    hex_bytes(cfg["header"].as_str().unwrap_or(""))?;
                    hex_bytes(cfg["tail"].as_str().unwrap_or(""))?;
                }
                let bytes = read_up(d, read, write)?;
                let mut result = summary(&cb);
                result["bytes"] = json!(bytes.len());
                if cfg.is_object() {
                    frames = decoder.feed(cfg, &bytes)?;
                } else {
                    *decoder = Default::default();
                    let line = String::from_utf8_lossy(&bytes);
                    result["line_plain"] = json!(plain(&line));
                    result["line_html"] = json!(ansi_to_html(&line));
                }
                result
            }
            _ => return Err("未知 RTT 操作".into()),
        }
    } else {
        match op {
            "locate" => demo_rtt_cb_summary(),
            "send" => serde_json::from_str(&demo_rtt_send(
                req["text"].as_str().unwrap_or(""),
                req["hex"] == true,
            ))
            .map_err(|e| e.to_string())?,
            "poll" => {
                let seq = req["seq"].as_u64().unwrap_or(0) as u32;
                if cfg.is_object() {
                    frames = decoder.feed(cfg, &demo_bytes(cfg, t)?)?
                }
                let line = format!("Up#{idx} · {}", demo_line(seq, t));
                json!({"ok":true,"line_plain":plain(&line),"line_html":ansi_to_html(&line)})
            }
            _ => return Err("未知 RTT 操作".into()),
        }
    };
    info["stream"] = json!(frames.last());
    Ok(Batch { info, frames })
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
                    .filter_map(|s| {
                        if s.is_empty() {
                            Some(0)
                        } else {
                            s.parse().ok()
                        }
                    })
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
/// through `parse_rtt_cb` (read-only demo simulation).
pub fn demo_rtt_cb_summary() -> Value {
    let mut mem = [0u8; 160];
    mem[..16].copy_from_slice(RTT_MAGIC);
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
        Ok(mut cb) => {
            cb.up_buffers[1].name = "Stream".into();
            summary(&cb)
        }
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
    let cfg = json!({"proto":proto,"channels":channels.clamp(1,32)});
    let raw = demo_bytes(&cfg, t).unwrap_or_default();
    let decoded = RttStreamDecoder::default()
        .feed(&cfg, &raw)
        .unwrap_or_default();
    let cb = if seq == 0 {
        Some(demo_rtt_cb_summary())
    } else {
        None
    };
    let line = demo_line(seq, t);
    let mut out = json!({
        "ok": true,
        "line_plain": plain(&line),
        "line_html": ansi_to_html(&line),
        "stream": decoded.into_iter().next().unwrap_or_default(),
    });
    if let Some(info) = cb {
        out["cb"] = info;
    }
    out.to_string()
}

fn demo_line(seq: u32, t: f64) -> String {
    let value = (t * 4.).sin() as f32;
    match seq % 4 {
        0 => format!(
            "\x1b[32m[INFO]\x1b[0m t={t:.3}s loop=1000Hz ch0={:.3}",
            value
        ),
        1 => format!(
            "\x1b[36m[CTRL]\x1b[0m yaw_err={:.3} rad iq={:.2} A",
            value * 0.15,
            value * 4.2
        ),
        2 => format!(
            "\x1b[33m[WARN]\x1b[0m motor_temp={:.1} C",
            42.0 + value.abs() * 8.0
        ),
        _ => format!("\x1b[94m[STAT]\x1b[0m rtt ok seq={seq}"),
    }
}

/// Simulated demo RTT downlink command echo (never touches real hardware).
pub fn demo_rtt_send(text: &str, hex_mode: bool) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return json!({"ok": false, "error": "输入为空"}).to_string();
    }
    let reply = if hex_mode {
        match hex_bytes(trimmed) {
            Ok(b) => format!(
                "\x1b[35m[TX HEX]\x1b[0m {} ({} B) -> \x1b[32mACK\x1b[0m",
                b.iter()
                    .map(|x| format!("{x:02X}"))
                    .collect::<Vec<_>>()
                    .join(" "),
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
    json!({"ok": true, "line_html": ansi_to_html(&reply), "line_plain": plain(&reply)}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = 0x2000_0000;

    fn memory() -> Vec<u8> {
        let mut ram = vec![0; 512];
        ram[8..24].copy_from_slice(RTT_MAGIC); // Invalid count
        let cb = &mut ram[124..];
        cb[..16].copy_from_slice(RTT_MAGIC);
        for (offset, value) in [
            (16, 2u32),
            (20, 2),
            (52, BASE + 300),
            (56, 8),
            (60, 2),
            (64, 6),
            (100, BASE + 320),
            (104, 8),
            (108, 6),
            (112, 4),
        ] {
            cb[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        ram[300..308].copy_from_slice(b"abcdefgh");
        ram
    }

    #[test]
    fn scan_overlapping_chunks_rejects_false_hits() {
        let ram = memory();
        let mut read = |a: u32, n: usize| {
            let i = (a - BASE) as usize;
            ram.get(i..i + n)
                .map(|s| s.to_vec())
                .ok_or("unmapped".into())
        };
        assert!(scan_rtt_cb(&[(BASE, 100)], 64, &mut read).is_err());
        let cb = scan_rtt_cb(&[(BASE + 5000, 256), (BASE, 512)], 64, &mut read).unwrap();
        assert_eq!(cb.cb_addr, BASE + 124);
        assert_eq!(cb.up_buffers[0].index, 1);
        assert_eq!(cb.down_buffers[0].index, 1);
    }

    #[test]
    fn ring_commits_actual_reads_and_publishes_only_free_down_bytes() {
        let ram = memory();
        let mut read = |a: u32, n: usize| {
            let i = (a - BASE) as usize;
            Ok(ram[i..i + n].to_vec())
        };
        let mut cb = parse_rtt_cb(BASE + 124, &mut read, true).unwrap();
        let mut writes = vec![];
        let up = &mut cb.up_buffers[0];
        let data = read_up(up, &mut read, |a, b| {
            writes.push((a, b));
            Ok(())
        })
        .unwrap();
        assert_eq!(data, b"ghab");
        assert_eq!(writes, [(up.desc_addr + 16, 2u32.to_le_bytes().to_vec())]);
        assert!(read_up(up, &mut read, |_, _| panic!()).unwrap().is_empty());
        up.wr_off = 6;
        read_up(up, |_, _| Ok(vec![7]), |_, _| Ok(())).unwrap();
        assert_eq!(up.rd_off, 3);
        assert!(read_up(up, &mut read, |_, _| Err("failed".into())).is_err());
        assert_eq!(up.rd_off, 3);
        let down = &mut cb.down_buffers[0];
        writes.clear();
        assert_eq!(
            write_down(down, b"123456", |a, b| {
                writes.push((a, b));
                Ok(())
            })
            .unwrap(),
            5
        );
        assert_eq!(
            writes,
            [
                (BASE + 326, b"12".to_vec()),
                (BASE + 320, b"345".to_vec()),
                (down.desc_addr + 12, 3u32.to_le_bytes().to_vec())
            ]
        );
        assert_eq!(write_down(down, b"x", |_, _| panic!()).unwrap(), 0);
    }

    #[test]
    fn fragmented_protocols_and_configuration_reset() {
        let mut dec = RttStreamDecoder::default();
        for channels in [0, 2] {
            let cfg = json!({"proto":"justfloat","channels":channels});
            let input = [1.25f32.to_le_bytes(), (-2f32).to_le_bytes(), JUSTFLOAT_TAIL].concat();
            for split in 1..input.len() {
                assert!(dec.feed(&cfg, &input[..split]).unwrap().is_empty());
                assert_eq!(dec.feed(&cfg, &input[split..]).unwrap(), [vec![1.25, -2.]]);
            }
        }
        for dtype in ["f32", "i32", "u32", "i16", "u16", "i8", "u8"] {
            let cfg =
                json!({"proto":"fixed","channels":2,"header":"AA 55","tail":"0D0A","dtype":dtype});
            let input = demo_bytes(&cfg, 0.2).unwrap();
            let mut result = vec![];
            for b in [vec![99], input.clone(), input].concat() {
                result.extend(dec.feed(&cfg, &[b]).unwrap())
            }
            assert_eq!(result.len(), 2);
            assert_eq!(result[0], result[1]);
            assert_eq!(result[0].len(), 2);
        }
        let cfg = json!({"proto":"firewater"});
        assert!(dec.feed(&cfg, b"imu:1.2,3").unwrap().is_empty());
        assert_eq!(
            dec.feed(&cfg, b".4\r\nbad\n0,-2\n").unwrap(),
            [vec![1.2, 3.4], vec![0., -2.]]
        );
    }

    #[test]
    fn log_export_strips_ansi_preserves_utf8_and_refuses_overwrite() {
        let path = std::env::temp_dir().join(format!("rtt-{}.txt", std::process::id()));
        let file = path.to_str().unwrap();
        export_rtt_log(file, "[1] \x1b[32m日志\x1b[0m\nOK").unwrap();
        assert!(export_rtt_log(file, "replacement").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "[1] 日志\nOK\n");
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn simulated_probe_locates_and_consumes_sparse_channel_once() {
        use crate::stream::{ProbeOp, Stream};
        use std::time::{Duration, Instant};
        let mut ram = memory();
        let stream = Stream::hardware_paced_with_start(
            |_| Ok(vec![]),
            move |op| match op {
                ProbeOp::ReadMem { addr, len, reply } => {
                    let i = (addr - BASE) as usize;
                    reply.send(Ok(ram[i..i + len].to_vec())).unwrap();
                }
                ProbeOp::WriteMem { addr, data, reply } => {
                    let i = (addr - BASE) as usize;
                    ram[i..i + data.len()].copy_from_slice(&data);
                    reply.send(Ok(())).unwrap();
                }
                _ => panic!(),
            },
            1.,
            false,
        );
        let mut session = Session::default();
        let mut perform = |req| {
            assert!(session.request(&stream, "test", req, 0.).unwrap().is_none());
            let now = Instant::now();
            loop {
                if let Some(batch) = session
                    .request(&stream, "test", json!({"op":"take"}), 0.)
                    .unwrap()
                {
                    break batch.info;
                }
                assert!(now.elapsed() < Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        assert_eq!(
            perform(json!({"op":"locate","ranges":[[BASE,512]]}))["cb_addr"],
            "0x2000007C"
        );
        let poll = json!({"op":"poll","addr":BASE+124,"index":1});
        assert_eq!(perform(poll.clone())["line_plain"], "ghab");
        assert_eq!(perform(poll)["bytes"], 0);
        assert_eq!(
            perform(json!({"op":"send","addr":BASE+124,"index":1,"text":"AA 55 01","hex":true}))
                ["bytes"],
            3
        );
    }

    #[test]
    fn parses_control_block_and_wraps_ring_buffer() {
        let mut mem = vec![0u8; 256];
        mem[..16].copy_from_slice(RTT_MAGIC);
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

        let mut up = cb.up_buffers[0].clone();
        let bytes = read_up(
            &mut up,
            |addr, n| Ok(((addr - 0x2000_0100) as u8..).take(n).collect()),
            |_, _| Ok(()),
        )
        .unwrap();
        assert_eq!(bytes, vec![60, 61, 62, 63, 0, 1, 2, 3]);
    }

    #[test]
    fn decodes_justfloat_fixed_and_ansi_colors() {
        let mut jf = Vec::new();
        jf.extend_from_slice(&1.5f32.to_le_bytes());
        jf.extend_from_slice(&(-2.25f32).to_le_bytes());
        jf.extend_from_slice(&JUSTFLOAT_TAIL);
        jf.extend_from_slice(&[0xAA, 0xBB]); // trailing partial
        let frames = decode_justfloat(&mut jf, 0);
        assert_eq!(frames, vec![vec![1.5, -2.25]]);
        assert_eq!(jf, vec![0xAA, 0xBB]);

        let mut fx = vec![0x00, 0xAA, 0x55];
        fx.extend_from_slice(&(-100i16).to_le_bytes());
        fx.extend_from_slice(&250i16.to_le_bytes());
        let fx_frames = decode_fixed(&mut fx, &[0xAA, 0x55], &[], "i16", 2);
        assert_eq!(fx_frames, vec![vec![-100.0, 250.0]]);
        assert!(fx.is_empty());

        let html = ansi_to_html("\x1b[32mOK\x1b[0m <tag>");
        assert_eq!(html, "<span style=\"color:#81C995;\">OK</span> &lt;tag&gt;");
    }
}
