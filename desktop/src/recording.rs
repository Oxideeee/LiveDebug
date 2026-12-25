mod archive;
pub(crate) mod fit;
mod interval;
pub(crate) mod spectrum;
mod xy;
use crate::{envelope, ffi::Point};

#[derive(Default)]
struct Channel {
    archive: archive::Archive,
    extrema: Option<(f64, f64)>,
    name: String,
    t: Vec<f64>,
    y: Vec<f64>,
}

impl Channel {
    fn push(&mut self, t: f64, value: f64) {
        if value.is_finite() {
            let (lo, hi) = self.extrema.unwrap_or((value, value));
            self.extrema = Some((lo.min(value), hi.max(value)));
        }
        self.t.push(t);
        self.y.push(value);
    }
}

struct Magnitude {
    indices: Vec<usize>,
    data: Channel,
}

impl Magnitude {
    fn plan(channels: &[Channel], watches: &[serde_json::Value]) -> Vec<Self> {
        let mut columns = std::collections::HashMap::new();
        for (i, c) in channels.iter().enumerate() {
            let key = c.name.strip_prefix("[模拟] ").unwrap_or(&c.name);
            columns
                .entry(key)
                .and_modify(|idx| *idx = None)
                .or_insert(Some(i));
        }
        watches
            .iter()
            .filter_map(|w| {
                let count = usize::try_from(w["count"].as_u64()?).ok()?;
                let name = w["name"].as_str()?;
                if count < 2 || count > channels.len() || w["is_struct"] == true {
                    return None;
                }
                let indices = (0..count)
                    .map(|i| {
                        columns
                            .get(format!("{name}[{i}]").as_str())
                            .copied()
                            .flatten()
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Self {
                    indices,
                    data: Channel {
                        name: name.to_owned(),
                        ..Default::default()
                    },
                })
            })
            .collect()
    }
    // Never combine samples from different rows, even with duplicate timestamps.
    fn append(&mut self, t: f64, row: &[f64]) {
        let mut norm = 0_f64;
        for &i in &self.indices {
            let Some(&v) = row.get(i) else { return };
            if !v.is_finite() {
                return;
            }
            norm = norm.hypot(v);
        }
        if norm.is_finite() {
            self.data.push(t, norm);
        }
    }
}
#[derive(Default)]
pub struct Recording {
    pub keep_history: bool,
    magnitudes: Vec<Magnitude>,
    capture: Option<Capture>,
    trail_history: f64,
    stream: Option<crate::stream::Stream>,
    live_plan: Option<std::sync::Arc<std::sync::Mutex<crate::watch::Plan>>>,
    demo_stream: bool,
    channels: Vec<Channel>,
    start: f64,
    end: f64,
}

struct Capture {
    path: String,
    writer: csv::Writer<std::fs::File>,
    rows: u64,
    offset: f64,
    last: f64,
}

impl Capture {
    fn append(&mut self, t: f64, values: &[f64]) -> csv::Result<()> {
        self.last = self.offset + t;
        self.writer.write_record(
            [self.rows.to_string(), self.last.to_string()]
                .into_iter()
                .chain(values.iter().map(|v| {
                    if v.is_finite() {
                        v.to_string()
                    } else {
                        String::new()
                    }
                })),
        )?;
        self.rows += 1;
        Ok(())
    }
}

impl Recording {
    pub fn bind_arrays(&mut self, watches: &[serde_json::Value]) {
        self.magnitudes = Magnitude::plan(&self.channels, watches);
    }
    pub fn magnitude_names(&self) -> Vec<String> {
        self.magnitudes
            .iter()
            .map(|m| m.data.name.clone())
            .collect()
    }
    fn channel(&self, index: usize) -> Option<&Channel> {
        self.channels.get(index).or_else(|| {
            self.magnitudes
                .get(index.checked_sub(self.channels.len())?)
                .map(|m| &m.data)
        })
    }

    pub fn capture_path(&self) -> String {
        self.capture
            .as_ref()
            .map(|c| c.path.clone())
            .unwrap_or_default()
    }
    pub fn capture_rows(&self) -> u64 {
        self.capture.as_ref().map_or(0, |c| c.rows)
    }
    pub fn end_capture(&mut self) -> std::io::Result<()> {
        if let Some(mut file) = self.capture.take() {
            file.writer.flush()?;
            file.writer.get_ref().sync_all()?;
        }
        Ok(())
    }
    pub fn record(&mut self, path: &str) -> csv::Result<()> {
        if self.capture.is_some()
            || !self
                .stream
                .as_ref()
                .is_some_and(|s| s.running && s.error.is_empty())
        {
            return Err(std::io::Error::other("请先启动采集或结束当前录制").into());
        }
        let mut writer = csv::Writer::from_writer(std::fs::File::create_new(path)?);
        writer.write_record(
            ["Index", "Time"]
                .into_iter()
                .chain(self.channels.iter().map(|c| c.name.as_str())),
        )?;
        writer.flush()?;
        self.capture = Some(Capture {
            path: path.to_owned(),
            writer,
            rows: 0,
            offset: 0.,
            last: 0.,
        });
        Ok(())
    }

