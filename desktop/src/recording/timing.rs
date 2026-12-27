use rustfft::{num_complex::Complex, FftPlanner};
use serde_json::{json, Value};
use std::f64::consts::TAU;

fn validate(x: &[f64], fs: f64) -> Result<(), String> {
    if !fs.is_finite() || fs <= 0. || x.len() < 16 || x.iter().any(|v| !v.is_finite()) {
        return Err("需要至少 16 个有限采样点和有效采样率".into());
    }
    Ok(())
}

pub(super) fn waterfall(x: &[f64], fs: f64, q: &Value) -> Result<Value, String> {
    validate(x, fs)?;
    let n = q["nfft"].as_u64().unwrap_or(4096).clamp(256, 65536) as usize;
    if x.len() < n {
        return Err("采样点不足一个 FFT 窗".into());
    }
    let overlap = q["overlap"].as_f64().unwrap_or(0.5);
    if !(0.0..1.0).contains(&overlap) {
        return Err("重叠比例应在 [0,1) 内".into());
    }
    let hop = ((1. - overlap) * n as f64).round().max(1.) as usize;
    let frames = 1 + (x.len() - n) / hop;
    let df = fs / n as f64;
    let lo = (q["fmin"].as_f64().unwrap_or(0.) / df).ceil() as usize;
    let high = q["fmax"].as_f64().unwrap_or(fs / 2.).min(fs / 2.);
    let hi = ((high / df).floor() as usize).min(n / 2);
    if high < 0. || lo > hi {
        return Err("频段内没有 FFT 频点".into());
    }
    let weights: Vec<_> = (0..n)
        .map(|i| {
            let a = TAU * i as f64 / (n - 1) as f64;
            match q["window"].as_str() {
                Some("矩形" | "Rectangular") => 1.,
                Some("Hamming") => 0.54 - 0.46 * a.cos(),
                Some("Blackman") => 0.42 - 0.5 * a.cos() + 0.08 * (2. * a).cos(),
                _ => 0.5 - 0.5 * a.cos(),
            }
        })
        .collect();
    let gain = weights.iter().sum::<f64>();
    let fft = FftPlanner::new().plan_fft_forward(n);
    let mut buf = vec![Complex::default(); n];
    let mut scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
    let stride = (hi - lo + 1).div_ceil(512);
    let frequencies: Vec<_> = (lo..=hi)
        .step_by(stride)
        .map(|k| (k + (k + stride - 1).min(hi)) as f64 * df / 2.)
        .collect();
    let group = frames.div_ceil(320);
    let mut times = Vec::new();
    let mut power = Vec::new();
    let mut peaks = Vec::new();
    // Max-pool both axes. Keep the exact winning bin and frame for the ridge.
    for first in (0..frames).step_by(group) {
        let end = (first + group).min(frames);
        let mut row = vec![f64::NEG_INFINITY; frequencies.len()];
        let mut peak = [0., 0., f64::NEG_INFINITY];
        for frame in first..end {
            let start = frame * hop;
            for ((z, w), v) in buf.iter_mut().zip(&weights).zip(&x[start..]) {
                *z = Complex::new(v * w, 0.);
            }
            fft.process_with_scratch(&mut buf, &mut scratch);
            for (k, z) in buf.iter().enumerate().take(hi + 1).skip(lo) {
                let scale = if k == 0 || 2 * k == n { 1. } else { 2. };
                let db = 20. * (z.norm() * scale / gain).max(1e-12).log10();
                let cell = &mut row[(k - lo) / stride];
                *cell = cell.max(db);
                if db > peak[2] {
                    peak = [(start as f64 + (n - 1) as f64 / 2.) / fs, k as f64 * df, db]
                }
            }
        }
        times.push(((first + end - 1) * hop + n - 1) as f64 / (2. * fs));
        power.push(row);
        peaks.push(peak);
    }
    Ok(json!({ "times":times,"frequencies":frequencies,"power":power,"peaks":peaks }))
}

fn centered(x: &[f64]) -> Result<Vec<f64>, String> {
    let mean = x.iter().sum::<f64>() / x.len() as f64;
    let scale = x.iter().map(|v| (v - mean).abs()).fold(0., f64::max);
    if scale == 0. || !scale.is_finite() {
        return Err("恒定信号无法估算延迟".into());
    }
    Ok(x.iter().map(|v| (v - mean) / scale).collect())
}

