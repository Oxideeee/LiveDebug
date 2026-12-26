use super::Channel;

const LIMIT: usize = 16_000;
#[derive(Clone, Copy)]
pub(super) struct Bucket {
    pub first: (f64, f64),
    pub last: (f64, f64),
    pub low: (f64, f64),
    pub high: (f64, f64),
    pub count: usize,
    pub mean: f64,
    pub rms: f64,
}

impl Bucket {
    fn sample(t: f64, v: f64) -> Self {
        Self {
            first: (t, v),
            last: (t, v),
            low: (t, v),
            high: (t, v),
            count: 1,
            mean: v,
            rms: v.abs(),
        }
    }
    fn merge(&mut self, next: Self) {
        let count = self.count + next.count;
        let a = self.count as f64 / count as f64;
        let b = next.count as f64 / count as f64;
        self.mean = self.mean * a + next.mean * b;
        self.rms = (self.rms * a.sqrt()).hypot(next.rms * b.sqrt());
        self.count = count;
        if next.low.1 < self.low.1 {
            self.low = next.low
        }
        if next.high.1 > self.high.1 {
            self.high = next.high
        }
        self.last = next.last;
    }
}

#[derive(Clone, Default)]
pub(super) struct Archive {
    bins: Vec<Bucket>,
    level: u32,
}

impl Archive {
    fn append(&mut self, t: f64, v: f64) {
        if !v.is_finite() {
            return;
        }
        let incoming = Bucket::sample(t, v);
        if let Some(tail) = self.bins.last_mut() {
            if tail.count < (4usize << self.level) {
                tail.merge(incoming);
                return;
            }
        }
        // Increase the incoming batch size too, so early history keeps its resolution.
        if self.bins.len() == LIMIT {
            for j in 0..LIMIT / 2 {
                let mut pair = self.bins[2 * j];
                pair.merge(self.bins[2 * j + 1]);
                self.bins[j] = pair;
            }
            self.bins.truncate(LIMIT / 2);
            self.level += 1;
        }
        self.bins.push(incoming);
    }
    pub fn before(&self, t: f64) -> Option<f64> {
        let i = self.bins.partition_point(|b| b.first.0 <= t);
        let b = self.bins.get(i.checked_sub(1)?)?;
        [b.first, b.low, b.high, b.last]
            .into_iter()
            .filter(|p| p.0 <= t)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|p| p.1)
    }
    pub fn end(&self) -> f64 {
        self.bins.last().map_or(0., |b| b.last.0)
    }
    pub fn range(&self, left: f64, right: f64) -> &[Bucket] {
        let i = self.bins.partition_point(|b| b.last.0 < left);
        let j = self.bins.partition_point(|b| b.first.0 <= right);
        &self.bins[i..j.max(i)]
    }
    pub fn vertices(&self, left: f64, right: f64) -> (Vec<f64>, Vec<f64>) {
        let mut times = vec![];
        let mut values = vec![];
        for bin in self.range(left, right) {
            let mut points = [bin.first, bin.low, bin.high, bin.last];
            points.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (t, v) in points {
                if t >= left
                    && t <= right
                    && (times.last() != Some(&t) || values.last() != Some(&v))
                {
                    times.push(t);
                    values.push(v);
                }
            }
        }
        (times, values)
    }
}

impl Channel {
    pub(super) fn trim(&mut self, shared_t: &[f64], cutoff: f64, archive: bool) {
        let ts: &[f64] = if self.synced {
            &shared_t[self.t_offset..self.t_offset + self.y.len()]
        } else {
            &self.t_own
        };
        let n = ts.partition_point(|&t| t < cutoff);
        if n < 1024 {
            return;
        }
        if archive {
            for (&t, &v) in ts[..n].iter().zip(&self.y[..n]) {
                self.archive.append(t, v)
            }
        }
        self.y.drain(..n);
        self.mip.trim_front(n, &self.y);
        if self.synced {
            self.t_offset += n;
        } else {
            self.t_own.drain(..n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Recording;
    #[test]
    fn multiple_compactions_keep_spike_timing_and_weighted_stats() {
        let mut c = Channel::default();
        for i in 0..=300_000 {
            let v = match i {
                2 => -50.,
                3 => 100.,
                299_000 => 10.,
                _ => 0.,
            };
            c.push_owned(i as f64 / 1000., v);
            if i % 1000 == 0 {
                c.trim(&[], i as f64 / 1000. - 10., true)
            }
        }
        assert!(c.archive.level >= 3);
        assert!(c.archive.bins.len() <= LIMIT);
        assert!(c.y.len() <= 11024);
        let mut r = Recording::default();
        r.channels.push(c);
        r.end = 300.;
        assert!(r.archive_end() > 280.);
        assert_eq!(r.bounds(0, 10., 0., false), [-50., 100.]);
        assert_eq!(r.intersection(0, 0.003, "折线"), 100.);
        let points = r.points(0, 1024, 1000., 0.);
        assert!(points
            .iter()
            .any(|p| (p.x - 0.01).abs() < 0.00001 && p.y < 0.061));
        let stats = r.interval(0, 0., 300., "折线");
        assert_eq!(stats[8], 300001.);
        assert_eq!(stats[5], 150.);
        assert!((stats[3] - 60. / 300001.).abs() < 1e-12);
        assert!((stats[4] - (12600_f64 / 300001.).sqrt()).abs() < 1e-12);
    }
}