    pub fn streaming(names: Vec<String>, stream: crate::stream::Stream) -> Self {
        Self {
            channels: names
                .into_iter()
                .map(|name| Channel {
                    name,
                    ..Default::default()
                })
                .collect(),
            magnitudes: vec![],
            keep_history: false,
            capture: None,
            trail_history: 0.,
            stream: Some(stream),
            live_plan: None,
            demo_stream: false,
            start: 0.,
            end: 0.001,
        }
    }
    /// Connect or reconnect a probe/demo stream directly inside the current window (1:1 Python workflow).
    pub fn connect_in_place(
        &mut self,
        mode: &str,
        project_json: &str,
        speed_khz: u32,
        poll_ms: f64,
        adaptive_pace: bool,
        auto_run: bool,
    ) -> Result<Vec<String>, String> {
        self.disconnect_in_place();
        let plan = crate::watch::Plan::project_allow_empty(project_json)?;
        let device = if plan.device.is_empty() {
            "STM32F407IG".to_owned()
        } else {
            plan.device.clone()
        };
        let is_demo = mode == "demo" || mode == "mock";
        let raw_names: Vec<String> = if is_demo {
            plan.names.iter().map(|n| format!("[模拟] {n}")).collect()
        } else {
            plan.names.clone()
        };
        let shared = std::sync::Arc::new(std::sync::Mutex::new(plan));
        let stream = if is_demo {
            let p_clone = shared.clone();
            crate::stream::Stream::spawn_paced_with_start(
                move |t| {
                    let mut p = p_clone.lock().unwrap();
                    p.sample_demo_frame(t)
                },
                poll_ms.clamp(0.5, 5000.0),
                auto_run,
            )
        } else if let Some(serial) = mode.strip_prefix("jlink:") {
            crate::jlink::connect_dynamic(
                shared.clone(),
                serial,
                &device,
                speed_khz,
                poll_ms,
                adaptive_pace,
                auto_run,
            )?
        } else {
            return Err(format!("暂不支持的探针模式: {mode}"));
        };
        self.channels = raw_names
            .iter()
            .map(|name| Channel {
                name: name.clone(),
                ..Default::default()
            })
            .collect();
        self.magnitudes.clear();
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(project_json) {
            if let Some(ws) = doc["profile"]["watch"].as_array() {
                self.bind_arrays(ws);
            }
        }
        self.keep_history = true;
        self.start = 0.;
        self.end = 0.001;
        self.stream = Some(stream);
        self.live_plan = Some(shared);
        self.demo_stream = is_demo;
        Ok(raw_names)
    }
    pub fn disconnect_in_place(&mut self) {
        let _ = self.end_capture();
        self.stream = None;
        self.live_plan = None;
        self.demo_stream = false;
        self.channels.clear();
        self.magnitudes.clear();
        self.start = 0.;
        self.end = 0.001;
    }
    /// Hot-swap the active watch list on an open live session without disconnecting the probe.
    pub fn update_live_watches(&mut self, project_json: &str) -> Result<Vec<String>, String> {
        let Some(shared) = self.live_plan.as_ref() else {
            return Ok(self.names());
        };
        let new_plan = crate::watch::Plan::project_allow_empty(project_json)?;
        let raw_names: Vec<String> = if self.demo_stream {
            new_plan
                .names
                .iter()
                .map(|n| format!("[模拟] {n}"))
                .collect()
        } else {
            new_plan.names.clone()
        };
        *shared.lock().unwrap() = new_plan;
        if let Some(s) = self.stream.as_mut() {
            s.swap_generation();
        }
        let mut old_by_name: std::collections::HashMap<String, Channel> = self
            .channels
            .drain(..)
            .map(|c| (c.name.clone(), c))
            .collect();
        self.channels = raw_names
            .iter()
            .map(|name| {
                old_by_name.remove(name).unwrap_or_else(|| Channel {
                    name: name.clone(),
                    ..Default::default()
                })
            })
            .collect();
        self.magnitudes.clear();
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(project_json) {
            if let Some(ws) = doc["profile"]["watch"].as_array() {
                self.bind_arrays(ws);
            }
        }
        Ok(raw_names)
    }
    pub fn clear_samples(&mut self) {
        for c in self
            .channels
            .iter_mut()
            .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
        {
            c.archive = Default::default();
            c.extrema = None;
            c.t.clear();
            c.y.clear();
        }
        self.start = 0.;
        self.end = 0.001;
    }
    pub fn swd_blocks(&self) -> u32 {
        if let Some(plan) = &self.live_plan {
            if let Ok(p) = plan.lock() {
                if p.regions.is_empty() {
                    return 0;
                }
                return crate::watch::coalesce_read_blocks(&p.regions, 64, 256).len() as u32;
            }
        }
        if self.channels.is_empty() {
            0
        } else {
            1
        }
    }
    pub fn read_raw_hex(&self, addr: u32, len: u32) -> String {
        let clamped = len.clamp(1, 256) as usize;
        if let Some(stream) = self.stream.as_ref() {
            if stream.hardware {
                if let Ok(bytes) = stream.read_mem(addr, clamped) {
                    return bytes.iter().map(|b| format!("{b:02X}")).collect::<String>();
                }
                return String::new();
            }
        }
        // Deterministic demo bytes when connected to mock backend
        let mut out = String::with_capacity(clamped * 2);
        let t_bits = (self.end * 10.0) as u32;
        for i in 0..clamped {
            let b = ((addr.wrapping_add(i as u32).wrapping_mul(31)) ^ t_bits.wrapping_add(i as u32)) as u8;
            out.push_str(&format!("{b:02X}"));
        }
        out
    }
    pub fn write_svd_register(&self, addr: u32, value: u32) -> Result<(), String> {
        let Some(stream) = self.stream.as_ref() else {
            return Err("未连接探针".into());
        };
        if !stream.hardware {
            return Err("模拟模式不支持写入硬件外设寄存器".into());
        }
        stream.write_mem(addr, value.to_le_bytes().to_vec())
    }
    pub fn write_memory_bytes(&self, addr: u32, hex_bytes: &str) -> Result<(), String> {
        let Some(stream) = self.stream.as_ref() else {
            return Err("未连接探针".into());
        };
        if !stream.hardware {
            return Err("模拟模式不支持写入目标内存".into());
        }
        let bytes = crate::memory::parse_hex_bytes(hex_bytes);
        if bytes.is_empty() {
            return Err("请输入有效的十六进制字节".into());
        }
        stream.write_mem(addr, bytes)
    }
    pub fn send_hardware_rtt(
        &self,
        cb_addr: u32,
        down_idx: usize,
        text: &str,
        hex_mode: bool,
    ) -> Result<String, String> {
        let Some(stream) = self.stream.as_ref() else {
            return Err("未连接探针".into());
        };
        if !stream.hardware {
            return Ok(crate::rtt::demo_rtt_send(text, hex_mode));
        }
        let payload = if hex_mode {
            let b = crate::memory::parse_hex_bytes(text);
            if b.is_empty() {
                return Err("无效 HEX 发送数据".into());
            }
            b
        } else {
            text.as_bytes().to_vec()
        };
        let mut reader = |a: u32, n: usize| stream.read_mem(a, n);
        let cb = crate::rtt::parse_rtt_cb(cb_addr, &mut reader, true)?;
        let down = cb
            .down_buffers
            .iter()
            .find(|b| b.index == down_idx)
            .ok_or_else(|| format!("未找到 RTT Down#{down_idx}"))?;
        let size = down.size as usize;
        if payload.len() >= size {
            return Err("发送内容超出 RTT 下行缓冲区大小".into());
        }
        let mut wr = down.wr_off as usize;
        let first_chunk = (size - wr).min(payload.len());
        stream.write_mem(
            down.buf_addr.wrapping_add(wr as u32),
            payload[..first_chunk].to_vec(),
        )?;
        if first_chunk < payload.len() {
            stream.write_mem(down.buf_addr, payload[first_chunk..].to_vec())?;
        }
        wr = (wr + payload.len()) % size;
        stream.write_mem(
            down.desc_addr.wrapping_add(12),
            (wr as u32).to_le_bytes().to_vec(),
        )?;
        Ok(serde_json::json!({
            "ok": true,
            "bytes": payload.len(),
            "echo": String::from_utf8_lossy(&payload),
        })
        .to_string())
    }
    pub fn history_summary(&self) -> String {
        let rows = self.channels.first().map_or(0, |c| c.t.len());
        let cols: Vec<&str> = self.channels.iter().map(|c| c.name.as_str()).collect();
        serde_json::json!({
            "rows": rows,
            "columns": cols,
            "start": self.start,
            "end": self.end,
        })
        .to_string()
    }
    pub fn history_slice(&self, offset: usize, limit: usize) -> String {
        let Some(first) = self.channels.first() else {
            return "[]".into();
        };
        let total = first.t.len();
        let start = offset.min(total);
        let end = (start + limit.min(500)).min(total);
        let mut out = Vec::with_capacity(end.saturating_sub(start));
        for (i, &t) in first.t.iter().enumerate().take(end).skip(start) {
            let vals: Vec<serde_json::Value> = self
                .channels
                .iter()
                .map(|c| {
                    c.y.get(i)
                        .copied()
                        .filter(|v| v.is_finite())
                        .map_or(serde_json::Value::Null, |v| serde_json::json!(v))
                })
                .collect();
            out.push(serde_json::json!({"index": i, "t": t, "values": vals}));
        }
        serde_json::Value::Array(out).to_string()
    }
    pub fn export_history_csv(&self, path: &str) -> Result<u64, String> {
        let Some(first) = self.channels.first() else {
            return Err("暂无采样历史可导出".into());
        };
        if first.t.is_empty() {
            return Err("暂无采样历史可导出".into());
        }
        let mut writer = csv::Writer::from_writer(
            std::fs::File::create_new(path).map_err(|e| format!("创建 CSV 失败: {e}"))?,
        );
        writer
            .write_record(
                ["Index", "Time"]
                    .into_iter()
                    .chain(self.channels.iter().map(|c| c.name.as_str())),
            )
            .map_err(|e| e.to_string())?;
        for (i, &t) in first.t.iter().enumerate() {
            writer
                .write_record(
                    [i.to_string(), t.to_string()]
                        .into_iter()
                        .chain(self.channels.iter().map(|c| {
                            c.y.get(i)
                                .copied()
                                .filter(|v| v.is_finite())
                                .map_or_else(String::new, |v| v.to_string())
                        })),
                )
                .map_err(|e| e.to_string())?;
        }
        writer.flush().map_err(|e| e.to_string())?;
        Ok(first.t.len() as u64)
    }
    pub fn retain_trail(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.trail_history = self.trail_history.max(seconds.clamp(0., 60.));
        }
    }
    // Preserve actual timestamps for picking, bounding work even on long recordings.
    pub fn trail_samples(&self, index: usize, from: f64, to: f64) -> Vec<f64> {
        let Some(c) = self.channel(index) else {
            return vec![];
        };
        let span = self.duration();
        if span <= 0. || !from.is_finite() || !to.is_finite() || from > to {
            return vec![];
        }
        let left = self.start + span * from;
        let right = self.start + span * to.min(1.);
        let a = c.t.partition_point(|&t| t < left);
        let b = c.t.partition_point(|&t| t <= right);
        // Archived bins retain original first/last and extrema timestamps.
        let archived = if left <= c.archive.end() {
            c.archive.vertices(left, right).0
        } else {
            Vec::new()
        };
        let len = archived.len() + b.saturating_sub(a);
        let count = len.min(241);
        (0..count)
            .map(|i| {
                let j = i * (len - 1) / (count - 1).max(1);
                let t = if j < archived.len() {
                    archived[j]
                } else {
                    c.t[a + j - archived.len()]
                };
                let f = (t - self.start) / span;
                // A round trip through the cursor must not select the preceding sample.
                if self.start + span * f < t {
                    f.next_up()
                } else {
                    f
                }
            })
            .collect()
    }
    pub fn at(&self, index: usize, fraction: f64) -> f64 {
        let Some(c) = self.channel(index) else {
            return f64::NAN;
        };
        // Negative fractions access the trail before the visible window.
        let t =
            (self.start + self.duration() * fraction.min(1.)).max(self.start - self.trail_history);
        let i = c.t.partition_point(|&time| time <= t);
        if i == 0 {
            return c.archive.before(t).unwrap_or(f64::NAN);
        }
        c.y.get(i - 1).copied().unwrap_or(f64::NAN)
    }
    pub fn rate(&self) -> f64 {
        let Some(c) = self.channels.first() else {
            return 0.;
        };
        let t = &c.t;
        if t.len() < 2 {
            return 0.;
        }
        let last = t.len() - 1;
        let first = t.partition_point(|v| *v < t[last] - 1.);
        let dt = t[last] - t[first];
        if dt > 0. {
            (last - first) as f64 / dt
        } else {
            0.
        }
    }
    pub fn into_stream(self) -> crate::stream::Stream {
        self.stream.expect("live recording required")
    }
    pub fn live(&self) -> bool {
        self.stream.is_some()
    }
    pub fn is_hardware(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.hardware)
    }
    pub fn paused(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.paused)
    }
    pub fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        let Some(stream) = self.stream.as_mut() else {
            return Err("未在实时采集中".into());
        };
        stream.set_paused(paused)
    }
    pub fn reset_target(&mut self, halt: bool) -> Result<(), String> {
        let Some(stream) = self.stream.as_mut() else {
            return Err("未连接真机探针".into());
        };
        if !stream.hardware {
            return Err("仅真机探针支持硬件复位".into());
        }
        stream.reset(halt)
    }
    pub fn read_svd_registers(&self, addrs_json: &str) -> String {
        if !self.is_hardware() {
            return crate::svd::demo_registers(self.start + self.duration());
        }
        let Some(stream) = self.stream.as_ref() else {
            return "{}".into();
        };
        let addrs: Vec<u32> = serde_json::from_str(addrs_json).unwrap_or_default();
        let mut out = serde_json::Map::new();
        let mut seen = std::collections::HashSet::new();
        for addr in addrs.into_iter().take(512) {
            if !seen.insert(addr) {
                continue;
            }
            if let Ok(bytes) = stream.read_mem(addr, 4) {
                if bytes.len() == 4 {
                    let val = u32::from_le_bytes(bytes.try_into().unwrap());
                    out.insert(addr.to_string(), serde_json::json!(val));
                }
            }
        }
        serde_json::Value::Object(out).to_string()
    }
    pub fn read_memory_page(
        &self,
        base_addr: u32,
        page_size: u32,
        unit_bytes: u32,
        prev_hex: &str,
    ) -> String {
        if !self.is_hardware() {
            return crate::memory::read_demo_memory(
                base_addr,
                page_size,
                unit_bytes,
                self.start + self.duration(),
                prev_hex,
            );
        }
        let Some(stream) = self.stream.as_ref() else {
            return serde_json::json!({"ok": false, "error": "未连接探针"}).to_string();
        };
        let size = (page_size as usize).clamp(16, 4096);
        let unit = match unit_bytes {
            2 | 4 => unit_bytes as usize,
            _ => 1,
        };
        match stream.read_mem(base_addr, size) {
            Ok(data) => {
                let prev = crate::memory::parse_hex_bytes(prev_hex);
                let rows = crate::memory::format_rows(base_addr, &data, &prev, unit);
                serde_json::json!({
                    "ok": true,
                    "base_addr": base_addr,
                    "page_size": data.len(),
                    "unit_bytes": unit,
                    "raw_hex": crate::memory::encode_hex_bytes(&data),
                    "rows": rows,
                })
                .to_string()
            }
            Err(e) => serde_json::json!({"ok": false, "error": e}).to_string(),
        }
    }
    pub fn write_variable(
        &self,
        addr: u32,
        dtype: &str,
        bit_offset: u8,
        bit_size: u8,
        value_text: &str,
    ) -> Result<(), String> {
        let Some(stream) = self.stream.as_ref() else {
            return Err("离线模式无法写入变量".into());
        };
        if !stream.hardware {
            return Err("模拟模式暂不支持写入目标内存".into());
        }
        if bit_size > 0 {
            let width = dtype_width(dtype)?;
            let mut raw = stream.read_mem(addr, width)?;
            let patched = encode_bitfield_write(&raw, bit_offset, bit_size, value_text)?;
            raw.copy_from_slice(&patched);
            return stream.write_mem(addr, raw);
        }
        let bytes = encode_scalar_write(dtype, value_text)?;
        stream.write_mem(addr, bytes)
    }
    pub fn diagnose_live_fault(
        &self,
        source: &str,
        elf_raw: &str,
        device: &str,
        scenario: &str,
        allow_halt: bool,
    ) -> String {
        if !self.is_hardware() {
            return crate::fault::diagnose_demo(source, elf_raw, device, scenario);
        }
        let Some(stream) = self.stream.as_ref() else {
            return serde_json::json!({"ok": false, "error": "未连接探针"}).to_string();
        };
        let mut scb = serde_json::Map::new();
        let read_u32 = |a: u32| -> Option<u32> {
            let b = stream.read_mem(a, 4).ok()?;
            Some(u32::from_le_bytes(b.try_into().ok()?))
        };
        let icsr = read_u32(0xE000_ED04).unwrap_or(0);
        let shcsr = read_u32(0xE000_ED24).unwrap_or(0);
        let cfsr = read_u32(0xE000_ED28).unwrap_or(0);
        let hfsr = read_u32(0xE000_ED2C).unwrap_or(0);
        let dfsr = read_u32(0xE000_ED30).unwrap_or(0);
        let mmfar = read_u32(0xE000_ED34).unwrap_or(0);
        let bfar = read_u32(0xE000_ED38).unwrap_or(0);
        let afsr = read_u32(0xE000_ED3C).unwrap_or(0);
        for (k, v) in [
            ("ICSR", icsr),
            ("SHCSR", shcsr),
            ("CFSR", cfsr),
            ("HFSR", hfsr),
            ("DFSR", dfsr),
            ("MMFAR", mmfar),
            ("BFAR", bfar),
            ("AFSR", afsr),
        ] {
            scb.insert(k.into(), serde_json::json!(v));
        }

        let mut core_regs = serde_json::Map::new();
        let mut stacked_frame = serde_json::Map::new();
        let mut stack_source = "non-invasive".to_owned();
        let mut stack_addr = None;
        let mut fpu_extended = false;
        // Extract VECTACTIVE from ICSR[8:0] even without halting
        core_regs.insert("xPSR".into(), serde_json::json!(icsr & 0x1FF));

        if allow_halt {
            let was_paused = stream.paused;
            let halted = if was_paused {
                true
            } else {
                stream.halt().is_ok()
            };
            if halted {
                if let Ok(regs) = stream.read_core_regs() {
                    for (k, v) in regs {
                        core_regs.insert(k, serde_json::json!(v));
                    }
                    let lr = core_regs.get("LR").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let msp = core_regs.get("MSP").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let psp = core_regs.get("PSP").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let exc_ret = (lr & 0xF000_0000) == 0xF000_0000;
                    let use_psp = exc_ret && (lr & 0x4) != 0;
                    fpu_extended = exc_ret && (lr & 0x10) == 0;
                    let sp = if use_psp { psp } else { msp };
                    if sp != 0 {
                        stack_source = if use_psp { "PSP".into() } else { "MSP".into() };
                        stack_addr = Some(sp);
                        if let Ok(frame) = stream.read_mem(sp, 32) {
                            if frame.len() == 32 {
                                let names = ["R0", "R1", "R2", "R3", "R12", "LR", "PC", "xPSR"];
                                for (i, name) in names.iter().enumerate() {
                                    let val = u32::from_le_bytes(
                                        frame[i * 4..i * 4 + 4].try_into().unwrap(),
                                    );
                                    stacked_frame.insert((*name).into(), serde_json::json!(val));
                                }
                            }
                        }
                    }
                }
                if !was_paused {
                    let _ = stream.resume();
                }
            }
        }

        let code_idx = (!elf_raw.trim().is_empty())
            .then(|| {
                let base = std::path::Path::new(source)
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."));
                let elf = crate::project::resolve(base, elf_raw.trim());
                let bytes = std::fs::read(&elf).ok()?;
                let file = object::File::parse(bytes.as_slice()).ok()?;
                let mut idx = crate::mcp::Code::default();
                idx.load(&file);
                Some(idx)
            })
            .flatten();

        let ctx = crate::fault::RawFaultContext {
            device: if device.trim().is_empty() {
                "STM32F407IG".into()
            } else {
                device.to_owned()
            },
            target_mode: if allow_halt {
                "真机 SWD 深度诊断".into()
            } else {
                "真机 SWD 无侵入 SCB 只读".into()
            },
            core_regs,
            scb_regs: scb,
            stacked_frame,
            stack_source,
            stack_addr,
            fpu_extended,
        };
        crate::fault::decode_context(&ctx, code_idx.as_ref()).to_string()
    }
    #[allow(dead_code)]
    pub fn poll_hardware_rtt(&self, cb_addr: u32, up_idx: usize) -> String {
        let Some(stream) = self.stream.as_ref() else {
            return serde_json::json!({"ok": false, "error": "未连接探针"}).to_string();
        };
        if !stream.hardware {
            return serde_json::json!({"ok": false, "error": "仅真机模式支持硬件 RTT 轮询"})
                .to_string();
        }
        let mut reader = |addr: u32, len: usize| stream.read_mem(addr, len);
        match crate::rtt::parse_rtt_cb(cb_addr, &mut reader, true) {
            Ok(cb) => {
                let Some(up) = cb.up_buffers.iter().find(|b| b.index == up_idx) else {
                    return serde_json::json!({"ok": false, "error": format!("未找到 Up#{up_idx}")})
                        .to_string();
                };
                let size = (up.size as usize).min(4096);
                match stream.read_mem(up.buf_addr, size) {
                    Ok(buf) => {
                        let unread = crate::rtt::read_ring_slice(
                            &buf,
                            (up.rd_off as usize).min(size.saturating_sub(1)),
                            (up.wr_off as usize).min(size.saturating_sub(1)),
                        );
                        let text = String::from_utf8_lossy(&unread).into_owned();
                        serde_json::json!({
                            "ok": true,
                            "cb_addr": format!("0x{:08X}", cb.cb_addr),
                            "channel": up.name,
                            "bytes": unread.len(),
                            "text": text,
                            "html": crate::rtt::ansi_to_html(&text),
                        })
                        .to_string()
                    }
                    Err(e) => serde_json::json!({"ok": false, "error": e}).to_string(),
                }
            }
            Err(e) => serde_json::json!({"ok": false, "error": e}).to_string(),
        }
    }
    pub fn run(&mut self, enabled: bool) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        if enabled && !stream.running && stream.error.is_empty() {
            for c in self
                .channels
                .iter_mut()
                .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
            {
                c.archive = Default::default();
                c.extrema = None;
                c.t.clear();
                c.y.clear();
            }
            if let Some(file) = &mut self.capture {
                file.offset = file.last;
            }
            self.start = 0.;
            self.end = 0.001;
        }
        stream.set_running(enabled);
    }
    pub fn pump(&mut self) -> String {
        let Some(stream) = self.stream.as_mut() else {
            return String::new();
        };
        for frame in stream.frames.try_iter().take(2048) {
            match frame {
                Ok((id, t, y)) if stream.running && id == stream.generation => {
                    if let Some(Err(e)) = self.capture.as_mut().map(|file| file.append(t, &y)) {
                        stream.set_running(false);
                        self.capture = None;
                        stream.error = format!("CSV: {e}");
                        break;
                    }
                    self.end = t.max(0.001);
                    if !self.keep_history {
                        self.start = (self.end - 10.).max(0.);
                    }
                    for m in &mut self.magnitudes {
                        m.append(t, &y);
                    }
                    for (channel, value) in self.channels.iter_mut().zip(y) {
                        channel.push(t, value);
                    }
                }
                Err(e) => {
                    stream.error = e;
                    stream.running = false;
                }
                _ => {}
            }
        }
        for c in self
            .channels
            .iter_mut()
            .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
        {
            c.trim(self.end - 10. - self.trail_history, self.keep_history);
        }
        if let Some(Err(e)) = self.capture.as_mut().map(|file| file.writer.flush()) {
            stream.set_running(false);
            stream.error = format!("CSV: {e}");
            self.capture = None;
        }
        stream.error.clone()
    }
    pub fn demo() -> Self {
        let channels = ["sin", "cos"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let t: Vec<_> = (0..=100_000).map(|j| j as f64 / 10000.).collect();
                let y = t
                    .iter()
                    .map(|x| {
                        if i == 0 {
                            (6. * x).sin() + 0.2 * (80. * x).sin()
                        } else {
                            (6. * x).cos()
                        }
                    })
                    .collect();
                Channel {
                    archive: Default::default(),
                    extrema: None,
                    name: name.into(),
                    t,
                    y,
                }
            })
            .collect();
        Self {
            magnitudes: vec![],
            keep_history: false,
            capture: None,
            trail_history: 0.,
            stream: None,
            live_plan: None,
            demo_stream: false,
            channels,
            start: 0.,
            end: 10.,
        }
    }

    pub fn read(reader: impl std::io::Read) -> Result<Self, Box<dyn std::error::Error>> {
        Self::read_project(reader, &[])
    }

    pub fn read_project(
        reader: impl std::io::Read,
        watches: &[serde_json::Value],
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut csv = csv::Reader::from_reader(reader);
        let header = csv.headers()?;
        if header.get(0) != Some("Index") || header.get(1) != Some("Time") || header.len() < 3 {
            return Err("expected Index,Time and data columns".into());
        }
        let mut channels: Vec<_> = header
            .iter()
            .skip(2)
            .map(|name| Channel {
                name: name.into(),
                ..Default::default()
            })
            .collect();
        let mut magnitudes = Magnitude::plan(&channels, watches);
        let mut values = vec![f64::NAN; channels.len()];
        let mut start = f64::INFINITY;
        let mut end = f64::NEG_INFINITY;
        for row in csv.records() {
            let row = row?;
            let t: f64 = row[1].trim().parse()?;
            if !t.is_finite() || t < end {
                return Err("invalid time sequence".into());
            }
            start = start.min(t);
            end = t;
            values.fill(f64::NAN);
            for ((c, slot), cell) in channels.iter_mut().zip(&mut values).zip(row.iter().skip(2)) {
                if cell.trim().is_empty() {
                    continue;
                }
                let value: f64 = cell.trim().parse()?;
                if !value.is_finite() {
                    return Err("non-finite value".into());
                }
                c.push(t, value);
                *slot = value;
            }
            for m in &mut magnitudes {
                m.append(t, &values);
            }
        }
        magnitudes.retain(|m| !m.data.t.is_empty());
        channels.retain(|c| !c.t.is_empty());
        if channels.is_empty() || end <= start || !(end - start).is_finite() {
            return Err("no usable time range".into());
        }
        Ok(Self {
            magnitudes,
            keep_history: false,
            capture: None,
            trail_history: 0.,
            stream: None,
            live_plan: None,
            demo_stream: false,
            channels,
            start,
            end,
        })
    }

    pub fn archive_end(&self) -> f64 {
        self.channels.first().map_or(0., |c| c.archive.end())
    }
    pub fn start_time(&self) -> f64 {
        self.start
    }
    pub fn duration(&self) -> f64 {
        self.end - self.start
    }

    pub fn names(&self) -> Vec<String> {
        self.channels.iter().map(|c| c.name.clone()).collect()
    }

    fn window(&self, zoom: f64, pan: f64) -> (f64, f64) {
        let total = self.end - self.start;
        let span = total / zoom.clamp(1., 1024.);
        (self.start + (total - span) * pan.clamp(0., 1.), span)
    }

    pub fn bounds(&self, channel: usize, zoom: f64, pan: f64, global: bool) -> Vec<f64> {
        let Some(c) = self.channel(channel) else {
            return vec![];
        };
        if global {
            if let Some((lo, hi)) = c.extrema {
                return vec![lo, hi];
            }
        }
        let (left, span) = self.window(if global { 1. } else { zoom }, pan);
        let a = c.t.partition_point(|&t| t < left);
        let b = c.t.partition_point(|&t| t <= left + span);
        let values = c
            .archive
            .range(left, left + span)
            .iter()
            .flat_map(|bin| [bin.first, bin.low, bin.high, bin.last])
            .filter(|p| p.0 >= left && p.0 <= left + span)
            .map(|p| p.1);
        let (lo, hi) = c.y[a..b]
            .iter()
            .copied()
            .chain(values)
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        if lo <= hi {
            vec![lo, hi]
        } else {
            vec![]
        }
    }

    pub fn points(&self, channel: usize, width: usize, zoom: f64, pan: f64) -> Vec<Point> {
        self.scaled_points(channel, width, zoom, pan, &[])
    }
    pub fn scaled_points(
        &self,
        channel: usize,
        width: usize,
        zoom: f64,
        pan: f64,
        axis: &[f64],
    ) -> Vec<Point> {
        let Some(c) = self.channel(channel) else {
            return vec![];
        };
        if width == 0 {
            return vec![];
        }
        let (left, span) = self.window(zoom, pan);
        let a = c.t.partition_point(|&t| t < left);
        let b = c.t.partition_point(|&t| t <= left + span);
        let (mut times, mut values) = c.archive.vertices(left, left + span);
        let (t, y) = if times.is_empty() {
            (&c.t[a..b], &c.y[a..b])
        } else {
            times.extend_from_slice(&c.t[a..b]);
            values.extend_from_slice(&c.y[a..b]);
            (&times[..], &values[..])
        };
        if t.is_empty() {
            return vec![];
        }
        let reduced;
        let (t, y) = if t.len() > width {
            reduced = envelope::reduce(t, y, y, y, (left, span, width), true);
            (reduced.0.as_slice(), reduced.1.as_slice())
        } else {
            (t, y)
        };
        let low = y.iter().copied().fold(f64::INFINITY, f64::min);
        let high = y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        t.iter()
            .zip(y)
            .map(|(&time, &value)| Point {
                x: ((time - left) / span) as f32,
                y: if axis.len() >= 2 && axis[1] > axis[0] {
                    let v = if let [_, _, min, max] = axis {
                        let delta = max - min;
                        if delta.is_finite() && delta > 1e-12 {
                            (value - min) / delta
                        } else {
                            0.5
                        }
                    } else {
                        value
                    };
                    ((axis[1] - v) / (axis[1] - axis[0])).clamp(-1e4, 1e4) as f32
                } else if high > low {
                    (0.94 - 0.88 * (value - low) / (high - low)) as f32
                } else {
                    0.5
                },
            })
            .collect()
    }

    pub fn cursor(&self, channel: usize, zoom: f64, pan: f64, fraction: f64) -> String {
        let Some(c) = self.channel(channel) else {
            return String::new();
        };
        let (left, span) = self.window(zoom, pan);
        let target = left + span * fraction.clamp(0., 1.);
        let i = c.t.partition_point(|&t| t < target);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter(|&j| j < c.t.len() && c.t[j] >= left && c.t[j] <= left + span)
            .min_by(|&a, &b| (c.t[a] - target).abs().total_cmp(&(c.t[b] - target).abs()))
            .map(|j| format!("{:.6} s   ·   {}", c.t[j], c.y[j]))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_channels_share_time() {
        let r = Recording::read(&b"Index,Time,A,\"B,C\"\n0,0,5,\n1,1,-1,\n2,2,,7"[..]).unwrap();
        assert_eq!(r.names(), ["A", "B,C"]);
        assert_eq!(r.points(1, 10, 1., 0.)[0].x, 1.);
        assert!(r.cursor(1, 2., 0., 0.).is_empty());
        assert!(r.cursor(0, 1., 0., 0.45).ends_with("-1"));
        assert_eq!(r.points(0, 1, 1., 0.).len(), 2);
    }
    #[test]
    fn dense_view_keeps_peaks_and_bounds_vertex_count() {
        let r = Recording::demo();
        let samples = r.points(0, 960, 1., 0.);
        assert!(samples.len() <= 1920);
        assert!(samples.windows(2).all(|p| p[0].x <= p[1].x));
        assert!(samples.iter().any(|p| p.y < 0.061));
        assert!(samples.iter().any(|p| p.y > 0.939));
        assert!(r.points(2, 10, 1., 0.).is_empty());
        assert!(r.cursor(1, 4., 1., 1.).starts_with("10.000000"));
    }

    #[test]
    fn corrupt_exports() {
        for csv in [
            "Index,Time,A\n1,2,3\n2,1,2",
            "Index,Time,A\n0,0,NaN\n1,1,0",
            "Index,Time,A\n0,0,\n1,1,",
        ] {
            assert!(Recording::read(csv.as_bytes()).is_err());
        }
    }
}