// Positive lag means y follows x. Zero padding prevents circular wraparound.
fn cross(x: &[f64], y: &[f64], limit: usize, phase: bool) -> (Vec<f64>, Vec<Complex<f64>>) {
    let n = x.len();
    let size = (2 * n).next_power_of_two();
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(size);
    let transform = |v: &[f64]| {
        let mut z = vec![Complex::default(); size];
        for (a, b) in z.iter_mut().zip(v) {
            a.re = *b
        }
        fft.process(&mut z);
        z
    };
    let mut xy = transform(x);
    for (a, b) in xy.iter_mut().zip(transform(y)) {
        *a = a.conj() * b
    }
    let spectrum = if phase {
        xy[..=size / 2].to_vec()
    } else {
        vec![]
    };
    planner.plan_fft_inverse(size).process(&mut xy);
    let prefix = |v: &[f64]| {
        let mut p = vec![(0., 0.)];
        for &a in v {
            let (s, t) = p[p.len() - 1];
            p.push((s + a, t + a * a))
        }
        p
    };
    let px = prefix(x);
    let py = prefix(y);
    let corr = (0..=2 * limit)
        .map(|i| {
            let a = limit.saturating_sub(i);
            let b = i.saturating_sub(limit);
            let len = n - a - b;
            let stats = |p: &[(f64, f64)], j: usize| {
                let s = p[j + len].0 - p[j].0;
                (s, (p[j + len].1 - p[j].1 - s * s / len as f64).max(0.))
            };
            let (sx, vx) = stats(&px, a);
            let (sy, vy) = stats(&py, b);
            let denom = (vx * vy).sqrt();
            if denom < 1e-12 {
                return 0.;
            }
            ((xy[(size + b - a) % size].re / size as f64 - sx * sy / len as f64) / denom)
                .clamp(-1., 1.)
        })
        .collect();
    (corr, spectrum)
}

fn refine(c: &[f64], i: usize) -> f64 {
    if i == 0 || i + 1 == c.len() {
        return 0.;
    }
    let d = 2. * c[i] - c[i - 1] - c[i + 1];
    if d <= 0. {
        0.
    } else {
        ((c[i + 1] - c[i - 1]) / (2. * d)).clamp(-0.5, 0.5)
    }
}

// Remove the coarse integer delay before fitting residual phase = -ω Δt.
fn phase_delay(s: &[Complex<f64>], lag: f64) -> Result<f64, String> {
    let mut num = 0.;
    let mut den = 0.;
    let max = s.iter().map(|z| z.norm()).fold(0., f64::max);
    for (i, z) in s.iter().enumerate().take(s.len() - 1).skip(1) {
        let w = z.norm();
        if w < max * 0.01 {
            continue;
        }
        let omega = TAU * i as f64 / (2 * (s.len() - 1)) as f64;
        num += w * omega * (*z * Complex::from_polar(1., omega * lag)).arg();
        den += w * omega * omega;
    }
    if den <= 0. {
        return Err("有效频点不足，无法拟合相位".into());
    }
    Ok(lag - num / den)
}

fn edges(v: &[f64]) -> Vec<f64> {
    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mid = (hi + lo) / 2.;
    let mut armed = false;
    let mut result = vec![];
    for (i, p) in v.windows(2).enumerate() {
        armed |= p[0] < mid - 0.1 * (hi - lo);
        if armed && p[0] < mid && p[1] >= mid {
            result.push(i as f64 + (mid - p[0]) / (p[1] - p[0]));
            armed = false;
        }
    }
    result
}

fn matches(x: &[f64], y: &[f64], lag: f64, limit: f64) -> Vec<[f64; 2]> {
    let mut out = vec![];
    let e = edges(y);
    let mut j = 0;
    for t in edges(x) {
        while j + 1 < e.len() && (e[j + 1] - t - lag).abs() < (e[j] - t - lag).abs() {
            j += 1
        }
        if j < e.len() && (e[j] - t).abs() <= limit {
            out.push([t, e[j] - t]);
            j += 1;
        }
    }
    out
}

// Track deviations around the global estimate in aligned, non-overlapping blocks.
fn local_delays(x: &[f64], y: &[f64], lag: isize, limit: usize, phase: bool) -> Vec<[f64; 2]> {
    let a = (-lag).max(0) as usize;
    let b = lag.max(0) as usize;
    let len = x.len() - a - b;
    let block = len.div_ceil(32).max(128).min(len);
    let radius = (block / 8).min(limit);
    let mut out = vec![];
    for start in (0..=len - block).step_by(block) {
        let (c, s) = cross(
            &x[a + start..a + start + block],
            &y[b + start..b + start + block],
            radius,
            phase,
        );
        let Some(i) = (0..c.len())
            .filter(|&i| (lag + i as isize - radius as isize).unsigned_abs() <= limit)
            .max_by(|&i, &j| c[i].total_cmp(&c[j]))
        else {
            continue;
        };
        if c[i] < 0.3 {
            continue;
        }
        let k = i as f64 - radius as f64;
        let offset = if phase {
            phase_delay(&s, k).unwrap_or(k)
        } else {
            k + refine(&c, i)
        };
        out.push([
            (a + start) as f64 + (block - 1) as f64 / 2.,
            (lag as f64 + offset).clamp(-(limit as f64), limit as f64),
        ]);
    }
    out
}

