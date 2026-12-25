use super::{Channel, Recording};

impl Channel {
    fn intersection(&self, shared_t: &[f64], t: f64, style: &str) -> f64 {
        let ts = self.times(shared_t);
        let i = ts.partition_point(|&time| time < t);
        if i == 0 {
            if let Some(v) = self.archive.before(t) {
                return v;
            }
            return self.y.first().copied().unwrap_or(f64::NAN);
        }
        let left = self.y[i - 1];
        if i == ts.len() || style == "阶跃" {
            return left;
        }
        let right = self.y[i];
        let dt = ts[i] - ts[i - 1];
        let dx = t - ts[i - 1];
        match style {
            "折线" if dt > 1e-12 => left + (right - left) * (dx / dt),
            "折线" => right,
            _ if dx <= ts[i] - t => left,
            _ => right,
        }
    }
}

impl Recording {
    pub fn intersection(&self, channel: usize, t: f64, style: &str) -> f64 {
        self.channel(channel)
            .map_or(f64::NAN, |c| c.intersection(&self.shared_t, t, style))
    }

    // The first eight fields are in channel units. Count is last and is never Q-scaled.
    pub fn interval(&self, channel: usize, a: f64, b: f64, style: &str) -> Vec<f64> {
        let Some(c) = self.channel(channel) else {
            return vec![];
        };
        let ts = c.times(&self.shared_t);
        if !a.is_finite() || !b.is_finite() || ts.is_empty() {
            return vec![];
        }
        let begin = ts.partition_point(|&t| t < a.min(b));
        let end = ts.partition_point(|&t| t <= a.max(b));
        let va = c.intersection(&self.shared_t, a, style);
        let vb = c.intersection(&self.shared_t, b, style);
        let mut count = 0usize;
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut sum, mut squares, mut scale) = (0., 0., 0_f64);
        for bin in c
            .archive
            .range(a.min(b), a.max(b))
            .iter()
            .filter(|bin| bin.last.0 <= a.max(b))
        {
            count += bin.count;
            low = low.min(bin.low.1);
            high = high.max(bin.high.1);
            let next = scale.max(bin.rms);
            if next > 0. {
                let ratio = scale / next;
                let weight = bin.count as f64;
                squares = squares * ratio * ratio + weight * (bin.rms / next).powi(2);
                sum = sum * ratio + weight * (bin.mean / next);
                scale = next;
            }
        }
        // Keep the sum of squares in units of the largest magnitude seen.
        for samples in [&c.y[begin..end], &[va, vb][..]] {
            for &v in samples.iter().filter(|v| v.is_finite()) {
                count += 1;
                low = low.min(v);
                high = high.max(v);
                if v.abs() > scale {
                    let ratio = scale / v.abs();
                    squares *= ratio * ratio;
                    sum *= ratio;
                    scale = v.abs();
                }
                if scale > 0. {
                    let x = v / scale;
                    sum += x;
                    squares += x * x;
                }
            }
            if count > 0 {
                break;
            }
        }
        if count == 0 {
            return vec![];
        }
        let n = count as f64;
        vec![
            va,
            vb,
            vb - va,
            scale * (sum / n),
            scale * (squares / n).sqrt(),
            high - low,
            low,
            high,
            n,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_and_reversed_interval() {
        let r = Recording::read(&b"Index,Time,x\n0,0,-4\n1,1,2\n2,2,8\n3,4,0\n"[..]).unwrap();
        for (style, a, b) in [("阶跃", 8., -4.), ("折线", 4., 2.), ("散点", 8., 2.)] {
            let row = r.interval(0, 3., 1., style);
            assert_eq!(row, [a, b, b - a, 5., 34_f64.sqrt(), 6., 2., 8., 2.]);
        }
        assert_eq!(
            r.interval(0, 1.25, 1.75, "折线"),
            [3.5, 6.5, 3., 5., 27.25_f64.sqrt(), 3., 3.5, 6.5, 2.]
        );
        assert!(r.interval(1, 0., 1., "折线").is_empty());
    }

    #[test]
    fn repeated_times_empty_and_large_samples() {
        let mut r =
            Recording::read(&b"Index,Time,x\n0,0,1\n1,1,2\n2,1,4\n3,2,1e250\n"[..]).unwrap();
        assert_eq!(r.interval(0, 1., 1., "阶跃")[6..], [2., 4., 2.]);
        assert_eq!(r.interval(0, 2., 2., "折线")[4], 1e250);
        r.channels[0].y.fill(f64::NAN);
        assert!(r.interval(0, 0., 2., "散点").is_empty());
    }
}
