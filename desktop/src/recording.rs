use crate::{envelope, ffi::Point};

#[derive(Default)]
struct Channel {
    extrema: Option<(f64, f64)>,
    name: String,
    t: Vec<f64>,
    y: Vec<f64>,
}

#[derive(Default)]
pub struct Recording {
    capture: Option<Capture>,
    trail_history: f64,
    stream: Option<crate::stream::Stream>,
    channels: Vec<Channel>,
    start: f64,
    end: f64,
}

struct Capture {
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
    pub fn record(&mut self, path: &str) -> csv::Result<()> {
        let mut writer = csv::Writer::from_writer(std::fs::File::create_new(path)?);
        writer.write_record(
            ["Index", "Time"]
                .into_iter()
                .chain(self.channels.iter().map(|c| c.name.as_str())),
        )?;
        writer.flush()?;
        self.capture = Some(Capture {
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
    pub fn at(&self, index: usize, fraction: f64) -> f64 {
        let Some(c) = self.channels.get(index) else {
            return f64::NAN;
        };
        // Negative fractions access the trail before the visible window.
        let t =
            (self.start + self.duration() * fraction.min(1.)).max(self.start - self.trail_history);
        let i = c.t.partition_point(|&time| time <= t);
        if i == 0 {
            return f64::NAN;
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
    pub fn live(&self) -> bool {
        self.stream.is_some()
    }
    pub fn run(&mut self, enabled: bool) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        if enabled && !stream.running && stream.error.is_empty() {
            for c in &mut self.channels {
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
                        stream.error = format!("CSV: {e}");
                        break;
                    }
                    self.end = t.max(0.001);
                    self.start = (self.end - 10.).max(0.);
                    for (channel, value) in self.channels.iter_mut().zip(y) {
                        if value.is_finite() {
                            let (lo, hi) = channel.extrema.unwrap_or((value, value));
                            channel.extrema = Some((lo.min(value), hi.max(value)));
                        }
                        channel.t.push(t);
                        channel.y.push(value);
                    }
                }
                Err(e) => {
                    stream.error = e;
                    stream.running = false;
                }
                _ => {}
            }
        }
        for c in &mut self.channels {
            let n =
                c.t.partition_point(|&t| t < self.start - self.trail_history);
            if n >= 1024 {
                c.t.drain(..n);
                c.y.drain(..n);
            }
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
                    extrema: None,
                    name: name.into(),
                    t,
                    y,
                }
            })
            .collect();
        Self {
            capture: None,
            trail_history: 0.,
            stream: None,
            channels,
            start: 0.,
            end: 10.,
        }
    }

    pub fn read(reader: impl std::io::Read) -> Result<Self, Box<dyn std::error::Error>> {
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
            for (c, cell) in channels.iter_mut().zip(row.iter().skip(2)) {
                if cell.trim().is_empty() {
                    continue;
                }
                let value: f64 = cell.trim().parse()?;
                if !value.is_finite() {
                    return Err("non-finite value".into());
                }
                let (lo, hi) = c.extrema.unwrap_or((value, value));
                c.extrema = Some((lo.min(value), hi.max(value)));
                c.t.push(t);
                c.y.push(value);
            }
        }
        channels.retain(|c| !c.t.is_empty());
        if channels.is_empty() || end <= start || !(end - start).is_finite() {
            return Err("no usable time range".into());
        }
        Ok(Self {
            capture: None,
            trail_history: 0.,
            stream: None,
            channels,
            start,
            end,
        })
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
        let Some(c) = self.channels.get(channel) else {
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
        let (lo, hi) = c.y[a..b]
            .iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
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
        let Some(c) = self.channels.get(channel) else {
            return vec![];
        };
        if width == 0 {
            return vec![];
        }
        let (left, span) = self.window(zoom, pan);
        let a = c.t.partition_point(|&t| t < left);
        let b = c.t.partition_point(|&t| t <= left + span);
        if b <= a {
            return vec![];
        }
        let (t, y) = (&c.t[a..b], &c.y[a..b]);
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
        let Some(c) = self.channels.get(channel) else {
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
    fn restart_discards_queued_frames_and_stop_freezes() {
        let mut r = Recording::streaming(vec!["clock".into()], Stream::spawn(|t| Ok(vec![t])));
        wait_for(&mut r, |r| r.end > 0.02);
        r.run(false);
        let end = r.end;
        std::thread::sleep(Duration::from_millis(10));
        r.pump();
        assert_eq!(r.end, end);
        r.run(true);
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
