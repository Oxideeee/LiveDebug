use super::{Channel, Recording};
use serde_json::{json, Value};

impl Channel {
    fn xy_samples(&self, shared_t: &[f64], left: f64, end: f64) -> Vec<(f64, f64)> {
        let ts = self.times(shared_t);
        let a = ts
            .partition_point(|&time| time < left)
            .saturating_sub(1);
        let b = ts.partition_point(|&time| time <= end);
        let mut samples = Vec::new();
        if self.archive.end() >= left {
            samples.extend(
                self.archive
                    .range(left, end)
                    .iter()
                    .filter(|bin| bin.last.0 <= end)
                    .map(|bin| bin.last),
            );
        }
        samples.extend(
            ts[a..b]
                .iter()
                .copied()
                .zip(self.y[a..b].iter().copied()),
        );
        samples
    }
    fn latest(&self, shared_t: &[f64], end: f64) -> Option<f64> {
        let ts = self.times(shared_t);
        let i = ts.partition_point(|&t| t <= end);
        if i > 0 {
            Some(ts[i - 1])
        } else {
            self.archive
                .range(f64::NEG_INFINITY, end)
                .iter()
                .rev()
                .find(|b| b.last.0 <= end)
                .map(|b| b.last.0)
        }
    }
}

fn align(x: &Channel, y: &Channel, shared_t: &[f64], end: f64, seconds: f64) -> Vec<[f64; 2]> {
    let (Some(tx), Some(ty)) = (x.latest(shared_t, end), y.latest(shared_t, end)) else {
        return vec![];
    };
    let right = tx.min(ty);
    let left = right - seconds;
    let ys = y.xy_samples(shared_t, left, end);
    if ys.len() < 2 {
        return vec![];
    }
    let mut j = 0;
    let mut points = vec![];
    for (t, u) in x.xy_samples(shared_t, left, right) {
        if t < left || t < ys[0].0 {
            continue;
        }
        while j + 1 < ys.len() && ys[j + 1].0 <= t {
            j += 1;
        }
        let (a, v) = ys[j];
        let value = if t == a {
            v
        } else if let Some(&(b, w)) = ys.get(j + 1) {
            v + (w - v) * (t - a) / (b - a)
        } else {
            continue;
        };
        if u.is_finite() && value.is_finite() {
            points.push([u, value]);
        }
    }
    points
}

impl Recording {
    pub fn xy(&self, request: &str) -> String {
        self.trajectory(&serde_json::from_str(request).unwrap_or_default())
            .unwrap_or(Value::Null)
            .to_string()
    }
    fn trajectory(&self, q: &Value) -> Option<Value> {
        let x = self.channel(q["x"].as_u64()? as usize)?;
        let y = self.channel(q["y"].as_u64()? as usize)?;
        let end = q["end"].as_f64()?;
        let duration = q["win_secs"].as_f64()?.clamp(0.2, 600.);
        let width = q["width"].as_f64()?.max(1.);
        let height = q["height"].as_f64()?.max(1.);
        let mut points = align(x, y, &self.shared_t, end, duration);
        if points.len() < 2 {
            return None;
        }
        let mut ranges = [[0.; 2]; 2];
        for (k, key) in ["x", "y"].iter().enumerate() {
            let scale = q[format!("{key}scale")].as_f64().unwrap_or(1.);
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for p in &mut points {
                p[k] *= scale;
                lo = lo.min(p[k]);
                hi = hi.max(p[k]);
            }
            if q["lock_bounds"] == true {
                lo = q[format!("{key}min")].as_f64()?;
                hi = q[format!("{key}max")].as_f64()?;
                if hi <= lo {
                    hi = lo + 1.;
                }
            } else {
                if hi - lo < 1e-9 {
                    lo -= 0.5;
                    hi += 0.5;
                }
                let pad = (hi - lo) * 0.08;
                lo -= pad;
                hi += pad;
            }
            if !(hi - lo).is_finite() || hi <= lo {
                return None;
            }
            ranges[k] = [lo, hi];
        }
        let [[mut l, mut r], [mut b, mut t]] = ranges;
        if q["equal_aspect"] == true {
            let units = ((r - l) / width).max((t - b) / height);
            let dx = (units * width - (r - l)) * 0.5;
            let dy = (units * height - (t - b)) * 0.5;
            l -= dx;
            r += dx;
            b -= dy;
            t += dy;
        }
        let head = *points.last()?;
        let mut pixels: Vec<[f64; 2]> = vec![];
        for (i, [u, v]) in points.iter().enumerate() {
            let px = (u - l) / (r - l) * width;
            let py = (t - v) / (t - b) * height;
            if i + 1 == points.len()
                || pixels
                    .last()
                    .is_none_or(|p| (px - p[0]).hypot(py - p[1]) >= 1.35)
            {
                pixels.push([px, py]);
            }
        }
        if pixels.len() > 650 {
            pixels = (0..650)
                .map(|i| pixels[i * (pixels.len() - 1) / 649])
                .collect();
        }
        Some(
            json!({"bounds":[l,r,b,t],"points":pixels,"head":head,"archived":self.archive_end()>0. && end-duration<self.archive_end()}),
        )
    }
}

#[test]
fn sparse_trajectory_interpolates_without_future_samples() {
    let r = Recording::read(&b"Index,Time,x,y\n0,0,0,2\n1,1,1,\n2,2,2,6\n3,3,3,\n4,4,4,10\n"[..])
        .unwrap();
    let x = &r.channels[0];
    let y = &r.channels[1];
    assert_eq!(align(x, y, &r.shared_t, 3., 4.), [[0., 2.], [1., 4.], [2., 6.]]);
    assert_eq!(align(x, y, &r.shared_t, 4., 1.), [[3., 8.], [4., 10.]]);
    let data=r.trajectory(&json!({"x":0,"y":1,"end":4,"win_secs":4,"width":200,"height":100,"equal_aspect":true,"yscale":0.5})).unwrap();
    assert_eq!(data["head"], json!([4., 5.]));
    let limits = &data["bounds"];
    let span = |i: usize| limits[i + 1].as_f64().unwrap() - limits[i].as_f64().unwrap();
    assert!((span(0) / span(2) - 2.).abs() < 1e-9);
}
