use crate::{envelope, ffi::Point};

#[derive(Default)]
struct Channel {
    name: String,
    t: Vec<f64>,
    y: Vec<f64>,
}

pub struct Recording {
    channels: Vec<Channel>,
    start: f64,
    end: f64,
}

impl Recording {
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
                    name: name.into(),
                    t,
                    y,
                }
            })
            .collect();
        Self {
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
                c.t.push(t);
                c.y.push(value);
            }
        }
        channels.retain(|c| !c.t.is_empty());
        if channels.is_empty() || end <= start || !(end - start).is_finite() {
            return Err("no usable time range".into());
        }
        Ok(Self {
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

    pub fn points(&self, channel: usize, width: usize, zoom: f64, pan: f64) -> Vec<Point> {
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
                y: if high > low {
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
