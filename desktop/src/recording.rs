mod archive;
pub(crate) mod fit;
mod interval;
mod inspection;
mod mipmap;
mod quality;
mod frequency;
mod timing;
mod lab;
pub use lab::LabJob;
mod response;
mod scope;
mod blackbox;
mod shadow;
impl Recording {
    pub fn operations(&self, limit: u32) -> String {
        crate::audit::recent(limit as usize).to_string()
    }
}
mod tuning;
pub(crate) mod spectrum;
mod xy;
use crate::ffi::Point;

#[derive(Default)]
struct Channel {
    archive: archive::Archive,
    extrema: Option<(f64, f64)>,
    name: String,
    /// When true, timestamps live in `Recording::shared_t[t_offset..t_offset + y.len()]`.
    synced: bool,
    t_offset: usize,
    t_own: Vec<f64>,
    y: Vec<f64>,
    mip: mipmap::MipMap,
}

#[inline]
fn aligned_heads(global_start: usize) -> (usize, usize) {
    let h1 = (mipmap::MIP_STRIDE - (global_start % mipmap::MIP_STRIDE)) % mipmap::MIP_STRIDE;
    let h2 = (mipmap::MIP2_STRIDE - (global_start % mipmap::MIP2_STRIDE)) % mipmap::MIP2_STRIDE;
    (h1, h2)
}

impl Channel {
    fn new_synced(name: String, t_offset: usize, shared_origin: usize) -> Self {
        let (h1, h2) = aligned_heads(shared_origin + t_offset);
        Self {
            archive: Default::default(),
            extrema: None,
            name,
            synced: true,
            t_offset,
            t_own: Vec::new(),
            y: Vec::new(),
            mip: mipmap::MipMap::with_heads(h1, h2),
        }
    }

    #[inline]
    fn times<'a>(&'a self, shared_t: &'a [f64]) -> &'a [f64] {
        if self.synced {
            let end = self.t_offset + self.y.len();
            debug_assert!(end <= shared_t.len());
            &shared_t[self.t_offset..end]
        } else {
            &self.t_own
        }
    }

    #[inline]
    fn push_synced(&mut self, value: f64) {
        debug_assert!(self.synced);
        if value.is_finite() {
            let (lo, hi) = self.extrema.unwrap_or((value, value));
            self.extrema = Some((lo.min(value), hi.max(value)));
        }
        self.y.push(value);
        self.mip.on_push(&self.y);
    }

    #[inline]
    fn push_owned(&mut self, t: f64, value: f64) {
        debug_assert!(!self.synced);
        if value.is_finite() {
            let (lo, hi) = self.extrema.unwrap_or((value, value));
            self.extrema = Some((lo.min(value), hi.max(value)));
        }
        self.t_own.push(t);
        self.y.push(value);
        self.mip.on_push(&self.y);
    }

    fn detach_times(&mut self, shared_t: &[f64]) {
        if self.synced {
            let end = self.t_offset + self.y.len();
            self.t_own.clear();
            self.t_own.extend_from_slice(&shared_t[self.t_offset..end]);
            self.synced = false;
            self.t_offset = 0;
        }
    }

    #[inline]
    fn push_at(
        &mut self,
        t: f64,
        value: f64,
        shared_t: &[f64],
        shared_origin: usize,
        shared_idx: usize,
    ) {
        if self.synced {
            if self.y.is_empty() {
                self.t_offset = shared_idx;
                let (h1, h2) = aligned_heads(shared_origin + shared_idx);
                self.mip.clear_with_heads(h1, h2);
                self.push_synced(value);
                return;
            }
            if self.t_offset + self.y.len() == shared_idx {
                self.push_synced(value);
                return;
            }
            self.detach_times(shared_t);
        }
        self.push_owned(t, value);
    }

    fn clear_data(&mut self) {
        self.archive = Default::default();
        self.extrema = None;
        self.t_own.clear();
        self.t_offset = 0;
        self.synced = true;
        self.y.clear();
        self.mip.clear_with_heads(0, 0);
    }

    #[cfg(test)]
    fn set_owned_samples(&mut self, t: Vec<f64>, y: Vec<f64>) {
        self.synced = false;
        self.t_offset = 0;
        self.t_own = t;
        self.y = y;
        self.extrema = None;
        for &v in &self.y {
            if v.is_finite() {
                let (lo, hi) = self.extrema.unwrap_or((v, v));
                self.extrema = Some((lo.min(v), hi.max(v)));
            }
        }
        self.mip.rebuild(0, 0, &self.y);
    }
}

struct Magnitude {
    indices: Vec<usize>,
    data: Channel,
}

impl Magnitude {
    fn plan(
        channels: &[Channel],
        watches: &[serde_json::Value],
        shared_len: usize,
        shared_origin: usize,
    ) -> Vec<Self> {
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
                    data: Channel::new_synced(name.to_owned(), shared_len, shared_origin),
                })
            })
            .collect()
    }
    // Never combine samples from different rows, even with duplicate timestamps.
    fn append(
        &mut self,
        t: f64,
        shared_t: &[f64],
        shared_origin: usize,
        shared_idx: usize,
        row: &[f64],
    ) {
        let mut norm = 0_f64;
        for &i in &self.indices {
            let Some(&v) = row.get(i) else { return };
            if !v.is_finite() {
                return;
            }
            norm = norm.hypot(v);
        }
        if norm.is_finite() {
            self.data
                .push_at(t, norm, shared_t, shared_origin, shared_idx);
        }
    }
}
type HexCacheMap =
    std::collections::HashMap<(u32, u32), (std::time::Instant, bool, String)>;

/// Soft RAM safety ceiling for uncompressed lossless history (1.5 GiB).
/// Even at 2000 Hz × 10 channels (88 B/row), this holds > 2.3 hours completely losslessly
/// before automatically falling back to archiving the oldest prefix.
const MAX_LOSSLESS_RAW_BYTES: usize = 1536 * 1024 * 1024;

#[derive(Default)]
pub struct Recording {
    pub(crate) cache: crate::sessions::Cache,
    inspection: inspection::Session,
    tuning: tuning::Session,
    quality: quality::Quality,
    rtt: crate::rtt::Session,
    // [probe plan][AI][RTT]. Only the first range may consume shared_t.
    ai_count: usize,
    ai_epoch: Option<(std::time::Instant, f64)>,
    rtt_count: usize,
    rtt_last: Option<f64>,
    pub keep_history: bool,
    pub archive_compress: bool,
    pub exact_cache_secs: f64,
    scope: scope::Scope,
    blackbox: blackbox::Session,
    breaks: std::collections::VecDeque<(f64, u64)>,
    magnitudes: Vec<Magnitude>,
    capture: Option<Capture>,
    trail_history: f64,
    stream: Option<crate::stream::Stream>,
    releasing: Option<crate::stream::Release>,
    live_plan_slot: Option<std::sync::Arc<crate::jlink::PlanSlot>>,
    prefer_hss: bool,
    swd_block_count: u32,
    hex_cache: std::sync::Arc<std::sync::Mutex<HexCacheMap>>,
    demo_stream: bool,
    shared_t: Vec<f64>,
    shared_t_origin: usize,
    shared_mip_t1: Vec<f64>,
    shared_mip_first_block: usize,
    shared_mip2_t1: Vec<f64>,
    shared_mip2_first_block: usize,
    channels: Vec<Channel>,
    start: f64,
    end: f64,
}