#[cfg(test)]
mod streaming_tests {
    use super::*;
    use crate::stream::Stream;
    use std::time::{Duration, Instant};

    fn wait_for(r: &mut Recording, ready: impl Fn(&Recording) -> bool) {
        let start = Instant::now();
        while !ready(r) {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(2));
            r.pump();
        }
    }

    #[test]
    fn capture_restart_and_finish_leave_stream_running() {
        let dir = std::env::temp_dir().join(format!("ld-capture-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("录制 1.csv");
        let path = path.to_str().unwrap();
        assert!(Recording::demo().record(path).is_err());
        let mut r = Recording::streaming(vec!["clock".into()], Stream::spawn(|t| Ok(vec![t])));
        r.record(path).unwrap();
        assert!(r.record(dir.join("other.csv").to_str().unwrap()).is_err());
        assert!(!dir.join("other.csv").exists());
        wait_for(&mut r, |r| r.capture_rows() >= 5);
        let before = r.capture_rows();
        r.run(false);
        r.run(true);
        wait_for(&mut r, |r| r.capture_rows() >= before + 5);
        let total = r.capture_rows();
        r.end_capture().unwrap();
        assert!(r.capture_path().is_empty());
        let data = std::fs::read(path).unwrap();
        let replay = Recording::read(data.as_slice()).unwrap();
        assert_eq!(replay.channels[0].t.len() as u64, total);
        assert!(r.record(path).is_err());
        let t = r.end;
        wait_for(&mut r, |r| r.end > t);
        assert_eq!(std::fs::read(path).unwrap(), data);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn live_magnitude_tracks_frames_and_resets_with_raw_history() {
        let mut r = Recording::streaming(
            vec!["v[0]".into(), "v[1]".into()],
            Stream::spawn(|_| Ok(vec![-3., 4.])),
        );
        r.bind_arrays(&[serde_json::json!({"name":"v","count":2})]);
        wait_for(&mut r, |r| r.end > 0.01);
        assert_eq!(r.at(2, 1.), 5.);
        assert_eq!(r.channel(2).unwrap().t, r.channels[0].t);
        assert_eq!(r.at(0, 1.), -3.);
        r.run(false);
        r.run(true);
        assert!(r.bounds(2, 1., 0., true).is_empty());
        assert!(r.at(2, 1.).is_nan());
        r.run(false);
    }

    #[test]
    fn restart_discards_queued_frames_and_stop_freezes() {
        let mut r = Recording::streaming(vec!["clock".into()], Stream::spawn(|t| Ok(vec![t])));
        wait_for(&mut r, |r| r.end > 0.02);
        r.run(false);
        let end = r.end;
        std::thread::sleep(Duration::from_millis(10));
        r.pump();
        assert_eq!(r.end, end);
        for i in 1..=2048 {
            r.channels[0].push(end + i as f64, i as f64);
        }
        r.channels[0].trim(end + 1500., true);
        assert!(r.archive_end() > 0.);
        r.run(true);
        assert_eq!(r.archive_end(), 0.);
        assert!(r.channels[0].t.is_empty());
        wait_for(&mut r, |r| r.channels[0].t.len() > 2);
        assert!(r.channels[0].t[0] < end);
        r.run(false);
    }

    #[test]
    fn failure_is_terminal_and_visible() {
        let mut r =
            Recording::streaming(vec!["a".into()], Stream::spawn(|_| Err("offline".into())));
        wait_for(&mut r, |r| !r.stream.as_ref().unwrap().running);
        assert_eq!(r.pump(), "offline");
        r.run(true);
        assert!(!r.stream.unwrap().running);
    }
}

#[test]
fn rate_uses_only_the_recent_window() {
    let mut r = Recording::demo();
    r.channels[0].t = vec![0., 1., 2., 2.25, 2.5, 2.75, 3.];
    assert_eq!(r.rate(), 4.);
    r.channels[0].t = vec![1., 1.];
    assert_eq!(r.rate(), 0.);
}

#[test]
fn synchronized_workspace_uses_latest_sample_at_or_before_cursor() {
    let mut r = Recording::demo();
    for (i, c) in r.channels.iter_mut().enumerate() {
        c.t = vec![0., 1., 3., 10.];
        c.y = vec![0., 1. + i as f64, 3., 10.];
    }
    assert_eq!(r.at(0, 0.2), 1.);
    assert_eq!(r.at(1, 0.2), 2.);
    assert_eq!(r.at(0, 0.3), 3.);
    assert_eq!(r.at(0, 1.), 10.);
    assert!(r.at(9, 1.).is_nan());
}

#[test]
fn trail_samples_use_original_times_and_keep_endpoints() {
    let mut r = Recording::demo();
    r.start = 10.;
    r.end = 20.;
    r.channels[0].t = vec![10., 10.1, 11.4, 13., 20.];
    r.channels[0].y = vec![0., 1., 2., 3., 4.];
    let samples = r.trail_samples(0, 0.005, 0.3);
    assert_eq!(
        samples.iter().map(|&f| r.at(0, f)).collect::<Vec<_>>(),
        vec![1., 2., 3.]
    );
    assert!(r.trail_samples(0, 0.4, 0.5).is_empty());
    r.channels[0].t = (0..=1000).map(|i| 10. + i as f64 / 100.).collect();
    let points = r.trail_samples(0, 0., 1.);
    assert_eq!(points.len(), 241);
    assert_eq!((points[0], points[240]), (0., 1.));
}

#[test]
fn trail_crosses_archive_boundary_without_future_values() {
    let mut r = Recording::demo();
    r.end = 2.;
    let c = &mut r.channels[0];
    c.t = (0..=2000).map(|i| i as f64 / 1000.).collect();
    c.y = c.t.clone();
    c.trim(1.2, true);
    let points = r.trail_samples(0, 0.58, 0.62);
    assert!(points.len() > 40);
    assert!(points[0] < 0.6 && points.last().unwrap() > &0.6);
    for f in points {
        assert!((0.58..=0.62).contains(&f));
        assert!((r.at(0, f) - 2. * f).abs() < 1e-10);
    }
    assert!(r.trail_samples(0, 0.7, 0.7).len() <= 1);
}

#[test]
fn trail_precedes_viewport_without_extending_plot() {
    let mut r = Recording::demo();
    r.start = 8.;
    r.channels[0].t = vec![0., 4., 8., 10.];
    r.channels[0].y = vec![0., 4., 8., 10.];
    assert_eq!(r.at(0, -2.), 8.);
    r.retain_trail(4.);
    assert_eq!(r.at(0, -2.), 4.);
    assert_eq!(r.at(0, -4.), 4.);
    assert_eq!(r.points(0, 100, 1., 0.).len(), 2);
}

#[test]
fn sparse_replay_does_not_show_future_samples() {
    let data = Recording::read(&b"Index,Time,x,q[0]\n0,1,2,\n1,2,,4\n2,3,3,5\n"[..]).unwrap();
    assert!(data.at(1, 0.).is_nan());
    assert_eq!(data.at(0, 0.5), 2.);
    assert_eq!(data.at(1, 0.5), 4.);
}

#[test]
fn pane_axis_preserves_amplitude_and_global_extremes() {
    let r = Recording::read(&b"Index,Time,a,b\n0,0,-100,0\n1,1,0,0\n2,2,2,20\n"[..]).unwrap();
    assert_eq!(r.bounds(0, 2., 1., false), [0., 2.]);
    assert_eq!(r.bounds(0, 2., 1., true), [-100., 2.]);
    let last = |i, axis: &[f64]| r.scaled_points(i, 100, 2., 1., axis).last().unwrap().y;
    assert_eq!(last(0, &[0., 20.]), 0.9);
    assert_eq!(last(1, &[0., 20.]), 0.);
    assert_eq!(last(0, &[0., 1., 0., 2.]), 0.);
    assert_eq!(last(0, &[0., 1., 2., 2.]), 0.5);
    assert!(last(1, &[0., 10.]) < 0.);
}

#[test]
fn array_magnitudes_keep_raw_columns_and_row_alignment() {
    let watch = serde_json::json!([{"name":"v","count":2},{"name":"s[0]","count":1}]);
    let csv =
        "Index,Time,[模拟] v[1],s[0],[模拟] v[0]\n0,0,4,-7,3\n1,1,12,2,\n2,1,,3,5\n3,2,12,1,5\n";
    let r = Recording::read_project(csv.as_bytes(), watch.as_array().unwrap()).unwrap();
    assert_eq!(r.names(), ["[模拟] v[1]", "s[0]", "[模拟] v[0]"]);
    assert_eq!(r.magnitude_names(), ["v"]);
    assert_eq!(r.at(1, 0.), -7.);
    assert_eq!(r.at(3, 0.), 5.);
    assert_eq!(r.at(3, 0.5), 5.);
    assert_eq!(r.at(3, 1.), 13.);
    assert_eq!(r.bounds(3, 1., 0., true), [5., 13.]);
    assert_eq!(r.points(3, 200, 1., 0.).len(), 2);
}

#[test]
fn incomplete_arrays_do_not_produce_magnitudes() {
    let w = serde_json::json!([{"name":"v","count":3}]);
    let r = Recording::read_project(
        &b"Index,Time,v[0],v[2]\n0,0,1,2\n1,1,2,3\n"[..],
        w.as_array().unwrap(),
    )
    .unwrap();
    assert!(r.magnitude_names().is_empty());
}

impl Recording {
    pub fn replay_warning(&self, watches: &[serde_json::Value]) -> Result<String, String> {
        let mut names = std::collections::HashSet::new();
        for channel in &self.channels {
            let name = channel
                .name
                .strip_prefix("[模拟] ")
                .unwrap_or(&channel.name);
            if name.trim().is_empty() || !names.insert(name) {
                return Err(format!("CSV 通道名称为空或重复，无法唯一绑定 · {name}"));
            }
        }
        let mut missing = Vec::new();
        for watch in watches {
            let Some(name) = watch["name"].as_str() else {
                continue;
            };
            let count = watch["count"].as_u64().unwrap_or(1);
            let complete = match count {
                1 => names.contains(name),
                n if n > 1 && n <= names.len() as u64 => {
                    (0..n).all(|i| names.contains(format!("{name}[{i}]").as_str()))
                }
                _ => false,
            };
            if !complete {
                missing.push(name);
            }
        }
        if missing.is_empty() {
            Ok(String::new())
        } else {
            Ok(format!(
                "CSV 缺少或未完整包含 {} 个监视项 · {}",
                missing.len(),
                missing.join("、")
            ))
        }
    }
}

fn dtype_width(dtype: &str) -> Result<usize, String> {
    match dtype {
        "u8" | "i8" => Ok(1),
        "u16" | "i16" => Ok(2),
        "u32" | "i32" | "f32" => Ok(4),
        "u64" | "i64" | "f64" => Ok(8),
        _ => Err(format!("不支持的写入类型: {dtype}")),
    }
}

fn parse_int_literal(text: &str) -> Result<i128, String> {
    let s = text.trim().replace('_', "");
    if s.is_empty() {
        return Err("请输入数值".into());
    }
    let (neg, body) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = s.strip_prefix('+') {
        (false, rest)
    } else {
        (false, s.as_str())
    };
    let mag = if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        u128::from_str_radix(hex, 16).map_err(|_| format!("无效十六进制: {text}"))? as i128
    } else if let Some(bin) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
        u128::from_str_radix(bin, 2).map_err(|_| format!("无效二进制: {text}"))? as i128
    } else {
        body.parse::<i128>()
            .map_err(|_| format!("无效整数: {text}"))?
    };
    Ok(if neg { -mag } else { mag })
}

