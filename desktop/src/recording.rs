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
            start: 0.,
            end: 0.001,
        }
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