fn csv_num(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return String::new();
    }
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() < 10f64.powi(-(precision.min(9) as i32)) {
        let s = format!("{:.*e}", precision - 1, v);
        let (mantissa, exponent) = s.split_once('e').unwrap();
        return format!(
            "{}e{exponent}",
            mantissa.trim_end_matches('0').trim_end_matches('.')
        );
    }
    format!("{v:.precision$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

struct Capture {
    raw_names: Vec<String>,
    indices: Vec<Option<usize>>,
    math_count: usize,
    path: String,
    writer: csv::Writer<std::fs::File>,
    rows: u64,
    skipped: u64,
    offset: f64,
    last: f64,
}

impl Capture {
    fn append(&mut self, t: f64, values: &[f64], math: &[f64]) -> csv::Result<()> {
        self.last = self.offset + t;
        self.writer.write_record(
            [
                (self.rows + self.skipped).to_string(),
                self.last.to_string(),
            ]
            .into_iter()
            .chain(
                self.indices
                    .iter()
                    .map(|index| {
                        index
                            .and_then(|i| values.get(i))
                            .copied()
                            .unwrap_or(f64::NAN)
                    })
                    .chain((0..self.math_count).map(|i| math.get(i).copied().unwrap_or(f64::NAN)))
                    .map(|v| {
                        if v.is_finite() {
                            v.to_string()
                        } else {
                            String::new()
                        }
                    }),
            ),
        )?;
        self.rows += 1;
        Ok(())
    }
}

fn svd_write_bytes(addr: u32, value: u32, bits: u32) -> Result<Vec<u8>, String> {
    if !matches!(bits, 8 | 16 | 32) {
        return Err(format!("不支持 {bits} 位寄存器写入"));
    }
    let width = bits / 8;
    if !addr.is_multiple_of(width) || addr.checked_add(width - 1).is_none() {
        return Err("寄存器地址未对齐或越界".into());
    }
    if u64::from(value) >= 1_u64 << bits {
        return Err("写入值超过寄存器位宽".into());
    }
    Ok(value.to_le_bytes()[..width as usize].to_vec())
}

impl Recording {
    #[inline]
    fn push_shared_t(&mut self, t: f64) -> usize {
        let idx = self.shared_t.len();
        self.shared_t.push(t);
        let g_end = self.shared_t_origin + self.shared_t.len();
        if g_end.is_multiple_of(mipmap::MIP_STRIDE) {
            let block_id = g_end / mipmap::MIP_STRIDE - 1;
            if block_id >= self.shared_mip_first_block {
                self.shared_mip_t1.push(t);
            }
            if g_end.is_multiple_of(mipmap::MIP2_STRIDE) {
                let block2_id = g_end / mipmap::MIP2_STRIDE - 1;
                if block2_id >= self.shared_mip2_first_block {
                    self.shared_mip2_t1.push(t);
                }
            }
        }
        idx
    }

    fn reset_shared_t(&mut self) {
        self.shared_t.clear();
        self.shared_t_origin = 0;
        self.shared_mip_t1.clear();
        self.shared_mip_first_block = 0;
        self.shared_mip2_t1.clear();
        self.shared_mip2_first_block = 0;
    }

    fn compact_shared_t(&mut self) {
        let min_offset = self
            .channels
            .iter()
            .chain(self.scope.columns.iter())
            .chain(self.magnitudes.iter().map(|m| &m.data))
            .filter(|c| c.synced && !c.y.is_empty())
            .map(|c| c.t_offset)
            .min();
        let Some(drop_n) = min_offset else {
            self.reset_shared_t();
            for c in self
                .channels
                .iter_mut()
                .chain(self.scope.columns.iter_mut())
                .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
            {
                if c.synced {
                    c.t_offset = 0;
                    c.mip.clear_with_heads(0, 0);
                }
            }
            return;
        };
        if drop_n == 0 {
            return;
        }
        let drop_n = drop_n.min(self.shared_t.len());
        self.shared_t.drain(..drop_n);
        self.shared_t_origin += drop_n;
        let new_first = self.shared_t_origin.div_ceil(mipmap::MIP_STRIDE);
        let drop_blocks = new_first.saturating_sub(self.shared_mip_first_block);
        let drain_b = drop_blocks.min(self.shared_mip_t1.len());
        self.shared_mip_t1.drain(..drain_b);
        self.shared_mip_first_block = new_first;

        let new_first2 = self.shared_t_origin.div_ceil(mipmap::MIP2_STRIDE);
        let drop_blocks2 = new_first2.saturating_sub(self.shared_mip2_first_block);
        let drain_b2 = drop_blocks2.min(self.shared_mip2_t1.len());
        self.shared_mip2_t1.drain(..drain_b2);
        self.shared_mip2_first_block = new_first2;

        for c in self
            .channels
            .iter_mut()
            .chain(self.scope.columns.iter_mut())
            .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
        {
            if c.synced {
                if c.y.is_empty() {
                    c.t_offset = self.shared_t.len();
                    let (h1, h2) = aligned_heads(self.shared_t_origin + c.t_offset);
                    c.mip.clear_with_heads(h1, h2);
                } else {
                    c.t_offset -= drop_n;
                }
            }
        }
    }

    pub fn set_retention(&mut self, exact_cache_secs: f64, archive_compress: bool) {
        self.exact_cache_secs = if exact_cache_secs.is_finite() && exact_cache_secs > 0.0 {
            exact_cache_secs.clamp(10.0, 86_400.0)
        } else {
            300.0
        };
        self.archive_compress = archive_compress;
    }

    fn raw_sample_bytes(&self) -> usize {
        let mut bytes = self.shared_t.len() * std::mem::size_of::<f64>();
        for c in self
            .channels
            .iter()
            .chain(self.scope.columns.iter())
            .chain(self.magnitudes.iter().map(|m| &m.data))
        {
            bytes += (c.y.len() + c.t_own.len()) * std::mem::size_of::<f64>();
        }
        bytes
    }

    pub fn bind_arrays(&mut self, watches: &[serde_json::Value]) {
        self.magnitudes = Magnitude::plan(
            &self.channels,
            watches,
            self.shared_t.len(),
            self.shared_t_origin,
        );
    }
    pub fn magnitude_names(&self) -> Vec<String> {
        self.magnitudes
            .iter()
            .map(|m| m.data.name.clone())
            .collect()
    }
    fn channel(&self, index: usize) -> Option<&Channel> {
        self.channels.get(index).or_else(|| {
            let i = index.checked_sub(self.channels.len())?;
            self.scope.columns.get(i).or_else(|| {
                self.magnitudes
                    .get(i.checked_sub(self.scope.columns.len())?)
                    .map(|m| &m.data)
            })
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
            ["Index".to_string(), "Time".to_string()].into_iter().chain(
                self.channels[..self.probe_count()]
                    .iter()
                    .map(|c| c.name.clone())
                    .chain(self.scope.columns.iter().map(|c| format!("ƒx {}", c.name))),
            ),
        )?;
        writer.flush()?;
        self.capture = Some(Capture {
            raw_names: self.channels[..self.probe_count()]
                .iter()
                .map(|c| c.name.clone())
                .collect(),
            indices: (0..self.probe_count()).map(Some).collect(),
            math_count: self.scope.columns.len(),
            path: path.to_owned(),
            writer,
            rows: 0,
            skipped: 0,
            offset: 0.,
            last: 0.,
        });
        Ok(())
    }

    pub fn streaming(names: Vec<String>, stream: crate::stream::Stream) -> Self {
        let block_cnt = u32::from(!names.is_empty());
        Self {
            channels: names
                .into_iter()
                .map(|name| Channel::new_synced(name, 0, 0))
                .collect(),
            scope: Default::default(),
            blackbox: Default::default(),
            breaks: Default::default(),
            magnitudes: vec![],
            keep_history: false,
            archive_compress: false,
            exact_cache_secs: 300.0,
            capture: None,
            trail_history: 0.,
            stream: Some(stream),
            live_plan_slot: None,
            prefer_hss: true,
            swd_block_count: block_cnt,
            rtt: Default::default(),
            ai_count: 0,
            ai_epoch: None,
            rtt_count: 0,
            rtt_last: None,
            releasing: None,
            cache: Default::default(),
            inspection: Default::default(),
            tuning: Default::default(),
            quality: Default::default(),
            hex_cache: Default::default(),
            demo_stream: false,
            shared_t: Vec::new(),
            shared_t_origin: 0,
            shared_mip_t1: Vec::new(),
            shared_mip_first_block: 0,
            shared_mip2_t1: Vec::new(),
            shared_mip2_first_block: 0,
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
        if self.disconnect_pending() {
            return Err("正在释放上一次连接的探针".into());
        }
        self.releasing = None;
        // A shadow preview may already be running when the user clicks Attach.
        let ai_names = self.channels[self.probe_count()..self.channels.len() - self.rtt_count]
            .iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        self.disconnect_in_place();
        let mut plan = crate::watch::Plan::project_allow_empty(project_json)?;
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
        let swd_blocks = plan.swd_block_count();
        let slot = crate::jlink::PlanSlot::new();
        let stream = if is_demo {
            let slot_clone = slot.clone();
            crate::stream::Stream::spawn_paced_with_start(
                move |t| {
                    slot_clone.poll_into(&mut plan);
                    plan.sample_demo_frame(t)
                },
                poll_ms.clamp(0.1, 5000.0),
                auto_run,
            )
        } else if let Some(serial) = mode.strip_prefix("jlink:") {
            crate::jlink::connect_dynamic(
                plan,
                slot.clone(),
                crate::jlink::DynamicConfig {
                    serial,
                    device: &device,
                    speed_khz,
                    poll_ms,
                    adaptive_pace,
                    start_running: auto_run,
                    prefer_hss: self.prefer_hss,
                },
            )?
        } else {
            crate::probes::connect(mode, plan, slot.clone(), speed_khz, poll_ms, auto_run)?
        };
        self.reset_shared_t();
        self.channels = raw_names
            .iter()
            .map(|name| Channel::new_synced(name.clone(), 0, 0))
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
        self.inspection = inspection::Session::new(&device, mode, speed_khz);
        self.stream = Some(stream);
        self.live_plan_slot = Some(slot);
        self.swd_block_count = swd_blocks;
        self.demo_stream = is_demo;
        for name in ai_names {
            let _ = self.ensure_ai(&name);
        }
        Ok(self.names())
    }
    pub fn disconnect_pending(&self) -> bool {
        self.releasing.as_ref().is_some_and(|r| r.pending())
    }

    pub fn finish_disconnect(&mut self) -> String {
        if self.disconnect_pending() {
            return "pending".into();
        }
        self.releasing
            .take()
            .and_then(|r| r.result().err())
            .map(|e| format!("已断开，无法确认 MCU 恢复运行 · {e}"))
            .unwrap_or_default()
    }

    pub fn disconnect_from_ui(&mut self) {
        self.tuning.cancel();
        if self.is_hardware() {
            self.releasing = self.stream.take().map(crate::stream::Stream::release_from_ui);
        }
        self.disconnect_in_place();
    }

    pub fn disconnect_in_place(&mut self) {
        self.cache.finish();
        let _ = self.end_capture();
        self.rtt = Default::default();
        self.inspection = Default::default();
        self.tuning = Default::default();
        self.quality = Default::default();
        self.ai_count = 0;
        self.ai_epoch = None;
        self.rtt_count = 0;
        self.rtt_last = None;
        self.stream = None;
        self.live_plan_slot = None;
        self.swd_block_count = 0;
        // Late reads from the old worker can only populate its own cache.
        self.hex_cache = Default::default();
        self.demo_stream = false;
        self.reset_shared_t();
        self.scope = Default::default();
        self.clear_blackbox_context();
        self.cache.set_analysis(&serde_json::Value::Null);
        self.breaks.clear();
        self.channels.clear();
        self.magnitudes.clear();
        self.start = 0.;
        self.end = 0.001;
    }
    pub fn set_live_pace(&mut self, poll_ms: f64, adaptive_pace: bool) {
        let Some(stream) = self.stream.as_ref() else {
            return;
        };
        stream.set_poll_ms(poll_ms.clamp(0.1, 5000.), adaptive_pace);
    }
    pub fn set_prefer_hss(&mut self, prefer: bool) {
        self.prefer_hss = prefer;
        if let Some(s) = &self.stream {
            s.set_prefer_hss(prefer);
        }
    }
    pub fn hss_active(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.hss_active())
    }
    /// Hot-swap the active watch list on an open live session without disconnecting the probe.
    pub fn update_live_watches(&mut self, project_json: &str) -> Result<Vec<String>, String> {
        let Some(slot) = self.live_plan_slot.as_ref() else {
            return Ok(self.names());
        };
        let new_plan = crate::watch::Plan::project_allow_empty(project_json)?;
        let swd_blocks = new_plan.swd_block_count();
        let raw_names: Vec<String> = if self.demo_stream {
            new_plan
                .names
                .iter()
                .map(|n| format!("[模拟] {n}"))
                .collect()
        } else {
            new_plan.names.clone()
        };
        if let Some(n) = raw_names.iter().find(|n| self.ai_channel(n.trim_start_matches("[模拟] "))) {
            return Err(format!("AI channel already exists: {n}"));
        }
        // Direct CSV columns keep their original identities across watch edits.
        if let Some(file) = &mut self.capture {
            file.indices = file
                .raw_names
                .iter()
                .map(|name| raw_names.iter().position(|n| n == name))
                .collect();
        }
        // Invalidate old indices before publishing the plan, even when sampling is stopped.
        if let Some(s) = &self.stream {
            s.injector_channels(&[]);
        }
        self.cache.finish();
        slot.replace(new_plan);
        self.swd_block_count = swd_blocks;
        if let Some(s) = self.stream.as_mut() {
            s.swap_generation();
            s.injector_channels(&raw_names);
        }
        let shared_len = self.shared_t.len();
        let shared_origin = self.shared_t_origin;
        let virtual_channels = self.channels.split_off(self.probe_count());
        let mut old_by_name: std::collections::HashMap<String, Channel> = self
            .channels
            .drain(..)
            .map(|c| (c.name.clone(), c))
            .collect();
        self.channels = raw_names
            .iter()
            .map(|name| {
                old_by_name
                    .remove(name)
                    .unwrap_or_else(|| Channel::new_synced(name.clone(), shared_len, shared_origin))
            })
            .collect();
        self.channels.extend(virtual_channels);
        self.rebind_scope();
        // Rebind array indices without dropping history for untouched watches.
        let mut old_magnitudes = std::mem::take(&mut self.magnitudes);
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(project_json) {
            if let Some(ws) = doc["profile"]["watch"].as_array() {
                self.bind_arrays(ws);
                for m in &mut self.magnitudes {
                    if let Some(i) = old_magnitudes.iter().position(|old| {
                        old.data.name == m.data.name && old.indices.len() == m.indices.len()
                    }) {
                        m.data = old_magnitudes.swap_remove(i).data;
                    }
                }
            }
        }
        self.compact_shared_t();
        Ok(self.names())
    }
    pub fn clear_samples(&mut self) {
        self.breaks.clear();
        self.reset_scope();
        self.cache.finish();
        self.quality =
            quality::Quality::from_baseline(self.stream.as_ref().map_or(0, |s| s.overflows()));
        self.ai_epoch = None;
        if let Some(s) = &self.stream {
            s.points.lock().unwrap().clear();
        }
        self.rtt.clear();
        self.rtt_last = None;
        self.reset_shared_t();
        for c in self
            .channels
            .iter_mut()
            .chain(self.scope.columns.iter_mut())
            .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
        {
            c.clear_data();
        }
        for c in self.channels.iter_mut().rev().take(self.rtt_count + self.ai_count) {
            c.synced = false;
        }
        self.start = 0.;
        self.end = 0.001;
    }
    pub fn swd_blocks(&self) -> u32 {
        self.swd_block_count
    }
    pub fn read_raw_hex(&self, addr: u32, len: u32) -> String {
        let clamped = len.clamp(1, 256);
        if let Some(stream) = self.stream.as_ref() {
            if stream.hardware {
                // Non-blocking cached read: never stall the Qt UI main thread on USB SWD I/O.
                let key = (addr, clamped);
                let now = std::time::Instant::now();
                let mut need_fetch = false;
                let cached = if let Ok(mut map) = self.hex_cache.lock() {
                    if let Some((ts, in_flight, hex)) = map.get_mut(&key) {
                        if !*in_flight && now.duration_since(*ts) >= std::time::Duration::from_millis(180) {
                            *in_flight = true;
                            need_fetch = true;
                        }
                        hex.clone()
                    } else {
                        if map.len() > 256 {
                            map.clear();
                        }
                        map.insert(key, (now, true, String::new()));
                        need_fetch = true;
                        String::new()
                    }
                } else {
                    String::new()
                };
                if need_fetch {
                    let cache_ref = self.hex_cache.clone();
                    stream.read_mem_async(addr, clamped as usize, move |res| {
                        let hex = res
                            .map(|bytes| {
                                bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
                            })
                            .unwrap_or_default();
                        if let Ok(mut map) = cache_ref.lock() {
                            map.insert(key, (std::time::Instant::now(), false, hex));
                        }
                    });
                }
                return cached;
            }
        }
        // Deterministic demo bytes when connected to mock backend
        let mut out = String::with_capacity(clamped as usize * 2);
        let t_bits = (self.end * 10.0) as u32;
        for i in 0..clamped {
            let b = ((addr.wrapping_add(i).wrapping_mul(31)) ^ t_bits.wrapping_add(i)) as u8;
            out.push_str(&format!("{b:02X}"));
        }
        out
    }
    pub fn write_svd_register(&self, addr: u32, value: u32, size_bits: u32) -> Result<(), String> {
        let result = (|| {
            let bytes = svd_write_bytes(addr, value, size_bits)?;
            let Some(stream) = self.stream.as_ref() else {
                return Err("未连接探针".into());
            };
            if !stream.hardware {
                return Err("模拟模式不支持写入硬件外设寄存器".into());
            }
            stream.write_mem(addr, bytes)
        })();
        crate::audit::manual("write_svd_register", serde_json::json!({"addr":addr,"value":value,"size_bits":size_bits}), result)
    }
    pub fn write_memory_bytes(&self, addr: u32, hex_bytes: &str) -> Result<(), String> {
        let result = (|| {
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
        })();
        crate::audit::manual("write_memory_bytes", serde_json::json!({"addr":addr,"hex_bytes":hex_bytes}), result)
    }
    pub fn history_summary(&self) -> String {
        let exportable = self.channels.iter().any(|c| {
            !c.y.is_empty() || !c.archive.range(f64::NEG_INFINITY, f64::INFINITY).is_empty()
        });
        let rows = self.channels.first().map_or(0, |c| c.y.len());
        let cols: Vec<&str> = self
            .channels
            .iter()
            .chain(&self.scope.columns)
            .map(|c| c.name.as_str())
            .collect();
        serde_json::json!({
            "exportable": exportable,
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
        let first_ts = first.times(&self.shared_t);
        let total = first_ts.len();
        let start = offset.min(total);
        let end = (start + limit.min(500)).min(total);
        let mut out = Vec::with_capacity(end.saturating_sub(start));
        for (i, &t) in first_ts.iter().enumerate().take(end).skip(start) {
            let vals: Vec<serde_json::Value> = self
                .channels
                .iter()
                .chain(&self.scope.columns)
                .map(|c| {
                    let v = if first.synced && c.synced {
                        (first.t_offset + i)
                            .checked_sub(c.t_offset)
                            .and_then(|j| c.y.get(j).copied())
                    } else {
                        let j = c.times(&self.shared_t).partition_point(|&ts| ts <= t);
                        j.checked_sub(1).and_then(|k| c.y.get(k).copied())
                    };
                    v.filter(|v| v.is_finite())
                        .map_or(serde_json::Value::Null, |v| serde_json::json!(v))
                })
                .collect();
            out.push(serde_json::json!({"index": i, "t": t, "values": vals}));
        }
        serde_json::Value::Array(out).to_string()
    }
    // Only copy sample storage. The worker must never borrow the live recorder or its probe.
    pub fn history_snapshot(&self) -> Box<Recording> {
        Box::new(Self {
            shared_t: self.shared_t.clone(),
            breaks: self.breaks.clone(),
            channels: self
                .channels
                .iter()
                .chain(&self.scope.columns)
                .enumerate()
                .map(|(i, c)| Channel {
                    name: if i < self.channels.len() {
                        c.name.clone()
                    } else {
                        format!("ƒx {}", c.name)
                    },
                    synced: c.synced,
                    t_offset: c.t_offset,
                    t_own: c.t_own.clone(),
                    y: c.y.clone(),
                    archive: c.archive.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }

    pub fn export_history_csv(&self, path: &str) -> Result<u64, String> {
        self.export_history_csv_with_options(path, "raw", 9)
    }

    pub fn export_history_csv_with_options(
        &self,
        path: &str,
        mode: &str,
        decimals: u32,
    ) -> Result<u64, String> {
        if !self.scope.columns.is_empty() {
            return self
                .history_snapshot()
                .export_history_csv_with_options(path, mode, decimals);
        }
        let precision = decimals.clamp(3, 15) as usize;
        let times: Vec<_> = self
            .channels
            .iter()
            .map(|c| c.times(&self.shared_t))
            .collect();
        let archives: Vec<_> = self
            .channels
            .iter()
            .map(|c| c.archive.range(f64::NEG_INFINITY, f64::INFINITY))
            .collect();
        let base = times
            .iter()
            .rev()
            .max_by_key(|ts| ts.len())
            .copied()
            .unwrap_or_default();
        if base.is_empty() && archives.iter().all(|a| a.is_empty()) {
            return Err("暂无可导出样本".into());
        }
        let rate = |ts: &[f64]| {
            if ts.len() >= 2 && ts[ts.len() - 1] > ts[0] {
                (ts.len() - 1) as f64 / (ts[ts.len() - 1] - ts[0])
            } else {
                0.0
            }
        };
        let hz = rate(base);
        let resample = matches!(mode, "resample" | "等间隔重采样 (Ozone)") && hz.is_finite() && hz > 0.;
        // Anchor the grid to the exact cache. Archived buckets can supply only
        // representative values, never reconstruct the original raw stream.
        let prefix = if resample {
            let first = archives.iter().filter_map(|a| a.first().map(|b| b.first.0))
                .min_by(f64::total_cmp).unwrap_or(base[0]);
            ((base[0] - first) * hz.max(1.)).round().max(0.) as usize
        } else {
            0
        };
        if prefix > 50_000_000 {
            return Err("压缩历史重采样超过 5000 万行，请改用原始采样时间戳导出归档代表点".into());
        }
        let file = std::fs::File::create_new(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "文件已存在，请另选文件名".to_owned()
            } else {
                format!("创建 CSV 失败: {e}")
            }
        })?;
        let mut writer =
            csv::Writer::from_writer(std::io::BufWriter::with_capacity(64 * 1024, file));
        writer
            .write_record(
                ["Index", "Time"]
                    .into_iter()
                    .chain(self.channels.iter().map(|c| c.name.as_str())),
            )
            .map_err(|e| e.to_string())?;
        let mut rows = 0;
        let mut gaps = self.breaks.iter().peekable();
        let mut skipped = 0u64;
        let mut write = |t: f64, digits: usize, cells: &[String]| -> Result<(), String> {
            if matches!(mode, "raw" | "原始采样时间戳") {
                while gaps.peek().is_some_and(|(time, _)| *time <= t) {
                    let gap = gaps.next().unwrap().1;
                    if rows > 0 {
                        skipped = skipped.saturating_add(gap)
                    }
                }
            }
            let index = skipped.saturating_add(rows).to_string();
            let time = format!("{t:.digits$}");
            writer
                .write_record([&index, &time].into_iter().chain(cells))
                .map_err(|e| e.to_string())?;
            rows += 1;
            Ok(())
        };
        let mut cells = vec![String::new(); times.len()];
        let mut cursors = vec![0; times.len()];
        if resample {
            let f = hz.max(1.0);
            let n = if hz >= 1.0 {
                base.len()
            } else {
                (base[base.len() - 1] - base[0]) as usize + 1
            };
            let digits = if f <= 2000.0 { 6 } else { 7 };
            for k in (1..=prefix).rev() {
                let t = base[0] - k as f64 / f;
                for (i, c) in self.channels.iter().enumerate() {
                    let j = times[i].partition_point(|&ts| ts <= t);
                    let value = j.checked_sub(1).map(|idx| c.y[idx]).or_else(|| c.archive.before(t));
                    cells[i] = value.map(|v| csv_num(v, precision)).unwrap_or_default();
                }
                write(t, digits, &cells)?;
            }
            for k in 0..n {
                let t = if k + 1 == n && hz >= 1.0 {
                    base[n - 1]
                } else {
                    base[0] + k as f64 / f
                };
                for (i, ts) in times.iter().enumerate() {
                    if ts.is_empty() {
                        continue;
                    }
                    let j = &mut cursors[i];
                    let old = *j;
                    while *j + 1 < ts.len() && ts[*j + 1] <= t {
                        *j += 1;
                    }
                    if k == 0 || old != *j {
                        cells[i] = csv_num(self.channels[i].y[*j], precision);
                    }
                }
                write(t, digits, &cells)?;
            }
        } else {
            // Merge archived bucket tails first, then the union of exact channel timestamps.
            let digits = if times.iter().any(|ts| rate(ts) > 1500.0) {
                7
            } else {
                6
            };
            for archived in [true, false] {
                cursors.fill(0);
                cells.fill(String::new());
                let sample = |i: usize, j: usize| {
                    if archived {
                        archives[i].get(j).map(|b| b.last)
                    } else {
                        times[i].get(j).map(|&t| (t, self.channels[i].y[j]))
                    }
                };
                while let Some(t) = cursors
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &j)| sample(i, j).map(|p| p.0))
                    .min_by(f64::total_cmp)
                {
                    for (i, j) in cursors.iter_mut().enumerate() {
                        if let Some((ts, v)) = sample(i, *j) {
                            if ts.total_cmp(&t).is_le() {
                                cells[i] = csv_num(v, precision);
                                *j += 1;
                            }
                        }
                    }
                    write(t, if archived { 6 } else { digits }, &cells)?;
                }
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
        Ok(rows)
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
        let ts = c.times(&self.shared_t);
        let a = ts.partition_point(|&t| t < left);
        let b = ts.partition_point(|&t| t <= right);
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
                    ts[a + j - archived.len()]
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
        let ts = c.times(&self.shared_t);
        let i = ts.partition_point(|&time| time <= t);
        if i == 0 {
            return c.archive.before(t).unwrap_or(f64::NAN);
        }
        c.y.get(i - 1).copied().unwrap_or(f64::NAN)
    }
    pub fn rate(&self) -> f64 {
        let Some(c) = self.channels.first() else {
            return 0.;
        };
        let t = c.times(&self.shared_t);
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
    pub(crate) fn ai_running(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.running)
    }
    pub fn live(&self) -> bool {
        self.stream.is_some()
    }
    pub fn probe_startup(&self) -> String {
        let Some(state) = self.stream.as_ref().and_then(|s| s.startup.as_ref()) else {
            return String::new();
        };
        match state.get() {
            None => "pending".into(),
            Some(Ok(())) => String::new(),
            Some(Err(e)) => e.clone(),
        }
    }
    pub fn is_hardware(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.hardware)
    }
    pub fn paused(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.paused)
    }
    pub fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        let result = (|| {
            let Some(stream) = self.stream.as_mut() else {
                return Err("未在实时采集中".into());
            };
            stream.set_paused(paused)
        })();
        crate::audit::manual("set_paused", serde_json::json!({"paused":paused}), result)
    }
    pub fn reset_target(&mut self, halt: bool) -> Result<(), String> {
        let result = (|| {
            let Some(stream) = self.stream.as_mut() else {
                return Err("未连接真机探针".into());
            };
            if !stream.hardware {
                return Err("仅真机探针支持硬件复位".into());
            }
            stream.reset(halt)
        })();
        crate::audit::manual("reset_target", serde_json::json!({"halt":halt}), result)
    }
    pub fn read_svd_registers(&self, addrs_json: &str) -> String {
        if !self.is_hardware() {
            return crate::svd::demo_registers(self.start + self.duration());
        }
        let Some(stream) = self.stream.as_ref() else {
            return "{}".into();
        };
        // Legacy clients send bare addresses for 32-bit registers.
        let addrs: Vec<serde_json::Value> = serde_json::from_str(addrs_json).unwrap_or_default();
        let mut out = serde_json::Map::new();
        let mut seen = std::collections::HashSet::new();
        for reg in addrs.into_iter().take(512) {
            let Ok((addr, bits)) = (if reg.is_array() {
                serde_json::from_value::<(u32, u32)>(reg)
            } else {
                serde_json::from_value::<u32>(reg).map(|addr| (addr, 32))
            }) else {
                continue;
            };
            if !matches!(bits, 8 | 16 | 32) || !addr.is_multiple_of(bits / 8) || !seen.insert(addr) {
                continue;
            }
            let width = (bits / 8) as usize;
            if let Ok(bytes) = stream.read_mem(addr, width) {
                if bytes.len() == width {
                    let mut raw = [0u8; 4];
                    raw[..width].copy_from_slice(&bytes);
                    out.insert(addr.to_string(), serde_json::json!(u32::from_le_bytes(raw)));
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
        let result = (|| {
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
        })();
        crate::audit::manual("write_variable", serde_json::json!({"addr":addr,"dtype":dtype,"bit_offset":bit_offset,"bit_size":bit_size,"value_text":value_text}), result)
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
                stream.memory_port().control("pause").is_ok()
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
                    let _ = stream.memory_port().control("resume");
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
    pub fn rtt_request(&mut self, client: &str, request: &str) -> String {
        use serde_json::json;
        let result = (|| -> Result<_, String> {
            let req = serde_json::from_str(request).map_err(|e| e.to_string())?;
            let stream = self.stream.as_ref().ok_or("未连接探针")?;
            let Some(mut batch) = self.rtt.request(stream, client, req, self.end)? else {
                return Ok(json!({"pending":true}));
            };
            if !batch.frames.is_empty() && stream.running && !stream.paused {
                let before = self.channels.len();
                self.ingest_rtt_frames(self.end, &batch.frames);
                batch.info["ingested"] = json!(batch.frames.len());
                if self.channels.len() != before {
                    batch.info["names"] = json!(self.names());
                }
            }
            Ok(batch.info)
        })();
        result
            .unwrap_or_else(|e| json!({"ok":false,"error":e}))
            .to_string()
    }

    fn probe_count(&self) -> usize {
        self.channels.len() - self.rtt_count - self.ai_count
    }

    pub(crate) fn ai_control_done(
        &mut self,
        port: &crate::stream::MemoryPort,
        paused: bool,
    ) -> Result<(), String> {
        let s = self
            .stream
            .as_mut()
            .filter(|s| port.belongs_to(s))
            .ok_or("session changed")?;
        s.paused = paused;
        Ok(())
    }

    pub(crate) fn probe_index(&self, name: &str) -> Option<usize> {
        self.channels[..self.probe_count()].iter()
            .position(|c| c.name == name || c.name.strip_suffix("[0]") == Some(name))
    }

    pub(crate) fn injection_points(&mut self) -> Option<crate::stream::injection::Points> {
        let s = self.stream.as_ref().filter(|s| s.hardware)?;
        self.ai_epoch.get_or_insert_with(|| (std::time::Instant::now(), self.end));
        Some(s.points.clone())
    }

    pub(crate) fn drain_injection_points(&mut self) {
        let Some(s) = self.stream.as_ref().filter(|s| s.hardware) else { return };
        let points = std::mem::take(&mut *s.points.lock().unwrap());
        for (at, name, y) in points {
            let _ = self.push_ai_at(&name, y, at);
        }
    }

    pub(crate) fn ai_port(&self) -> Option<crate::stream::MemoryPort> {
        self.stream
            .as_ref()
            .filter(|s| s.hardware)
            .map(|s| s.memory_port())
    }

    pub(crate) fn ai_channel(&self, name: &str) -> bool {
        self.channels[self.probe_count()..self.channels.len() - self.rtt_count]
            .iter()
            .any(|c| c.name == name)
    }

    pub(crate) fn ensure_ai(&mut self, name: &str) -> Result<(), String> {
        if self.ai_channel(name) {
            return Ok(());
        }
        if name.is_empty()
            || name.starts_with("rtt.")
            || self.scope.columns.iter().any(|c| c.name == name)
            || self.ai_samples(name, 0.).is_some()
        {
            return Err(format!("channel conflict: {name}"));
        }
        self.channels.insert(
            self.channels.len() - self.rtt_count,
            Channel {
                name: name.into(),
                ..Default::default()
            },
        );
        self.ai_count += 1;
        Ok(())
    }

    pub(crate) fn push_ai(&mut self, name: &str, value: f64) -> Result<(), String> {
        self.push_ai_at(name, value, std::time::Instant::now())
    }
    pub(crate) fn push_ai_at(
        &mut self,
        name: &str,
        value: f64,
        now: std::time::Instant,
    ) -> Result<(), String> {
        self.ensure_ai(name)?;
        let (epoch, base) = *self.ai_epoch.get_or_insert((now, self.end));
        let t = base + now.saturating_duration_since(epoch).as_secs_f64();
        let start = self.probe_count();
        let c = self.channels[start..start + self.ai_count]
            .iter_mut()
            .find(|c| c.name == name)
            .unwrap();
        let t = t.max(c.t_own.last().copied().unwrap_or(0.) + 1e-9);
        c.push_owned(t, value);
        self.end = self.end.max(t);
        Ok(())
    }

    pub(crate) fn ai_samples(&self, name: &str, window: f64) -> Option<(&[f64], &[f64])> {
        let c = self
            .channels
            .iter()
            .chain(self.scope.columns.iter())
            .chain(self.magnitudes.iter().map(|m| &m.data))
            .find(|c| c.name.trim_start_matches("[模拟] ") == name)?;
        let ts = c.times(&self.shared_t);
        let cutoff = ts.last().copied().unwrap_or(0.) - window;
        let i = ts.partition_point(|&t| t < cutoff);
        Some((&ts[i..], &c.y[i..]))
    }

    fn ingest_rtt_frames(&mut self, time: f64, frames: &[Vec<f64>]) {
        let width = frames.iter().map(Vec::len).max().unwrap_or(0).min(32);
        if width == 0 {
            return;
        }
        let start = self.channels.len() - self.rtt_count;
        while self.rtt_count < width {
            self.channels.push(Channel {
                name: format!("rtt.ch{}", self.rtt_count),
                ..Default::default()
            });
            self.rtt_count += 1;
        }
        // Spread each packet over the elapsed acquisition interval, preserving strict time order.
        let n = frames.len() as f64;
        let prev = self.rtt_last.unwrap_or((time - n * 1e-6).max(0.));
        let step = ((time - prev) / n).max(1e-6);
        for (i, values) in frames.iter().enumerate() {
            let t = prev + step * (i + 1) as f64;
            for (c, &v) in self.channels[start..].iter_mut().zip(values) {
                c.push_owned(t, v);
            }
            self.rtt_last = Some(t);
            self.end = self.end.max(t);
        }
    }
    pub fn run(&mut self, enabled: bool) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        let reset = enabled && !stream.running && stream.error.is_empty();
        stream.set_running(enabled);
        if !enabled { self.cache.finish(); }
        if reset {
            self.clear_samples();
            if let Some(file) = &mut self.capture {
                file.offset = file.last;
            }
        }
    }
    pub fn pump(&mut self) -> String {
        // Keep sampling on the probe thread while an interpreter starts.
        if self.scope.starting() {
            return String::new();
        }
        let Some(mut stream) = self.stream.take() else {
            return String::new();
        };
        let drain_start = std::time::Instant::now();
        let mut drained = 0usize;
        let budget_mask = if self.scope.columns.is_empty() && self.scope.span == 0. {
            255
        } else {
            15
        };
        for frame in stream.frames.try_iter().take(16384) {
            drained += 1;
            match frame {
                Ok((id, t, y, timing)) if stream.running && id == stream.generation => {
                    let missing = self.quality.live(t, timing, stream.hardware);
                    let count = self.probe_count();
                    let clock_changed = self.scope.changed_clock(timing);
                    let boundary = clock_changed || missing > 0;
                    if clock_changed
                        && !self.shared_t.is_empty()
                        && (!self.scope.columns.is_empty() || self.scope.span > 0.)
                    {
                        self.cache.finish();
                    }
                    if boundary {
                        self.breaks.push_back((t, missing))
                    }
                    self.scope.step(t, &y, boundary);
                    self.cache.push(t, &y, missing, || {
                        self.channels[..count].iter().map(|c| c.name.clone()).collect()
                    });
                    if let Some(Err(e)) = self.capture.as_mut().map(|file| {
                        if file.rows > 0 {
                            file.skipped += missing;
                        }
                        file.append(t, &y, self.scope.values())
                    }) {
                        stream.set_running(false);
                        self.capture = None;
                        stream.error = format!("CSV: {e}");
                        break;
                    }
                    self.end = self.end.max(t).max(0.001);
                    if !self.keep_history {
                        self.start = (self.end - 10.).max(0.);
                    }
                    if self.probe_count() > 0 {
                        let shared_idx = self.push_shared_t(t);
                        self.scope.append(shared_idx, self.shared_t_origin);
                        let shared_origin = self.shared_t_origin;
                        for m in &mut self.magnitudes {
                            m.append(t, &self.shared_t, shared_origin, shared_idx, &y);
                        }
                        let count = self.probe_count();
                        for (channel, value) in self.channels[..count].iter_mut().zip(y) {
                            channel.push_at(t, value, &self.shared_t, shared_origin, shared_idx);
                        }
                        self.blackbox_tick();
                    }
                }
                Err(e) => {
                    stream.error = e;
                    stream.running = false;
                }
                _ => {}
            }
            // Cap wall-clock drain time per UI frame so bursts never stall Qt input events.
            if (drained & budget_mask) == 0
                && drain_start.elapsed() >= std::time::Duration::from_millis(8)
            {
                break;
            }
        }
        // Honor lossless retention: when keep_history is enabled and archive_compress is off,
        // keep 100% lossless raw samples (accelerated by L1/L2 mipmap pyramids) up to the 1.5 GiB
        // safety ceiling instead of compressing samples older than 10s into lossy archive buckets.
        let keep = self.keep_history;
        let mem_overflow = keep
            && (!self.archive_compress || self.scope.span > 0.)
            && self.raw_sample_bytes() > MAX_LOSSLESS_RAW_BYTES;
        let should_trim = !keep || self.archive_compress || mem_overflow;
        if should_trim {
            let retain_s = if keep {
                let exact = if self.exact_cache_secs > 0.0 {
                    self.exact_cache_secs
                } else {
                    300.0
                };
                exact.max(10.0)
            } else {
                10.0
            };
            // Keep a rolling, full-resolution pre/post window even with history compression.
            let mut cutoff = self.end - retain_s.max(self.scope.span + 0.1) - self.trail_history;
            if let Some(pin) = self.scope.pin {
                cutoff = cutoff.min(pin)
            }
            if mem_overflow {
                // Guarantee the 1.5 GiB ceiling frees at least the oldest 20% even if exact_cache_secs is huge.
                if let Some(c0) = self.channels.first() {
                    let ts = c0.times(&self.shared_t);
                    if let Some(&t_20pct) = ts.get(ts.len() / 5) {
                        cutoff = cutoff.max(t_20pct);
                    }
                }
            }
            for c in self
                .channels
                .iter_mut()
                .chain(self.scope.columns.iter_mut())
                .chain(self.magnitudes.iter_mut().map(|m| &mut m.data))
            {
                c.trim(&self.shared_t, cutoff, keep);
            }
            self.compact_shared_t();
            while self.breaks.front().is_some_and(|(t, _)| *t < cutoff) {
                self.breaks.pop_front();
            }
        }
        if let Some(Err(e)) = self.capture.as_mut().map(|file| file.writer.flush()) {
            stream.set_running(false);
            stream.error = format!("CSV: {e}");
            self.capture = None;
        }
        self.cache.tick();
        if !stream.error.is_empty() { self.cache.finish(); }
        let err = stream.error.clone();
        self.stream = Some(stream);
        err
    }
    pub fn demo() -> Self {
        let shared_t: Vec<f64> = (0..=100_000).map(|j| j as f64 / 10000.).collect();
        let shared_mip_t1: Vec<f64> = (0..shared_t.len() / mipmap::MIP_STRIDE)
            .map(|k| shared_t[(k + 1) * mipmap::MIP_STRIDE - 1])
            .collect();
        let shared_mip2_t1: Vec<f64> = (0..shared_t.len() / mipmap::MIP2_STRIDE)
            .map(|k| shared_t[(k + 1) * mipmap::MIP2_STRIDE - 1])
            .collect();
        let channels = ["sin", "cos"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let y: Vec<f64> = shared_t
                    .iter()
                    .map(|x| {
                        if i == 0 {
                            (6. * x).sin() + 0.2 * (80. * x).sin()
                        } else {
                            (6. * x).cos()
                        }
                    })
                    .collect();
                let mut mip = mipmap::MipMap::default();
                mip.rebuild(0, 0, &y);
                Channel {
                    archive: Default::default(),
                    extrema: None,
                    name: name.into(),
                    synced: true,
                    t_offset: 0,
                    t_own: Vec::new(),
                    y,
                    mip,
                }
            })
            .collect();
        Self {
            scope: Default::default(),
            blackbox: Default::default(),
            breaks: Default::default(),
            magnitudes: vec![],
            keep_history: false,
            archive_compress: false,
            exact_cache_secs: 300.0,
            capture: None,
            trail_history: 0.,
            stream: None,
            live_plan_slot: None,
            prefer_hss: true,
            swd_block_count: 0,
            rtt: Default::default(),
            ai_count: 0,
            ai_epoch: None,
            rtt_count: 0,
            rtt_last: None,
            releasing: None,
            cache: Default::default(),
            inspection: Default::default(),
            tuning: Default::default(),
            quality: Default::default(),
            hex_cache: Default::default(),
            demo_stream: false,
            shared_t,
            shared_t_origin: 0,
            shared_mip_t1,
            shared_mip_first_block: 0,
            shared_mip2_t1,
            shared_mip2_first_block: 0,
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
        let channels: Vec<_> = header
            .iter()
            .skip(2)
            .map(|name| Channel::new_synced(name.into(), 0, 0))
            .collect();
        let magnitudes = Magnitude::plan(&channels, watches, 0, 0);
        let mut rec = Self {
            magnitudes,
            channels,
            ..Default::default()
        };
        let mut values = vec![f64::NAN; rec.channels.len()];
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
            let gap = rec.quality.replay(t, row[0].trim().parse().ok());
            if gap > 0 {
                rec.breaks.push_back((t, gap))
            }
            let shared_idx = rec.push_shared_t(t);
            values.fill(f64::NAN);
            for ((c, slot), cell) in rec
                .channels
                .iter_mut()
                .zip(&mut values)
                .zip(row.iter().skip(2))
            {
                if cell.trim().is_empty() {
                    continue;
                }
                let value: f64 = cell.trim().parse()?;
                if !value.is_finite() {
                    return Err("non-finite value".into());
                }
                c.push_at(t, value, &rec.shared_t, 0, shared_idx);
                *slot = value;
            }
            for m in &mut rec.magnitudes {
                m.append(t, &rec.shared_t, 0, shared_idx, &values);
            }
        }
        rec.magnitudes.retain(|m| !m.data.y.is_empty());
        rec.channels.retain(|c| !c.y.is_empty());
        if rec.channels.is_empty() || end <= start || !(end - start).is_finite() {
            return Err("no usable time range".into());
        }
        rec.compact_shared_t();
        rec.start = start;
        rec.end = end;
        Ok(rec)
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

    pub(crate) fn math_names(&self) -> impl Iterator<Item = String> + '_ {
        self.scope.columns.iter().map(|c| c.name.clone())
    }

    pub fn names(&self) -> Vec<String> {
        self.channels.iter().map(|c| c.name.clone()).collect()
    }

    fn window(&self, zoom: f64, pan: f64) -> (f64, f64) {
        let total = self.end - self.start;
        let span = total / zoom.clamp(1., 1e6);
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
        let right = left + span;
        let ts = c.times(&self.shared_t);
        let a = ts.partition_point(|&t| t < left);
        let b = ts.partition_point(|&t| t <= right);
        let (mut lo, mut hi) = c.mip.bounds_range(&c.y, a, b);
        for bin in c.archive.range(left, right) {
            if bin.first.0 >= left && bin.last.0 <= right {
                lo = lo.min(bin.low.1);
                hi = hi.max(bin.high.1);
            } else {
                for (t, v) in [bin.first, bin.low, bin.high, bin.last] {
                    if t >= left && t <= right && v.is_finite() {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
            }
        }
        if lo <= hi {
            vec![lo, hi]
        } else {
            vec![]
        }
    }

    fn stream_l1_slice<F: FnMut(f64, f64)>(
        &self,
        c: &Channel,
        ts: &[f64],
        (a, b): (usize, usize),
        seq_base: u64,
        reducer: &mut mipmap::PixelReducer<'_>,
        emit: &mut F,
    ) {
        let len = b.saturating_sub(a);
        if len >= mipmap::MIP_STRIDE * 4 && !c.mip.lo.is_empty() {
            let (m0, m1) = c.mip.covered_blocks(a, b);
            if m1 > m0 + 2 {
                let prefix_end = c.mip.head_offset + m0 * mipmap::MIP_STRIDE;
                let suffix_start = c.mip.head_offset + m1 * mipmap::MIP_STRIDE;
                for i in a..prefix_end {
                    reducer.push_raw_sample(i, seq_base, emit);
                }
                if c.synced {
                    let g_block0 = (self.shared_t_origin + c.t_offset + c.mip.head_offset)
                        / mipmap::MIP_STRIDE;
                    debug_assert!(
                        (self.shared_t_origin + c.t_offset + c.mip.head_offset)
                            .is_multiple_of(mipmap::MIP_STRIDE)
                    );
                    let s_base = g_block0 - self.shared_mip_first_block;
                    let mip_t1 = &self.shared_mip_t1[s_base + m0..s_base + m1];
                    let mip_lo = &c.mip.lo[m0..m1];
                    let mip_hi = &c.mip.hi[m0..m1];
                    let mip_idx = &c.mip.idx[m0..m1];
                    for k in 0..(m1 - m0) {
                        let base = c.mip.head_offset + (m0 + k) * mipmap::MIP_STRIDE;
                        reducer.push_mip_block(
                            mip_t1[k],
                            (mip_lo[k], mip_hi[k], mip_idx[k]),
                            base,
                            seq_base,
                            emit,
                        );
                    }
                } else {
                    for blk in m0..m1 {
                        let base = c.mip.head_offset + blk * mipmap::MIP_STRIDE;
                        reducer.push_mip_block(
                            ts[base + mipmap::MIP_STRIDE - 1],
                            (c.mip.lo[blk], c.mip.hi[blk], c.mip.idx[blk]),
                            base,
                            seq_base,
                            emit,
                        );
                    }
                }
                for i in suffix_start..b {
                    reducer.push_raw_sample(i, seq_base, emit);
                }
                return;
            }
        }
        for i in a..b {
            reducer.push_raw_sample(i, seq_base, emit);
        }
    }

    fn stream_reduced<F: FnMut(f64, f64)>(
        &self,
        c: &Channel,
        ts: &[f64],
        arch_bins: &[archive::Bucket],
        (a, b): (usize, usize),
        (left, span, width): (f64, f64, usize),
        mut emit: F,
    ) {
        let right = left + span;
        let raw_len = b.saturating_sub(a);
        let mut reducer = mipmap::PixelReducer::new(left, span, width, ts, &c.y);
        let mut seq = 0u64;
        for bin in arch_bins {
            reducer.push_archive_bin(bin, left, right, &mut seq, &mut emit);
        }
        let seq_base = seq;
        if raw_len >= width * mipmap::MIP2_STRIDE && !c.mip.lo2.is_empty() {
            let (m0, m1) = c.mip.covered_l2_blocks(a, b);
            if m1 > m0 + 4 {
                let prefix_end = c.mip.head2_offset + m0 * mipmap::MIP2_STRIDE;
                let suffix_start = c.mip.head2_offset + m1 * mipmap::MIP2_STRIDE;
                self.stream_l1_slice(c, ts, (a, prefix_end), seq_base, &mut reducer, &mut emit);
                if c.synced {
                    let g_block0 = (self.shared_t_origin + c.t_offset + c.mip.head2_offset)
                        / mipmap::MIP2_STRIDE;
                    debug_assert!(
                        (self.shared_t_origin + c.t_offset + c.mip.head2_offset)
                            .is_multiple_of(mipmap::MIP2_STRIDE)
                    );
                    let s_base = g_block0 - self.shared_mip2_first_block;
                    let mip2_t1 = &self.shared_mip2_t1[s_base + m0..s_base + m1];
                    let mip2_lo = &c.mip.lo2[m0..m1];
                    let mip2_hi = &c.mip.hi2[m0..m1];
                    let mip2_idx = &c.mip.idx2[m0..m1];
                    for k in 0..(m1 - m0) {
                        let base = c.mip.head2_offset + (m0 + k) * mipmap::MIP2_STRIDE;
                        reducer.push_mip2_block(
                            mip2_t1[k],
                            (mip2_lo[k], mip2_hi[k], mip2_idx[k]),
                            base,
                            seq_base,
                            &mut emit,
                        );
                    }
                } else {
                    for blk in m0..m1 {
                        let base = c.mip.head2_offset + blk * mipmap::MIP2_STRIDE;
                        reducer.push_mip2_block(
                            ts[base + mipmap::MIP2_STRIDE - 1],
                            (c.mip.lo2[blk], c.mip.hi2[blk], c.mip.idx2[blk]),
                            base,
                            seq_base,
                            &mut emit,
                        );
                    }
                }
                self.stream_l1_slice(c, ts, (suffix_start, b), seq_base, &mut reducer, &mut emit);
            } else {
                self.stream_l1_slice(c, ts, (a, b), seq_base, &mut reducer, &mut emit);
            }
        } else if raw_len >= width * mipmap::MIP_STRIDE && !c.mip.lo.is_empty() {
            self.stream_l1_slice(c, ts, (a, b), seq_base, &mut reducer, &mut emit);
        } else {
            for i in a..b {
                reducer.push_raw_sample(i, seq_base, &mut emit);
            }
        }
        reducer.flush(&mut emit);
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
        let right = left + span;
        let ts = c.times(&self.shared_t);
        let a = ts.partition_point(|&t| t < left);
        let b = ts.partition_point(|&t| t <= right);
        let arch_bins = c.archive.range(left, right);
        let raw_len = b.saturating_sub(a);
        if arch_bins.is_empty() && raw_len == 0 {
            return vec![];
        }
        let fixed_axis = axis.len() >= 2 && axis[1] > axis[0];
        let map_axis_y = |value: f64| -> f32 {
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
        };

        // Fast unreduced path when total vertices fit within `width`.
        if arch_bins.len() * 4 + raw_len <= width {
            let (mut arch_t, mut arch_y) = if arch_bins.is_empty() {
                (Vec::new(), Vec::new())
            } else {
                c.archive.vertices(left, right)
            };
            let (t_slice, y_slice) = if arch_t.is_empty() {
                (&ts[a..b], &c.y[a..b])
            } else {
                arch_t.extend_from_slice(&ts[a..b]);
                arch_y.extend_from_slice(&c.y[a..b]);
                (arch_t.as_slice(), arch_y.as_slice())
            };
            if t_slice.is_empty() {
                return vec![];
            }
            let inv_span = 1.0 / span;
            if fixed_axis {
                return t_slice
                    .iter()
                    .zip(y_slice)
                    .map(|(&time, &value)| Point {
                        x: ((time - left) * inv_span) as f32,
                        y: map_axis_y(value),
                    })
                    .collect();
            }
            let low = y_slice.iter().copied().fold(f64::INFINITY, f64::min);
            let high = y_slice.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            return t_slice
                .iter()
                .zip(y_slice)
                .map(|(&time, &value)| Point {
                    x: ((time - left) * inv_span) as f32,
                    y: if high > low {
                        (0.94 - 0.88 * (value - low) / (high - low)) as f32
                    } else {
                        0.5
                    },
                })
                .collect();
        }

        let inv_span = 1.0 / span;
        if fixed_axis {
            let mut out = Vec::with_capacity(width.saturating_mul(2));
            self.stream_reduced(c, ts, arch_bins, (a, b), (left, span, width), |time, value| {
                out.push(Point {
                    x: ((time - left) * inv_span) as f32,
                    y: map_axis_y(value),
                });
            });
            return out;
        }
        let mut out_t = Vec::with_capacity(width.saturating_mul(2));
        let mut out_y = Vec::with_capacity(width.saturating_mul(2));
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        self.stream_reduced(c, ts, arch_bins, (a, b), (left, span, width), |time, value| {
            out_t.push(time);
            out_y.push(value);
            low = low.min(value);
            high = high.max(value);
        });
        out_t
            .iter()
            .zip(&out_y)
            .map(|(&time, &value)| Point {
                x: ((time - left) * inv_span) as f32,
                y: if high > low {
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
        let ts = c.times(&self.shared_t);
        let i = ts.partition_point(|&t| t < target);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter(|&j| j < ts.len() && ts[j] >= left && ts[j] <= left + span)
            .min_by(|&a, &b| (ts[a] - target).abs().total_cmp(&(ts[b] - target).abs()))
            .map(|j| format!("{:.6} s   ·   {}", ts[j], c.y[j]))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn svd_write_width_and_alignment() {
        for (addr, bits, value, expected) in [
            (u32::MAX, 8, 255, vec![255]),
            (u32::MAX - 1, 16, 0x1234, vec![0x34, 0x12]),
            (u32::MAX - 3, 32, u32::MAX, vec![255; 4]),
        ] {
            assert_eq!(super::svd_write_bytes(addr, value, bits).unwrap(), expected);
        }
        for (addr, value, bits) in [
            (1, 0, 16), (2, 0, 32), (u32::MAX, 0, 32), (0, 256, 8),
            (0, 65536, 16), (0, 0, 0), (0, 0, 24), (0, 0, 64),
        ] {
            assert!(super::svd_write_bytes(addr, value, bits).is_err());
        }
    }

    use super::*;

    fn assert_disconnect_finished(rec: &mut Recording) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while rec.disconnect_pending() {
            assert!(std::time::Instant::now() < deadline, "驱动释放超时");
            std::thread::yield_now();
        }
        assert_eq!(rec.finish_disconnect(), "");
    }

    #[test]
    fn ui_disconnect_does_not_wait_for_poll_and_guards_reconnect() {
        use crate::stream::Stream;
        use std::{sync::mpsc, time::Duration};

        let limit = Duration::from_secs(3);
        let (entered, polling) = mpsc::sync_channel(1);
        let (release, gate) = mpsc::sync_channel(1);
        let stream = Stream::hardware_paced_with_start(
            move |_| {
                entered.send(()).unwrap();
                gate.recv_timeout(limit).unwrap();
                Ok(vec![42.])
            },
            |_| unreachable!(),
            1.,
            true,
        );
        let mut rec = Recording::streaming(vec!["x".into()], stream);
        let project = r#"{"profile":{"watch":[]},"symbols":[]}"#;
        polling.recv_timeout(limit).unwrap();
        assert!(rec.live() && rec.is_hardware());
        assert_eq!(rec.swd_blocks(), 1);

        rec.disconnect_from_ui();
        assert!(!rec.live() && !rec.is_hardware() && !rec.paused());
        assert!(rec.names().is_empty());
        assert_eq!(rec.swd_blocks(), 0);
        assert!(rec.disconnect_pending());
        assert_eq!(rec.finish_disconnect(), "pending");

        rec.disconnect_from_ui();
        assert!(rec.disconnect_pending());
        assert!(rec
            .connect_in_place("demo", project, 4000, 1., true, false)
            .is_err());
        assert!(!rec.live());
        assert_eq!(rec.finish_disconnect(), "pending");

        release.send(()).unwrap();
        assert_eq!(
            polling.recv_timeout(limit),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        assert_disconnect_finished(&mut rec);
        rec.connect_in_place("demo", project, 4000, 1., true, false)
            .unwrap();
        assert!(rec.live() && !rec.is_hardware());
    }

    #[test]
    fn ui_disconnect_resumes_paused_mcu_before_worker_exit() {
        use crate::stream::{ProbeOp, Stream};
        use std::{sync::mpsc, time::Duration};

        let limit = Duration::from_secs(3);
        let (events, observed) = mpsc::sync_channel(2);
        let (release, gate) = mpsc::sync_channel(1);
        let stream = Stream::hardware_paced_with_start(
            |_| unreachable!(),
            move |op| match op {
                ProbeOp::Halt { reply } => {
                    events.send("halt").unwrap();
                    reply.send(Ok(())).unwrap();
                }
                ProbeOp::Resume { reply } => {
                    events.send("resume").unwrap();
                    gate.recv_timeout(limit).unwrap();
                    reply.send(Ok(())).unwrap();
                }
                _ => unreachable!(),
            },
            1.,
            false,
        );
        let mut rec = Recording::streaming(vec![], stream);
        rec.set_paused(true).unwrap();
        assert!(rec.paused());
        assert_eq!(observed.recv_timeout(limit).unwrap(), "halt");

        rec.disconnect_from_ui();
        assert!(!rec.live() && !rec.paused());
        assert_eq!(observed.recv_timeout(limit).unwrap(), "resume");
        assert_eq!(rec.finish_disconnect(), "pending");

        release.send(()).unwrap();
        assert_eq!(
            observed.recv_timeout(limit),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        assert_disconnect_finished(&mut rec);
    }

    #[test]
    fn disconnect_isolates_late_hex_results_and_discards_queued_reads() {
        use crate::stream::{ProbeOp, Stream};
        use std::{sync::mpsc, time::Duration};
        let (entered, reads) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let limit = Duration::from_secs(3);
        let stream = Stream::hardware_paced_with_start(
            |_| unreachable!(),
            move |op| {
                if let ProbeOp::ReadMemAsync { addr, done, .. } = op {
                    entered.send(addr).unwrap();
                    if addr == 0x2000_0000 {
                        gate.recv_timeout(limit).unwrap();
                    }
                    done(Ok(vec![0xab]));
                }
            },
            1.,
            false,
        );
        let mut rec = Recording::streaming(vec![], stream);
        let old = rec.hex_cache.clone();
        rec.read_raw_hex(0x2000_0000, 1);
        assert_eq!(reads.recv_timeout(limit).unwrap(), 0x2000_0000);
        rec.read_raw_hex(0x2000_0001, 1);
        rec.disconnect_from_ui();
        assert_eq!(rec.finish_disconnect(), "pending");
        release.send(()).unwrap();
        assert_eq!(reads.recv_timeout(limit), Err(mpsc::RecvTimeoutError::Disconnected));
        assert_eq!(old.lock().unwrap()[&(0x2000_0000, 1)].2, "AB");
        assert!(rec.hex_cache.lock().unwrap().is_empty());
    }

    fn export_csv(rec: &Recording, mode: &str, decimals: u32) -> String {
        let path = std::env::temp_dir().join(format!(
            "ld_csv_{}_{:?}.csv",
            std::process::id(),
            std::thread::current().id()
        ));
        let file = path.to_str().unwrap();
        let rows = rec
            .history_snapshot()
            .export_history_csv_with_options(file, mode, decimals)
            .unwrap();
        assert!(rec.export_history_csv(file).unwrap_err().contains("已存在"));
        let csv = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(rows as usize, csv.lines().count() - 1);
        csv
    }

    #[test]
    fn shadow_before_attach_and_array_history_survive_watch_edit() {
        let mut r = Recording::default();
        r.push_ai("shadow.test", 0.5).unwrap();
        let project = r#"{"profile":{"watch":[{"manual":true,"addr":536870912,"dtype":"f32","name":"vec","count":2}]},"symbols":[]}"#;
        let names = r.connect_in_place("demo", project, 4000, 1., false, true).unwrap();
        assert_eq!(names.last().unwrap(), "shadow.test");
        super::streaming_tests::wait_for(&mut r, |r| r.shared_t.len() > 5);
        let before = r.magnitudes[0].data.y.clone();
        assert!(!before.is_empty());
        r.push_ai("shadow.test", 0.8).unwrap();
        r.update_live_watches(project).unwrap();
        assert_eq!(r.magnitudes[0].data.y, before);
        assert_eq!(r.ai_samples("shadow.test", 0.).unwrap().1, [0.8]);
    }

    #[test]
    fn ai_and_rtt_survive_watch_replacement_and_restart() {
        let mut r = Recording::default();
        let project = r#"{"profile":{"watch":[{"manual":true,"addr":536870912,"dtype":"f32","name":"swd"}]},"symbols":[]}"#;
        r.connect_in_place("demo", project, 4000, 1., false, true)
            .unwrap();
        super::streaming_tests::wait_for(&mut r, |r| r.shared_t.len() > 5);
        let t = r.shared_t.clone();
        r.ingest_rtt_frames(0.02, &[vec![1.]]);
        for i in 0..2048 {
            r.push_ai("ai.ref", i as f64).unwrap();
        }
        r.ingest_rtt_frames(0.04, &[vec![2., 3.]]);
        assert_eq!(t, r.shared_t);
        assert_eq!(r.channels[1].mip.hi2.len(), 2);
        let changed = project.replace("swd", "next");
        assert_eq!(
            r.update_live_watches(&changed).unwrap(),
            ["[模拟] next", "ai.ref", "rtt.ch0", "rtt.ch1"]
        );
        super::streaming_tests::wait_for(&mut r, |r| !r.channels[0].y.is_empty());
        assert_eq!(
            r.channels[0].times(&r.shared_t).len(),
            r.channels[0].y.len()
        );
        assert_eq!(r.at(1, 1.), 2047.);
        assert!(export_csv(&r, "raw", 9).contains("ai.ref,rtt.ch0,rtt.ch1"));
        r.clear_samples();
        r.push_ai("ai.ref", 5.).unwrap();
        r.run(false);
        r.run(true);
        assert!(r.channels[1..]
            .iter()
            .all(|c| !c.synced && c.t_own.is_empty()));
        r.push_ai("ai.ref", 6.).unwrap();
        assert!(r.shared_t.is_empty());
        r.disconnect_in_place();
        assert_eq!(r.probe_count(), 0);
    }

    #[test]
    fn rtt_owned_timestamps_coexist_with_swd_and_reset() {
        let mut r = Recording::read(&b"Index,Time,swd\n0,0,1\n1,1,2"[..]).unwrap();
        let shared = r.shared_t.clone();
        let frames: Vec<_> = (0..2048).map(|i| vec![i as f64, -(i as f64)]).collect();
        r.ingest_rtt_frames(1.5, &frames);
        assert_eq!(r.names(), ["swd", "rtt.ch0", "rtt.ch1"]);
        assert_eq!(r.shared_t, shared);
        assert_eq!(r.channels[0].times(&r.shared_t), shared);
        assert!(r.channels[0].synced);
        for c in &r.channels[1..] {
            assert!(!c.synced);
            assert_eq!(c.t_own.len(), 2048);
            assert!(c.t_own.windows(2).all(|w| w[0] < w[1]));
            assert_eq!(c.mip.lo.len(), 32);
            assert_eq!(c.mip.hi2.len(), 2);
        }
        assert_eq!(r.bounds(1, 1., 0., false), [0., 2047.]);
        assert_eq!(r.bounds(2, 1., 0., true), [-2047., 0.]);
        assert!(!r.scaled_points(2, 80, 1., 0., &[-2047., 0.]).is_empty());
        assert_eq!(r.at(2, 1.), -2047.);
        let csv = export_csv(&r, "raw", 9);
        assert!(csv.starts_with("Index,Time,swd,rtt.ch0,rtt.ch1\n"));
        assert!(csv.ends_with(",2,2047,-2047\n"));
        r.clear_samples();
        assert!(r.shared_t.is_empty());
        assert!(r.channels.iter().all(|c| c.y.is_empty()
            && c.t_own.is_empty()
            && c.mip.lo.is_empty()
            && c.mip.lo2.is_empty()
            && c.extrema.is_none()));
        r.ingest_rtt_frames(0.5, &[vec![4., 5.]]);
        assert_eq!(r.at(1, 1.), 4.);
        assert_eq!(r.channels[1].t_own, [0.5]);
        r.disconnect_in_place();
        assert!(r.names().is_empty());
        assert_eq!(r.rtt_count, 0);
    }

    #[test]
    fn csv_gui_raw_keeps_index_gaps_and_resample_includes_archive() {
        let rec = Recording::read(&b"Index,Time,A\n0,0,1\n4,1,2"[..]).unwrap();
        let raw = export_csv(&rec, "原始采样时间戳", 9);
        assert_eq!(raw, export_csv(&rec, "raw", 9));
        assert!(raw.contains("4,1.000000,2"));
        let mut rec = Recording::default();
        let mut channel = Channel {
            name: "A".into(),
            t_own: (0..1026).map(f64::from).collect(),
            y: (0..1026).map(f64::from).collect(),
            ..Default::default()
        };
        channel.trim(&[], 1024., true);
        rec.channels.push(channel);
        let csv = export_csv(&rec, "等间隔重采样 (Ozone)", 9);
        assert_eq!(csv.lines().count(), 1027);
        assert_eq!(csv.lines().nth(1), Some("0,0.000000,0"));
        assert_eq!(csv.lines().last(), Some("1025,1025.000000,1025"));
    }

    #[test]
    fn csv_raw_merges_timestamps_and_preserves_small_values() {
        let rec = Recording::read(&b"Index,Time,A,B\n0,0,-0,\n1,0.25,,1.23456\n2,1,1.2e-12,4"[..])
            .unwrap();
        let expected = "Index,Time,A,B\n0,0.000000,0,\n1,0.250000,0,1.235\n2,1.000000,1.2e-12,4\n";
        assert_eq!(export_csv(&rec, "raw", 1), expected);
        assert_eq!(export_csv(&rec, "原始采样时间戳", 3), expected);
        assert_eq!(csv_num(1.234567890123456, 15), "1.234567890123456");
    }

    #[test]
    fn csv_resamples_densest_channel_and_holds_left_values() {
        let rec =
            Recording::read(&b"Index,Time,A,B\n0,1,,2.34567\n1,1.125,8,3\n2,1.75,9,4\n3,2,,5"[..])
                .unwrap();
        let expected =
            "Index,Time,A,B\n0,1.000000,8,2.3457\n1,1.333333,8,3\n2,1.666667,8,3\n3,2.000000,9,5\n";
        assert_eq!(export_csv(&rec, "resample", 4), expected);
        assert_eq!(export_csv(&rec, "等间隔重采样 (Ozone)", 4), expected);
        let fast = Recording::read(&b"Index,Time,A\n0,0,1\n1,0.00025,2"[..]).unwrap();
        assert!(export_csv(&fast, "resample", 16).ends_with("1,0.0002500,2\n"));
    }

    #[test]
    fn csv_empty_single_and_zero_span_fall_back_safely() {
        let mut rec = Recording::default();
        assert!(rec
            .export_history_csv_with_options("", "resample", 9)
            .unwrap_err()
            .contains("暂无"));
        rec.channels.push(Channel {
            name: "Y".into(),
            t_own: vec![1.0],
            y: vec![2.0],
            ..Default::default()
        });
        assert_eq!(
            export_csv(&rec, "resample", 9),
            "Index,Time,Y\n0,1.000000,2\n"
        );
        rec.channels[0].t_own.push(1.0);
        rec.channels[0].y.push(3.0);
        assert_eq!(export_csv(&rec, "resample", 9), export_csv(&rec, "raw", 9));
    }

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

    pub(super) fn wait_for(r: &mut Recording, ready: impl Fn(&Recording) -> bool) {
        let start = Instant::now();
        while !ready(r) {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(2));
            r.pump();
        }
    }

    #[test]
    fn rtt_restarts_with_live_capture_without_polluting_swd() {
        let mut r = Recording::streaming(vec!["swd".into()], Stream::spawn(|t| Ok(vec![t])));
        let request = r#"{"op":"poll","config":{"proto":"justfloat","channels":2}}"#;
        wait_for(&mut r, |r| r.end > 0.01);
        let response: serde_json::Value =
            serde_json::from_str(&r.rtt_request("test", request)).unwrap();
        assert_eq!(response["names"][2], "rtt.ch1");
        wait_for(&mut r, |r| r.end > 0.02);
        assert_eq!(r.channels[0].y, r.shared_t);
        assert_eq!(r.channels[1].y.len(), 1);
        r.run(false);
        r.run(true);
        assert!(r.rtt_last.is_none());
        assert!(r.channels[1].t_own.is_empty());
        assert!(!r.channels[1].synced);
        r.rtt_request("test", request);
        assert_eq!(r.channels[1].y.len(), 1);
        assert!(r.at(2, 1.).is_finite());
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
        assert_eq!(replay.channels[0].y.len() as u64, total);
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
        assert_eq!(
            r.channel(2).unwrap().times(&r.shared_t),
            r.channels[0].times(&r.shared_t)
        );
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
            let idx = r.push_shared_t(end + i as f64);
            let origin = r.shared_t_origin;
            r.channels[0].push_at(end + i as f64, i as f64, &r.shared_t, origin, idx);
        }
        r.channels[0].trim(&r.shared_t, end + 1500., true);
        r.compact_shared_t();
        assert!(r.archive_end() > 0.);
        r.run(true);
        assert_eq!(r.archive_end(), 0.);
        assert!(r.channels[0].y.is_empty());
        wait_for(&mut r, |r| r.channels[0].y.len() > 2);
        assert!(r.channels[0].times(&r.shared_t)[0] < end);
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
    r.channels[0].set_owned_samples(
        vec![0., 1., 2., 2.25, 2.5, 2.75, 3.],
        vec![0.; 7],
    );
    assert_eq!(r.rate(), 4.);
    r.channels[0].set_owned_samples(vec![1., 1.], vec![0.; 2]);
    assert_eq!(r.rate(), 0.);
}

#[test]
fn synchronized_workspace_uses_latest_sample_at_or_before_cursor() {
    let mut r = Recording::demo();
    for (i, c) in r.channels.iter_mut().enumerate() {
        c.set_owned_samples(vec![0., 1., 3., 10.], vec![0., 1. + i as f64, 3., 10.]);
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
    r.channels[0].set_owned_samples(vec![10., 10.1, 11.4, 13., 20.], vec![0., 1., 2., 3., 4.]);
    let samples = r.trail_samples(0, 0.005, 0.3);
    assert_eq!(
        samples.iter().map(|&f| r.at(0, f)).collect::<Vec<_>>(),
        vec![1., 2., 3.]
    );
    assert!(r.trail_samples(0, 0.4, 0.5).is_empty());
    let t: Vec<f64> = (0..=1000).map(|i| 10. + i as f64 / 100.).collect();
    r.channels[0].set_owned_samples(t.clone(), t);
    let points = r.trail_samples(0, 0., 1.);
    assert_eq!(points.len(), 241);
    assert_eq!((points[0], points[240]), (0., 1.));
}

#[test]
fn trail_crosses_archive_boundary_without_future_values() {
    let mut r = Recording::demo();
    r.end = 2.;
    let t: Vec<f64> = (0..=2000).map(|i| i as f64 / 1000.).collect();
    r.channels[0].set_owned_samples(t.clone(), t);
    r.channels[0].trim(&r.shared_t, 1.2, true);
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
    r.channels[0].set_owned_samples(vec![0., 4., 8., 10.], vec![0., 4., 8., 10.]);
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

pub(crate) fn dtype_width(dtype: &str) -> Result<usize, String> {
    match dtype {
        "u8" | "i8" => Ok(1),
        "u16" | "i16" => Ok(2),
        "u32" | "i32" | "f32" => Ok(4),
        "u64" | "i64" | "f64" => Ok(8),
        _ => Err(format!("不支持的写入类型: {dtype}")),
    }
}

pub(crate) fn parse_int_literal(text: &str) -> Result<i128, String> {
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
        i128::from_str_radix(hex, 16).map_err(|_| format!("无效十六进制: {text}"))?
    } else if let Some(bin) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
        i128::from_str_radix(bin, 2).map_err(|_| format!("无效二进制: {text}"))?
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
    let ts = rec.channels[0].times(&rec.shared_t);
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
    assert!(rec.channels[0].y.len() >= 5);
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

#[test]
fn l1_mipmap_preserves_single_sample_and_same_block_spikes() {
    let n = 200_000usize;
    let mut r = Recording::default();
    r.channels.push(Channel::new_synced("sig".into(), 0, 0));
    r.start = 0.0;
    r.end = (n - 1) as f64 / 1000.0;
    for i in 0..n {
        let t = i as f64 / 1000.0;
        // Inject opposing single-sample spikes INSIDE the exact same 64-sample block (block 1000)
        // plus isolated spikes near start and end.
        let v = match i {
            64_010 => -95.0,
            64_011 => 125.0,
            128_050 => 80.0,
            128_040 => -60.0,
            15 => 40.0,
            199_990 => -35.0,
            _ => (t * 0.5).sin(),
        };
        let idx = r.push_shared_t(t);
        r.channels[0].push_at(t, v, &r.shared_t, 0, idx);
    }
    assert!(r.channels[0].synced);
    assert!(r.channels[0].t_own.is_empty());
    assert_eq!(r.channels[0].mip.lo.len(), n / mipmap::MIP_STRIDE);
    assert_eq!(r.shared_mip_t1.len(), n / mipmap::MIP_STRIDE);

    // Full-window bounds via L1 mipmap must match exact global spikes.
    assert_eq!(r.bounds(0, 1.0, 0.0, false), vec![-95.0, 125.0]);
    // Sub-window bounds excluding block 1000 must still catch the [128_040, 128_050] spikes.
    assert_eq!(r.bounds(0, 2.0, 1.0, false), vec![-60.0, 80.0]);

    // Full-window scaled_points at width=1000 (200 samples/px -> uses L1 mipmap!).
    let pts = r.scaled_points(0, 1000, 1.0, 0.0, &[-150.0, 150.0]);
    assert!(pts.len() <= 2000);
    assert!(pts.windows(2).all(|w| w[0].x <= w[1].x));
    // Verify BOTH -95 and +125 from the SAME 64-sample block survived and stayed in order!
    let expected_lo_y = ((150.0 - (-95.0)) / 300.0) as f32;
    let expected_hi_y = ((150.0 - 125.0) / 300.0) as f32;
    let pos_lo = pts
        .iter()
        .position(|p| (p.y - expected_lo_y).abs() < 1e-4)
        .expect("-95 spike preserved");
    let pos_hi = pts
        .iter()
        .position(|p| (p.y - expected_hi_y).abs() < 1e-4)
        .expect("+125 spike preserved");
    assert!(pos_lo < pos_hi, "negative spike at 64010 must precede positive spike at 64011");

    // Verify exact auto-fit points also keep both extrema and monotonicity.
    let auto_pts = r.points(0, 1000, 1.0, 0.0);
    assert!(auto_pts.len() <= 2000);
    assert!(auto_pts.windows(2).all(|w| w[0].x <= w[1].x));
    assert!(auto_pts.iter().any(|p| p.y < 0.061));
    assert!(auto_pts.iter().any(|p| p.y > 0.939));
}

#[test]
fn shared_timestamps_compact_dense_csv_and_staggered_trims() {
    // 1) Dense 10-channel CSV must allocate ZERO per-channel timestamp vectors.
    let mut csv = String::from("Index,Time,c0,c1,c2,c3,c4,c5,c6,c7,c8,c9\n");
    for i in 0..500 {
        let t = i as f64 * 0.001;
        csv.push_str(&format!("{i},{t:.6}"));
        for ch in 0..10 {
            csv.push_str(&format!(",{:.4}", (t * (ch + 1) as f64).sin()));
        }
        csv.push('\n');
    }
    let rec = Recording::read(csv.as_bytes()).unwrap();
    assert_eq!(rec.shared_t.len(), 500);
    assert_eq!(rec.channels.len(), 10);
    for c in &rec.channels {
        assert!(c.synced);
        assert!(c.t_own.is_empty(), "dense channel must not duplicate timestamps");
        assert_eq!(c.t_offset, 0);
        assert_eq!(c.y.len(), 500);
    }

    // 2) Staggered live channels (ch1 added at sample 100) + archive trim + compact_shared_t.
    let mut live = Recording {
        keep_history: true,
        ..Default::default()
    };
    live.channels.push(Channel::new_synced("ch0".into(), 0, 0));
    for i in 0..100 {
        let t = i as f64 * 0.001;
        let idx = live.push_shared_t(t);
        live.channels[0].push_at(t, i as f64, &live.shared_t, live.shared_t_origin, idx);
    }
    // Add ch1 mid-stream at non-multiple-of-64 offset (100).
    let off = live.shared_t.len();
    live.channels
        .push(Channel::new_synced("ch1".into(), off, live.shared_t_origin));
    for i in 100..5000 {
        let t = i as f64 * 0.001;
        let idx = live.push_shared_t(t);
        let orig = live.shared_t_origin;
        live.channels[0].push_at(t, i as f64, &live.shared_t, orig, idx);
        live.channels[1].push_at(t, -(i as f64), &live.shared_t, orig, idx);
    }
    live.end = 4.999;
    // Trim before t = 2.000 (drains ~2000 from ch0 and ~1900 from ch1).
    for c in &mut live.channels {
        c.trim(&live.shared_t, 2.0, true);
    }
    live.compact_shared_t();
    assert_eq!(live.shared_t_origin, 2000);
    assert_eq!(live.shared_t.len(), 3000);
    assert_eq!(live.channels[0].t_offset, 0);
    assert_eq!(live.channels[1].t_offset, 0);
    assert_eq!(live.channels[0].times(&live.shared_t)[0], 2.0);
    assert_eq!(live.channels[1].times(&live.shared_t)[0], 2.0);
    assert_eq!(live.at(0, 1.0), 4999.0);
    assert_eq!(live.at(1, 1.0), -4999.0);
    assert_eq!(live.bounds(0, 1.0, 0.0, false), vec![0.0, 4999.0]);
    assert_eq!(live.bounds(1, 1.0, 0.0, false), vec![-4999.0, -100.0]);
    // Ensure mipmap alignment holds across staggered trim when rendering via scaled_points.
    let p0 = live.scaled_points(0, 20, 1.0, 0.0, &[0.0, 5000.0]);
    let p1 = live.scaled_points(1, 20, 1.0, 0.0, &[-5000.0, 0.0]);
    assert!(!p0.is_empty() && p0.windows(2).all(|w| w[0].x <= w[1].x));
    assert!(!p1.is_empty() && p1.windows(2).all(|w| w[0].x <= w[1].x));
}

#[test]
#[ignore = "performance benchmark on 900k rows x 10 channels (run with --release -- --ignored --nocapture)"]
fn bench_900k_10ch_performance() {
    use std::time::Instant;
    let n_rows = 900_000usize;
    let n_ch = 10usize;
    let width = 1440usize;

    // 1) Raw (uncompressed, e.g. 50 min @ 300 Hz CSV or full RAM session)
    let t_build0 = Instant::now();
    let mut rec_raw = Recording {
        start: 0.0,
        end: (n_rows - 1) as f64 / 300.0,
        ..Default::default()
    };
    rec_raw.shared_t.reserve(n_rows);
    for ch in 0..n_ch {
        let mut c = Channel::new_synced(format!("ch_{ch}"), 0, 0);
        c.y.reserve(n_rows);
        rec_raw.channels.push(c);
    }
    for i in 0..n_rows {
        let t = i as f64 / 300.0;
        let idx = rec_raw.push_shared_t(t);
        for (ch, c) in rec_raw.channels.iter_mut().enumerate() {
            let f = (ch + 1) as f64 * 0.5;
            let v = (t * f).sin() + 0.15 * (t * (f * 7.0)).cos();
            c.push_at(t, v, &rec_raw.shared_t, 0, idx);
        }
    }
    let build_raw_ms = t_build0.elapsed().as_secs_f64() * 1000.0;

    // Measure exact live payload bytes/row for 1, 3, 10 channels (samples + L1 mipmap)
    let bytes_per_row = |k: usize| -> (f64, f64) {
        let shared_t_b = rec_raw.shared_t.len() * std::mem::size_of::<f64>();
        let shared_mip_b = (rec_raw.shared_mip_t1.len() + rec_raw.shared_mip2_t1.len())
            * std::mem::size_of::<f64>();
        let ch_y_b: usize = rec_raw.channels[..k]
            .iter()
            .map(|c| c.y.len() * std::mem::size_of::<f64>() + c.t_own.len() * std::mem::size_of::<f64>())
            .sum();
        let ch_mip_b: usize = rec_raw.channels[..k]
            .iter()
            .map(|c| {
                c.mip.lo.len() * std::mem::size_of::<f64>()
                    + c.mip.hi.len() * std::mem::size_of::<f64>()
                    + c.mip.idx.len() * std::mem::size_of::<u16>()
                    + c.mip.lo2.len() * std::mem::size_of::<f64>()
                    + c.mip.hi2.len() * std::mem::size_of::<f64>()
                    + c.mip.idx2.len() * std::mem::size_of::<u32>()
            })
            .sum();
        (
            (shared_t_b + ch_y_b) as f64 / n_rows as f64,
            (shared_t_b + shared_mip_b + ch_y_b + ch_mip_b) as f64 / n_rows as f64,
        )
    };
    let (b1_raw, b1_tot) = bytes_per_row(1);
    let (b3_raw, b3_tot) = bytes_per_row(3);
    let (b10_raw, b10_tot) = bytes_per_row(10);

    // Warmup + measure full-window (zoom=1.0) and pan (zoom=90.0, ~10k pts) across 10 curves
    let axis = [-2.0, 2.0];
    let measure_frame = |rec: &Recording, zoom: f64, pan: f64, iters: usize| -> (f64, f64, usize) {
        let mut pts_sum = 0usize;
        // Warmup
        for ch in 0..n_ch {
            let _ = rec.bounds(ch, zoom, pan, false);
            pts_sum += rec.scaled_points(ch, width, zoom, pan, &axis).len();
        }
        let mut b_times = Vec::with_capacity(iters);
        let mut p_times = Vec::with_capacity(iters);
        for _ in 0..iters {
            let t0 = Instant::now();
            for ch in 0..n_ch {
                std::hint::black_box(rec.bounds(ch, zoom, pan, false));
            }
            let t1 = Instant::now();
            for ch in 0..n_ch {
                std::hint::black_box(rec.scaled_points(ch, width, zoom, pan, &axis));
            }
            let t2 = Instant::now();
            b_times.push(t1.duration_since(t0).as_secs_f64() * 1000.0);
            p_times.push(t2.duration_since(t1).as_secs_f64() * 1000.0);
        }
        b_times.sort_by(f64::total_cmp);
        p_times.sort_by(f64::total_cmp);
        let mid = iters / 2;
        (b_times[mid], p_times[mid], pts_sum)
    };

    let (raw_full_b, raw_full_p, raw_full_pts) = measure_frame(&rec_raw, 1.0, 0.0, 41);
    let (raw_pan_b, raw_pan_p, raw_pan_pts) = measure_frame(&rec_raw, 90.0, 0.5, 41);

    // 2) Archived live session (900k rows with periodic trim -> archive + last 10s raw)
    let mut rec_arch = Recording {
        keep_history: true,
        start: 0.0,
        end: (n_rows - 1) as f64 / 300.0,
        ..Default::default()
    };
    for ch in 0..n_ch {
        rec_arch
            .channels
            .push(Channel::new_synced(format!("ch_{ch}"), 0, 0));
    }
    for i in 0..n_rows {
        let t = i as f64 / 300.0;
        let idx = rec_arch.push_shared_t(t);
        let orig = rec_arch.shared_t_origin;
        for (ch, c) in rec_arch.channels.iter_mut().enumerate() {
            let f = (ch + 1) as f64 * 0.5;
            let v = (t * f).sin() + 0.15 * (t * (f * 7.0)).cos();
            c.push_at(t, v, &rec_arch.shared_t, orig, idx);
        }
        if i % 3000 == 0 && t > 15.0 {
            let cutoff = t - 10.0;
            for c in &mut rec_arch.channels {
                c.trim(&rec_arch.shared_t, cutoff, true);
            }
            rec_arch.compact_shared_t();
        }
    }
    let (arch_full_b, arch_full_p, arch_full_pts) = measure_frame(&rec_arch, 1.0, 0.0, 41);
    let (arch_pan_b, arch_pan_p, arch_pan_pts) = measure_frame(&rec_arch, 90.0, 0.5, 41);

    // 3) CSV export of all 900k x 10ch
    let csv_path = std::env::temp_dir().join(format!("ld_bench_900k_{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&csv_path);
    let t_csv0 = Instant::now();
    let exported = rec_raw.export_history_csv(csv_path.to_str().unwrap()).unwrap();
    let csv_s = t_csv0.elapsed().as_secs_f64();
    let csv_bytes = std::fs::metadata(&csv_path).unwrap().len();
    let _ = std::fs::remove_file(&csv_path);
    let csv_mib = csv_bytes as f64 / (1024.0 * 1024.0);
    let csv_equiv_119 = csv_s * (119.0 / csv_mib);

    println!("=== BENCH_900K_10CH_RESULTS ===");
    println!("BUILD_RAW_MS={build_raw_ms:.2}");
    println!("BYTES_ROW_1CH_SAMPLES={b1_raw:.2} TOTAL_WITH_MIP={b1_tot:.2}");
    println!("BYTES_ROW_3CH_SAMPLES={b3_raw:.2} TOTAL_WITH_MIP={b3_tot:.2}");
    println!("BYTES_ROW_10CH_SAMPLES={b10_raw:.2} TOTAL_WITH_MIP={b10_tot:.2}");
    println!(
        "RAW_FULL_10CH_MS={:.3} (bounds={raw_full_b:.3} + pts={raw_full_p:.3}, verts={raw_full_pts})",
        raw_full_b + raw_full_p
    );
    println!(
        "RAW_PAN_10CH_MS={:.3} (bounds={raw_pan_b:.3} + pts={raw_pan_p:.3}, verts={raw_pan_pts})",
        raw_pan_b + raw_pan_p
    );
    println!(
        "ARCH_FULL_10CH_MS={:.3} (bounds={arch_full_b:.3} + pts={arch_full_p:.3}, verts={arch_full_pts})",
        arch_full_b + arch_full_p
    );
    println!(
        "ARCH_PAN_10CH_MS={:.3} (bounds={arch_pan_b:.3} + pts={arch_pan_p:.3}, verts={arch_pan_pts})",
        arch_pan_b + arch_pan_p
    );
    println!(
        "CSV_EXPORT_ROWS={exported} SIZE_MIB={csv_mib:.1} TIME_S={csv_s:.3} EQUIV_119MIB_S={csv_equiv_119:.3} MBPS={:.1}",
        csv_mib / csv_s
    );
}

#[test]
fn lossless_retention_honors_archive_compress_and_exact_cache_secs() {
    use crate::stream::Stream;
    let tick = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tick_bg = tick.clone();
    // Simulate a fast stream whose timestamps jump by 0.5s per frame so 60s elapses in milliseconds.
    let mut r = Recording::streaming(
        vec!["wave".into()],
        Stream::spawn(move |_| {
            let n = tick_bg.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(vec![(n as f64 * 0.3).sin()])
        }),
    );
    r.keep_history = true;
    r.set_retention(300.0, false);

    // Push 60 seconds @ 100 Hz (6000 samples > 1024 trim batch threshold) and run pump().
    for i in 0..6000 {
        let t = i as f64 * 0.01;
        let idx = r.push_shared_t(t);
        let orig = r.shared_t_origin;
        r.channels[0].push_at(t, (t * 2.0).sin(), &r.shared_t, orig, idx);
        r.end = t;
    }
    r.run(false);
    let _ = r.pump();
    // Default lossless mode: >10s samples MUST NOT be archived into lossy square-wave buckets!
    assert_eq!(r.archive_end(), 0.0);
    assert_eq!(r.channels[0].y.len(), 6000);

    // Enable archive_compress with exact_cache_secs = 20.0 -> retains last 20s exact, archives older.
    r.set_retention(20.0, true);
    let _ = r.pump();
    assert!(
        r.archive_end() > 38.0 && r.archive_end() <= 40.5,
        "archive_end={}",
        r.archive_end()
    );
    assert!(r.channels[0].y.len() >= 1950 && r.channels[0].y.len() <= 2100);
}

#[test]
fn l2_mipmap_preserves_spikes_and_lossless_old_zoom_on_2m_samples() {
    let n = 2_000_000usize;
    let width = 1440usize;
    // 2_000_000 >= 1440 * 1024 = 1_474_560 -> exercises L2 mipmap path!
    let mut r = Recording {
        keep_history: true,
        start: 0.0,
        end: (n - 1) as f64 / 1000.0,
        ..Default::default()
    };
    r.shared_t.reserve(n);
    let mut ch = Channel::new_synced("sig".into(), 0, 0);
    ch.y.reserve(n);
    r.channels.push(ch);

    for i in 0..n {
        let t = i as f64 / 1000.0;
        // Inject opposing single-sample spikes INSIDE the same 1024-sample L2 block near t=2.0s
        // (1998s in the past!) plus another spike near t=1000.0s.
        let v = match i {
            2_050 => -180.0,
            2_051 => 240.0,
            1_000_500 => -90.0,
            _ => (t * 3.0).sin(),
        };
        let idx = r.push_shared_t(t);
        r.channels[0].push_at(t, v, &r.shared_t, 0, idx);
    }
    assert_eq!(r.channels[0].mip.lo2.len(), n / mipmap::MIP2_STRIDE);
    assert_eq!(r.shared_mip2_t1.len(), n / mipmap::MIP2_STRIDE);
    assert_eq!(r.bounds(0, 1.0, 0.0, false), vec![-180.0, 240.0]);

    // 1) Full-window L2 rendering must preserve BOTH opposing spikes in exact chronological order.
    let pts = r.scaled_points(0, width, 1.0, 0.0, &[-300.0, 300.0]);
    assert!(pts.len() <= width * 2);
    assert!(pts.windows(2).all(|w| w[0].x <= w[1].x));
    let expected_lo_y = ((300.0 - (-180.0)) / 600.0) as f32;
    let expected_hi_y = ((300.0 - 240.0) / 600.0) as f32;
    let pos_lo = pts
        .iter()
        .position(|p| (p.y - expected_lo_y).abs() < 1e-4)
        .expect("-180 L2 spike preserved");
    let pos_hi = pts
        .iter()
        .position(|p| (p.y - expected_hi_y).abs() < 1e-4)
        .expect("+240 L2 spike preserved");
    assert!(pos_lo < pos_hi, "L2 negative spike must precede positive spike");

    // 2) Deep zoom (zoom = 200_000 -> 10 ms span!) onto the old t=2.05s segment must return
    // exact lossless original raw samples (zero archive square-wave distortion).
    let zoom = 200_000.0;
    let total = r.duration();
    let span = total / zoom;
    let target_left = 2.045;
    let pan = (target_left - r.start) / (total - span);
    let zoomed = r.scaled_points(0, width, zoom, pan, &[-300.0, 300.0]);
    assert!(zoomed.len() >= 9 && zoomed.len() <= 12, "len={}", zoomed.len());
    assert!(zoomed.iter().any(|p| (p.y - expected_lo_y).abs() < 1e-4));
    assert!(zoomed.iter().any(|p| (p.y - expected_hi_y).abs() < 1e-4));
}

#[test]
#[ignore = "benchmark 5M lossless rows x 4ch and 10ch with L1+L2 mipmap (run with --release -- --ignored --nocapture)"]
fn bench_5m_lossless_l2_performance() {
    use std::time::Instant;
    let n_rows = 5_000_000usize;
    let n_ch = 10usize;
    let width = 1440usize;
    let t_build0 = Instant::now();
    let mut rec = Recording {
        keep_history: true,
        start: 0.0,
        end: (n_rows - 1) as f64 / 2000.0, // 2500s (~41.7 min) @ 2000 Hz!
        ..Default::default()
    };
    rec.shared_t.reserve(n_rows);
    for ch in 0..n_ch {
        let mut c = Channel::new_synced(format!("ch_{ch}"), 0, 0);
        c.y.reserve(n_rows);
        rec.channels.push(c);
    }
    for i in 0..n_rows {
        let t = i as f64 / 2000.0;
        let idx = rec.push_shared_t(t);
        for (ch, c) in rec.channels.iter_mut().enumerate() {
            let f = (ch + 1) as f64 * 0.5;
            let v = (t * f).sin() + 0.1 * (t * f * 11.0).cos();
            c.push_at(t, v, &rec.shared_t, 0, idx);
        }
    }
    let build_ms = t_build0.elapsed().as_secs_f64() * 1000.0;
    let axis = [-2.0, 2.0];
    let measure = |k: usize, zoom: f64, pan: f64| -> (f64, f64, usize) {
        let mut verts = 0usize;
        for ch in 0..k {
            let _ = rec.bounds(ch, zoom, pan, false);
            verts += rec.scaled_points(ch, width, zoom, pan, &axis).len();
        }
        let iters = 31;
        let mut bt = Vec::with_capacity(iters);
        let mut pt = Vec::with_capacity(iters);
        for _ in 0..iters {
            let t0 = Instant::now();
            for ch in 0..k {
                std::hint::black_box(rec.bounds(ch, zoom, pan, false));
            }
            let t1 = Instant::now();
            for ch in 0..k {
                std::hint::black_box(rec.scaled_points(ch, width, zoom, pan, &axis));
            }
            let t2 = Instant::now();
            bt.push(t1.duration_since(t0).as_secs_f64() * 1000.0);
            pt.push(t2.duration_since(t1).as_secs_f64() * 1000.0);
        }
        bt.sort_by(f64::total_cmp);
        pt.sort_by(f64::total_cmp);
        (bt[iters / 2], pt[iters / 2], verts)
    };
    let (b10_full, p10_full, v10_full) = measure(10, 1.0, 0.0);
    let (b10_mid, p10_mid, v10_mid) = measure(10, 5.0, 0.25); // 1M visible -> L1
    let (b10_zoom, p10_zoom, v10_zoom) = measure(10, 2500.0, 0.01); // 1s old lossless detail!
    let ram_mib = rec.raw_sample_bytes() as f64 / (1024.0 * 1024.0);
    println!("=== BENCH_5M_LOSSLESS_L2 ===");
    println!("ROWS={n_rows} CH={n_ch} BUILD_MS={build_ms:.1} RAW_RAM_MIB={ram_mib:.1}");
    println!(
        "FULL_5M_10CH_L2_MS={:.3} (bounds={b10_full:.3} + pts={p10_full:.3}, verts={v10_full})",
        b10_full + p10_full
    );
    println!(
        "VIEW_1M_10CH_L1_MS={:.3} (bounds={b10_mid:.3} + pts={p10_mid:.3}, verts={v10_mid})",
        b10_mid + p10_mid
    );
    println!(
        "OLD_1S_ZOOM_10CH_RAW_MS={:.3} (bounds={b10_zoom:.3} + pts={p10_zoom:.3}, verts={v10_zoom})",
        b10_zoom + p10_zoom
    );
}

#[test]
fn demo_watch_boundaries_and_repeated_reconnects() {
    use serde_json::json;
    let plan = |n: usize| {
        let watch: Vec<_> = (0..n).step_by(64).map(|i| json!({
            "name":format!("A{i}"), "manual":true, "addr":0x20000000 + 4*i,
            "dtype":"f32", "count":(n-i).min(64)
        })).collect();
        json!({"profile":{"target":{"device":"STM32F407IG"},"watch":watch},"symbols":[]}).to_string()
    };
    let mut rec = Recording::default();
    let small = plan(1);
    rec.connect_in_place("demo", &small, 2000, 1., true, false).unwrap();
    for n in [1, 16, 63, 64, 65, 80, 256, 480, 1024] {
        assert_eq!(rec.update_live_watches(&plan(n)).unwrap().len(), n);
    }
    assert!(rec.update_live_watches(&plan(1025)).is_err());
    assert_eq!(rec.names().len(), 1024);
    let mut invalid: serde_json::Value = serde_json::from_str(&small).unwrap();
    for n in [65, u64::MAX] {
        invalid["profile"]["watch"][0]["count"] = json!(n);
        assert!(rec.update_live_watches(&invalid.to_string()).is_err());
    }
    rec.disconnect_in_place();
    let plans: Vec<_> = (0..=10).map(plan).collect();
    for _ in 0..100 {
        rec.connect_in_place("demo", &small, 2000, 1., true, false).unwrap();
        rec.run(true);
        for (i, plan) in plans.iter().enumerate() {
            assert_eq!(rec.update_live_watches(plan).unwrap().len(), i);
        }
        rec.run(false);
        rec.disconnect_in_place();
        assert!(rec.names().is_empty() && !rec.live());
    }
}