pub(crate) fn encode_scalar_write(dtype: &str, value_text: &str) -> Result<Vec<u8>, String> {
    match dtype {
        "f32" => {
            let v: f32 = value_text
                .trim()
                .parse()
                .map_err(|_| format!("无效浮点值: {value_text}"))?;
            if !v.is_finite() {
                return Err("拒绝写入 NaN/Inf".into());
            }
            Ok(v.to_le_bytes().to_vec())
        }
        "f64" => {
            let v: f64 = value_text
                .trim()
                .parse()
                .map_err(|_| format!("无效浮点值: {value_text}"))?;
            if !v.is_finite() {
                return Err("拒绝写入 NaN/Inf".into());
            }
            Ok(v.to_le_bytes().to_vec())
        }
        "u8" => Ok((u8::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 u8 范围 (0..255)")?)
        .to_le_bytes()
        .to_vec()),
        "i8" => Ok((i8::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 i8 范围 (-128..127)")?)
        .to_le_bytes()
        .to_vec()),
        "u16" => Ok((u16::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 u16 范围")?)
        .to_le_bytes()
        .to_vec()),
        "i16" => Ok((i16::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 i16 范围")?)
        .to_le_bytes()
        .to_vec()),
        "u32" => Ok((u32::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 u32 范围")?)
        .to_le_bytes()
        .to_vec()),
        "i32" => Ok((i32::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 i32 范围")?)
        .to_le_bytes()
        .to_vec()),
        "u64" => Ok((u64::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 u64 范围")?)
        .to_le_bytes()
        .to_vec()),
        "i64" => Ok((i64::try_from(parse_int_literal(value_text)?)
            .map_err(|_| "超出 i64 范围")?)
        .to_le_bytes()
        .to_vec()),
        _ => Err(format!("不支持的写入类型: {dtype}")),
    }
}

pub(crate) fn encode_bitfield_write(
    existing: &[u8],
    bit_offset: u8,
    bit_size: u8,
    value_text: &str,
) -> Result<Vec<u8>, String> {
    if bit_size == 0 || (bit_offset as usize + bit_size as usize) > existing.len() * 8 {
        return Err("位域偏移或宽度越界".into());
    }
    let val = parse_int_literal(value_text)?;
    let mut word = 0u64;
    for (i, &b) in existing.iter().enumerate() {
        word |= (b as u64) << (i * 8);
    }
    let mask = if bit_size >= 64 {
        u64::MAX
    } else {
        (1u64 << bit_size) - 1
    };
    let shifted = ((val as u64) & mask) << bit_offset;
    let updated = (word & !(mask << bit_offset)) | shifted;
    Ok(updated.to_le_bytes()[..existing.len()].to_vec())
}

#[test]
fn in_place_connect_hot_swaps_watches_and_exports_history() {
    let mut rec = Recording::default();
    let empty = serde_json::json!({
        "profile": {"target": {"device": "STM32F407IG"}, "watch": []},
        "symbols": [
            {"name": "a", "addr": "0x20000000", "size": 4, "dtype": "u32"},
            {"name": "b", "addr": "0x20000004", "size": 4, "dtype": "f32"}
        ]
    });
    // Connect with 0 watches first (Python workflow)
    let ch0 = rec
        .connect_in_place("demo", &empty.to_string(), 4000, 1.0, true, true)
        .unwrap();
    assert!(ch0.is_empty());
    assert!(rec.live());

    // Dynamically add 2 watches while connected without reconnecting
    let two = serde_json::json!({
        "profile": {
            "target": {"device": "STM32F407IG"},
            "watch": [
                {"name": "a", "addr": "0x20000000", "size": 4, "dtype": "u32", "count": 1},
                {"name": "b", "addr": "0x20000004", "size": 4, "dtype": "f32", "count": 1}
            ]
        },
        "symbols": [
            {"name": "a", "addr": "0x20000000", "size": 4, "dtype": "u32"},
            {"name": "b", "addr": "0x20000004", "size": 4, "dtype": "f32"}
        ]
    });
    let ch2 = rec.update_live_watches(&two.to_string()).unwrap();
    assert_eq!(ch2, vec!["[模拟] a", "[模拟] b"]);
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(rec.pump().is_empty());
    let summary: serde_json::Value = serde_json::from_str(&rec.history_summary()).unwrap();
    assert!(summary["rows"].as_u64().unwrap() >= 5, "summary={summary}");
    let slice: serde_json::Value = serde_json::from_str(&rec.history_slice(0, 3)).unwrap();
    assert_eq!(slice.as_array().unwrap().len(), 3);

    let out_csv = std::env::temp_dir().join(format!("ld_inplace_{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&out_csv);
    let exported = rec.export_history_csv(out_csv.to_str().unwrap()).unwrap();
    assert!(exported >= 5);
    let _ = std::fs::remove_file(&out_csv);

    rec.clear_samples();
    let cleared: serde_json::Value = serde_json::from_str(&rec.history_summary()).unwrap();
    assert_eq!(cleared["rows"], 0);
    rec.disconnect_in_place();
    assert!(!rec.live());
    assert!(rec.names().is_empty());

    // Reconnect in idle state (auto_run=false), start run(true), hot-swap watch preserving monotonic clock,
    // pause -> stop -> re-run -> disconnect cleanly.
    let ch_re = rec
        .connect_in_place("demo", &two.to_string(), 4000, 1.0, true, false)
        .unwrap();
    assert_eq!(ch_re, vec!["[模拟] a", "[模拟] b"]);
    std::thread::sleep(std::time::Duration::from_millis(25));
    assert!(rec.pump().is_empty());
    let idle_sum: serde_json::Value = serde_json::from_str(&rec.history_summary()).unwrap();
    assert_eq!(idle_sum["rows"], 0, "auto_run=false must stay idle before run(true)");

    rec.run(true);
    std::thread::sleep(std::time::Duration::from_millis(35));
    assert!(rec.pump().is_empty());
    let t_before = rec.start_time() + rec.duration();
    assert!(t_before > 0.005);

    // Hot-swap back to 1 channel while running: timestamps on kept channel must stay strictly monotonic!
    let one = serde_json::json!({
        "profile": {
            "target": {"device": "STM32F407IG"},
            "watch": [
                {"name": "a", "addr": "0x20000000", "size": 4, "dtype": "u32", "count": 1}
            ]
        },
        "symbols": [
            {"name": "a", "addr": "0x20000000", "size": 4, "dtype": "u32"}
        ]
    });
    let ch1 = rec.update_live_watches(&one.to_string()).unwrap();
    assert_eq!(ch1, vec!["[模拟] a"]);
    std::thread::sleep(std::time::Duration::from_millis(35));
    assert!(rec.pump().is_empty());
    let ts = &rec.channels[0].t;
    assert!(ts.len() >= 10);
    assert!(
        ts.windows(2).all(|w| w[1] >= w[0]),
        "timestamps must remain monotonic after hot-swapping watches while running"
    );

    // Pause -> Stop -> Re-run must unpause and collect fresh samples from t=0
    rec.set_paused(true).unwrap();
    assert!(rec.paused());
    rec.run(false);
    assert!(!rec.paused());
    rec.run(true);
    std::thread::sleep(std::time::Duration::from_millis(35));
    assert!(rec.pump().is_empty());
    assert!(rec.channels[0].t.len() >= 5);
    rec.disconnect_in_place();
    assert!(!rec.live());
}

#[test]
fn write_encoders_handle_scalars_and_bitfields() {
    assert_eq!(encode_scalar_write("u32", "0x12345678").unwrap(), [0x78, 0x56, 0x34, 0x12]);
    assert_eq!(encode_scalar_write("i16", "-5").unwrap(), (-5i16).to_le_bytes());
    assert_eq!(encode_scalar_write("f32", "1.5").unwrap(), 1.5f32.to_le_bytes());
    assert!(encode_scalar_write("f32", "NaN").is_err());
    assert!(encode_scalar_write("u8", "300").is_err());
    // Bitfield RMW: bits [4..8) inside 0xAB -> replace nibble 0xA with 0x5 -> 0x5B
    assert_eq!(encode_bitfield_write(&[0xAB], 4, 4, "0b0101").unwrap(), vec![0x5B]);
}

#[test]
fn replay_binding_rejects_collisions_and_reports_partial_arrays() {
    let watches = serde_json::json!([{"name":"v","count":2},{"name":"s"}]);
    let w = watches.as_array().unwrap();
    let check = |csv: &str| Recording::read(csv.as_bytes()).unwrap().replay_warning(w);
    assert!(check("Index,Time,s,[模拟] s\n0,0,1,2\n1,1,3,4\n").is_err());
    assert!(check("Index,Time,s,v[0],v[1]\n0,0,1,2,\n1,1,3,4,\n")
        .unwrap()
        .ends_with("· v"));
    assert_eq!(
        check("Index,Time,s,v[0],[模拟] v[1]\n0,0,1,2,3\n1,1,3,4,5\n").unwrap(),
        ""
    );
}