pub(super) fn delay(x: &[f64], y: &[f64], fs: f64, q: &Value) -> Result<Value, String> {
    validate(x, fs)?;
    validate(y, fs)?;
    if x.len() != y.len() {
        return Err("两路信号长度不一致".into());
    }
    let method = q["method"].as_str().unwrap_or("correlation");
    if !matches!(method, "phase" | "correlation" | "edge") {
        return Err("未知延迟分析方法".into());
    }
    let n = x.len();
    let bound = q["maxLag"].as_f64().unwrap_or(n as f64 / (4. * fs)) * fs;
    if bound <= 0. {
        return Err("最大延迟必须大于零".into());
    }
    let bound = bound.min((n / 2) as f64);
    let limit = bound.ceil() as usize;
    let u = centered(x)?;
    let v = centered(y)?;
    let phase = method == "phase";
    let (c, s) = cross(&u, &v, limit, phase);
    let best = c.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let i = (0..c.len())
        .filter(|&i| c[i] >= best - 1e-10)
        .min_by_key(|i| i.abs_diff(limit))
        .ok_or("无有效相关峰")?;
    let ambiguous = (0..c.len()).any(|j| {
        j.abs_diff(i) > 1
            && c[j] >= best - 0.05
            && (j == 0 || c[j] >= c[j - 1])
            && (j + 1 == c.len() || c[j] >= c[j + 1])
    });
    let coarse = i as isize - limit as isize;
    let mut lag = coarse as f64 + refine(&c, i);
    let mut trend = if method == "edge" {
        let pairs = matches(&u, &v, lag, bound);
        if pairs.is_empty() {
            return Err("范围内没有可匹配的上升沿".into());
        }
        let mut d: Vec<_> = pairs.iter().map(|p| p[1]).collect();
        d.sort_by(f64::total_cmp);
        lag = (d[d.len() / 2] + d[(d.len() - 1) / 2]) / 2.;
        pairs
    } else {
        if phase {
            lag = phase_delay(&s, coarse as f64)?
        }
        local_delays(&u, &v, coarse, limit, phase)
    };
    lag = lag.clamp(-bound, bound);
    let ms = 1000. / fs;
    for p in &mut trend {
        p[0] /= fs;
        p[1] = p[1].clamp(-bound, bound) * ms
    }
    let count = trend.len();
    let mut sorted: Vec<_> = trend.iter().map(|p| p[1]).collect();
    sorted.sort_by(f64::total_cmp);
    let p95 = sorted.get((count * 95).div_ceil(100).saturating_sub(1));
    let mean = trend.iter().map(|p| p[1]).sum::<f64>() / count.max(1) as f64;
    let jitter =
        (trend.iter().map(|p| (p[1] - mean).powi(2)).sum::<f64>() / count.max(1) as f64).sqrt();
    let min = trend.iter().map(|p| p[1]).reduce(f64::min).unwrap_or(0.);
    let max = trend.iter().map(|p| p[1]).reduce(f64::max).unwrap_or(0.);
    let bins = if max - min < 1e-9 { 1 } else { 32 };
    let width = (max - min) / bins as f64;
    let mut histogram: Vec<_> = (0..bins)
        .map(|k| [min + width * (k as f64 + 0.5), 0.])
        .collect();
    for p in &trend {
        let j = if bins == 1 {
            0
        } else {
            (((p[1] - min) / width) as usize).min(bins - 1)
        };
        histogram[j][1] += 1.;
    }
    let points: Vec<_> = (0..n)
        .step_by(n.div_ceil(4096))
        .map(|k| {
            let t = k as f64 + lag;
            let aligned = if (0.0..=(n - 1) as f64).contains(&t) {
                let j = t as usize;
                Some(y[j] + (y[(j + 1).min(n - 1)] - y[j]) * t.fract())
            } else {
                None
            };
            json!([k as f64 / fs, x[k], y[k], aligned])
        })
        .collect();
    let correlation: Vec<_> = c
        .chunks(c.len().div_ceil(2048))
        .enumerate()
        .map(|(j, chunk)| {
            let k = (0..chunk.len())
                .max_by(|&a, &b| chunk[a].total_cmp(&chunk[b]))
                .unwrap();
            [
                ((j * c.len().div_ceil(2048) + k) as f64 - limit as f64) * ms,
                chunk[k],
            ]
        })
        .collect();
    let trend: Vec<_> = trend.iter().step_by(count.div_ceil(2048).max(1)).collect();
    Ok(
        json!({"points":points,"correlation":correlation,"trend":trend,"histogram":histogram,
        "metrics":{"method":method,"delayMs":lag*ms,"peakCorrelation":best,"ambiguous":ambiguous,
        "confidence":best.max(0.)*if ambiguous{0.5}else{1.},"count":count,
        "p95Ms":p95,"jitterMs":(count>1).then_some(jitter),"peakToPeakMs":(count>1).then_some(max-min),
        "meanMs":(count>0).then_some(mean),"minMs":(count>0).then_some(min),"maxMs":(count>0).then_some(max)}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_lags() {
        let signal = |d: f64| {
            (0..4096)
                .map(|i| {
                    let t = i as f64 - d;
                    (0.00008 * t * t).sin() + 0.5 * (0.17 * t).cos()
                })
                .collect::<Vec<_>>()
        };
        for method in ["correlation", "phase"] {
            for d in [-4.25, 7.35] {
                let r = delay(
                    &signal(0.),
                    &signal(d),
                    1000.,
                    &json!({"method":method,"maxLag":0.02}),
                )
                .unwrap();
                assert!(
                    (r["metrics"]["delayMs"].as_f64().unwrap() - d).abs() < 0.06,
                    "{}",
                    r["metrics"]
                );
                assert!(
                    (r["points"][100][3].as_f64().unwrap() - r["points"][100][1].as_f64().unwrap())
                        .abs()
                        < 0.02
                );
            }
        }
    }
    #[test]
    fn periodic_edges() {
        let x: Vec<_> = (0..1000).map(|i| f64::from(i % 50 >= 20)).collect();
        let y: Vec<_> = (0..1000).map(|i| x[(i + 997) % 1000]).collect();
        let r = delay(&x, &y, 1000., &json!({"method":"edge","maxLag":0.1})).unwrap();
        assert_eq!(r["metrics"]["delayMs"], 3.);
        assert_eq!(r["metrics"]["ambiguous"], true);
        assert_eq!(r["metrics"]["jitterMs"], 0.);
        assert_eq!(r["histogram"][0][1], 20.);
    }
    #[test]
    fn waterfall_tone() {
        let x: Vec<_> = (0..4096)
            .map(|i| (TAU * i as f64 * 137. / 2048.).sin())
            .collect();
        for window in ["矩形", "Hann", "Blackman", "Hamming"] {
            let r = waterfall(
                &x,
                2048.,
                &json!({"nfft":2048,"window":window,"fmin":10,"fmax":900}),
            )
            .unwrap();
            assert_eq!(r["times"].as_array().unwrap().len(), 3);
            assert_eq!(r["peaks"][0][1], 137.);
            assert!(r["peaks"][0][2].as_f64().unwrap().abs() < 0.001);
            assert!(r["power"][0].as_array().unwrap().len() <= 512);
        }
    }
    #[test]
    fn invalid_inputs() {
        assert!(delay(&[1.; 32], &[1.; 32], 1., &Value::Null).is_err());
        assert!(waterfall(&[0.; 256], 1., &json!({"overlap":1})).is_err());
        assert!(waterfall(&[0.; 256], 1., &json!({"fmin":2})).is_err());
    }

    #[test]
    fn edge_jitter() {
        let x: Vec<_> = (0..1000).map(|i| f64::from(i % 50 >= 20)).collect();
        let y: Vec<_> = (0..1000)
            .map(|i| f64::from(i % 50 >= 22 + 2 * ((i / 50) % 2)))
            .collect();
        let r = delay(&x, &y, 1000., &json!({"method":"edge","maxLag":0.01})).unwrap();
        assert_eq!(r["metrics"]["delayMs"], 3.);
        assert_eq!(r["metrics"]["jitterMs"], 1.);
        assert_eq!(r["metrics"]["peakToPeakMs"], 2.);
    }
    #[test]
    fn pooled_transient() {
        let mut x = vec![0.; 256 * 321];
        for (i, v) in x[256..512].iter_mut().enumerate() {
            *v = (TAU * 17. * i as f64 / 256.).sin();
        }
        let r = waterfall(&x, 256., &json!({"nfft":256,"overlap":0,"window":"矩形"})).unwrap();
        assert_eq!(r["times"].as_array().unwrap().len(), 161);
        assert_eq!(r["peaks"][0][0], 383.5 / 256.);
        assert_eq!(r["peaks"][0][1], 17.);
        assert!(r["power"][0][17].as_f64().unwrap().abs() < 1e-9);
    }
}
