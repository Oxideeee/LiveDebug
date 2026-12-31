use super::Recording;

impl Recording {
    // Keep real sample times for picking. For dense windows use the waveform
    // pyramid to find both extrema in each time bucket, including archived data.
    pub(super) fn trail_samples(&self, index: usize, limit: usize, from: f64, to: f64) -> Vec<f64> {
        let Some(c) = self.channel(index) else {
            return vec![];
        };
        let span = self.duration();
        if span <= 0. || !from.is_finite() || !to.is_finite() || from > to.min(1.) {
            return vec![];
        }
        let left = self.start + span * from;
        let right = self.start + span * to.min(1.);
        let ts = c.times(&self.shared_t);
        let a = ts.partition_point(|&t| t < left);
        let b = ts.partition_point(|&t| t <= right);
        let bins = c.archive.range(left, right);
        let mut times = if b - a + 4 * bins.len() <= limit || left == right {
            let mut times = c.archive.vertices(left, right).0;
            times.extend_from_slice(&ts[a..b]);
            times
        } else {
            let mut times = Vec::with_capacity(limit + 2);
            let archived = c.archive.vertices(left, right).0;
            if let Some(&first) = archived.first().or_else(|| ts[a..b].first()) {
                times.push(first);
            }
            self.stream_reduced(
                c,
                ts,
                bins,
                (a, b),
                (left, right - left, limit / 2),
                |t, _| {
                    if t >= left && t <= right {
                        times.push(t);
                    }
                },
            );
            if let Some(&last) = ts[a..b].last().or_else(|| archived.last()) {
                times.push(last);
            }
            times.dedup();
            times
        };
        for time in &mut times {
            let f = (*time - self.start) / span;
            // A round trip through the cursor must not select the preceding sample.
            *time = if self.start + span * f < *time {
                f.next_up()
            } else {
                f
            };
        }
        times
    }

    // One bridge call per object. Each vertex is [fraction, x, y, z].
    // Never interpolate past the cursor or join across a known acquisition gap.
    pub fn trail_path(
        &self,
        axes: &[i32],
        from: f64,
        to: f64,
        scale: f64,
        objects: usize,
    ) -> Vec<f64> {
        let Ok(axes) = <[i32; 3]>::try_from(axes) else {
            return vec![];
        };
        let limit = (24576 / objects.max(1)).clamp(1024, 12288);
        let mut times = Vec::new();
        for (k, &axis) in axes.iter().enumerate() {
            if axis >= 0 && !axes[..k].contains(&axis) {
                times.extend(self.trail_samples(axis as usize, limit, from, to));
            }
        }
        times.sort_unstable_by(f64::total_cmp);
        times.dedup();
        let mut path = Vec::new();
        let mut gaps = self
            .breaks
            .partition_point(|&(t, _)| t <= self.start + self.duration() * from);
        let mut last = None;
        let mut pending: Option<[f64; 4]> = None;
        // Orthographic projection cannot enlarge a world-space distance beyond
        // scale. Skip subpixel motion, keeping the final sample of each run.
        let tolerance2 = if times.len() > 256 && scale > 0. {
            (0.35 / scale).powi(2)
        } else {
            0.
        };
        for f in times {
            let t = self.start + self.duration() * f;
            let xyz = axes.map(|axis| {
                if axis < 0 {
                    0.
                } else {
                    self.at(axis as usize, f)
                }
            });
            let valid = xyz.iter().all(|v| v.is_finite());
            if !valid || self.breaks.get(gaps).is_some_and(|&(gap, _)| gap <= t) {
                while self.breaks.get(gaps).is_some_and(|&(gap, _)| gap <= t) {
                    gaps += 1;
                }
                if last.take().is_some() {
                    if let Some(point) = pending.take() {
                        path.extend_from_slice(&point);
                    }
                    path.extend_from_slice(&[f64::NAN; 4]);
                }
                if !valid {
                    continue;
                }
            }
            let point = [f, xyz[0], xyz[1], xyz[2]];
            if last.is_some_and(|prev: [f64; 3]| {
                (0..3).map(|i| (xyz[i] - prev[i]).powi(2)).sum::<f64>() < tolerance2
            }) {
                pending = Some(point);
                continue;
            }
            pending = None;
            last = Some(xyz);
            path.extend_from_slice(&point);
        }
        if let Some(point) = pending {
            path.extend_from_slice(&point);
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_circle_does_not_alias_to_one_point() {
        let mut r = Recording::demo();
        r.end = 1.;
        let t: Vec<_> = (0..=4800).map(|i| i as f64 / 4800.).collect();
        for (k, c) in r.channels.iter_mut().enumerate() {
            let y = t
                .iter()
                .map(|&s| {
                    let a = s * 240. * std::f64::consts::TAU;
                    if k == 0 {
                        a.cos()
                    } else {
                        a.sin()
                    }
                })
                .collect();
            c.set_owned_samples(t.clone(), y);
        }
        let path = r.trail_path(&[0, -1, 1], 0., 1., 100., 1);
        assert_eq!(path.len(), 4 * t.len());
        for (p, &time) in path.as_chunks::<4>().0.iter().zip(&t) {
            assert_eq!(p[0], time);
            assert_eq!(p[2], 0.);
            assert!((p[3] - (time * 240. * std::f64::consts::TAU).sin()).abs() < 1e-10);
        }
    }

    #[test]
    fn dense_windows_preserve_single_frame_turns_and_endpoints() {
        let mut r = Recording::demo();
        let mut y = vec![0.; 100001];
        y[2] = 10.;
        y[99557] = -20.;
        r.channels[0].set_owned_samples(r.shared_t.clone(), y);
        for objects in [1, 30] {
            let path = r.trail_path(&[0, -1, -1], 0., 1., 100., objects);
            assert_eq!(path[0], 0.);
            assert_eq!(path[path.len() - 4], 1.);
            assert!(path.as_chunks::<4>().0.iter().any(|p| p[1] == 10.));
            assert!(path.as_chunks::<4>().0.iter().any(|p| p[1] == -20.));
            assert!(path.len() <= 4 * 12290);
        }
    }

    #[test]
    fn asynchronous_axes_hold_past_values_and_split_at_gaps() {
        let mut r = Recording::demo();
        r.end = 1.;
        r.channels[0].set_owned_samples(vec![0., 0.5, 0.75, 1.], vec![1., 2., f64::NAN, 4.]);
        r.channels[1].set_owned_samples(vec![0.25, 0.625, 1.], vec![7., 8., 9.]);
        r.breaks.push_back((0.5, 3));
        let path = r.trail_path(&[0, 1, -1], 0., 1., 100., 1);
        assert_eq!(&path[..4], &[0.25, 1., 7., 0.]);
        assert!(path[4].is_nan());
        assert_eq!(&path[8..16], &[0.5, 2., 7., 0., 0.625, 2., 8., 0.]);
        assert!(path[16].is_nan());
        assert_eq!(&path[20..], &[1., 4., 9., 0.]);
    }
}
