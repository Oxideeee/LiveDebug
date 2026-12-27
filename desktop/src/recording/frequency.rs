//! Welch H1 estimate. Frequencies are in Hz, phases in degrees and times in seconds.
use rustfft::{num_complex::Complex64, FftPlanner};
use serde_json::{json, Value};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Default)]
struct Bin {
    hz: f64,
    db: f64,
    phase: f64,
    coherence: f64,
    valid: bool,
}

fn wrap(a: f64) -> f64 {
    (a + 180.).rem_euclid(360.) - 180.
}

pub(super) fn analyze(x: &[f64], y: &[f64], fs: f64, q: &Value) -> Result<Value, String> {
    let n = q["nfft"].as_u64().unwrap_or(4096).clamp(256, 65536) as usize;
    let overlap = q["overlap"].as_f64().unwrap_or(0.5);
    let threshold = q["coherence"].as_f64().unwrap_or(0.8);
    let lo = q["fmin"].as_f64().unwrap_or(0.);
    let hi = q["fmax"].as_f64().filter(|v| *v > 0.).unwrap_or(fs / 2.);
    if x.len() != y.len()
        || !fs.is_finite()
        || fs <= 0.
        || !(0.0..1.).contains(&overlap)
        || !(0.0..=1.).contains(&threshold)
        || lo >= hi
        || x.iter().chain(y).any(|v| !v.is_finite())
    {
        return Err("频响数据或参数无效".into());
    }
    let hop = ((1. - overlap) * n as f64).round().max(1.) as usize;
    if x.len() < n + hop {
        return Err("相干性估计至少需要两个 Welch 分段，请减小 FFT 长度或延长采集".into());
    }
    let segments = 1 + (x.len() - n) / hop;
    let window: Vec<_> = (0..n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            match q["window"].as_str() {
                Some("矩形" | "Rectangular" | "rect") => 1.,
                Some("Blackman") => 0.42 - 0.5 * a.cos() + 0.08 * (2. * a).cos(),
                Some("Hamming") => 0.54 - 0.46 * a.cos(),
                _ => 0.5 - 0.5 * a.cos(),
            }
        })
        .collect();
    let fft = FftPlanner::new().plan_fft_forward(n);
    let mut scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
    let mut a = vec![Complex64::default(); n];
    let mut b = a.clone();
    let mut spectra = vec![(0., 0., Complex64::default()); n / 2 + 1];
    for start in (0..=x.len() - n).step_by(hop) {
        for (src, dst) in [(x, &mut a), (y, &mut b)] {
            let s = &src[start..start + n];
            let mean = s.iter().sum::<f64>() / n as f64;
            for i in 0..n {
                dst[i] = Complex64::new((s[i] - mean) * window[i], 0.);
            }
            fft.process_with_scratch(dst, &mut scratch);
        }
        for (i, (xx, yy, yx)) in spectra.iter_mut().enumerate() {
            *xx += a[i].norm_sqr();
            *yy += b[i].norm_sqr();
            *yx += b[i] * a[i].conj();
        }
    }
    let df = fs / n as f64;
    // Suppress leakage below -80 dB relative to the strongest input bin.
    let floor = spectra[1..].iter().map(|s| s.0).fold(0., f64::max) * 1e-8;
    let mut bins = Vec::<Bin>::new();
    let mut previous = None;
    for (i, (xx, yy, yx)) in spectra.into_iter().enumerate().skip(1) {
        let hz = i as f64 * df;
        let coherence = if xx > 0. && yy > 0. {
            (yx.norm() / xx.sqrt() / yy.sqrt()).powi(2).clamp(0., 1.)
        } else {
            0.
        };
        let db = 20. * (yx.norm() / xx).log10();
        let valid = xx > floor && coherence >= threshold && db.is_finite();
        let mut phase = yx.arg().to_degrees();
        if valid {
            if let Some(last) = previous {
                phase = last + wrap(phase - last);
            }
            previous = Some(phase);
        } else {
            previous = None;
        }
        if hz >= lo && hz <= hi {
            bins.push(Bin {
                hz,
                db,
                phase,
                coherence,
                valid,
            });
        }
    }
    if bins.is_empty() {
        return Err("频率范围内没有 FFT 频点".into());
    }
    let valid: Vec<_> = bins.iter().copied().filter(|b| b.valid).collect();
    let mut metrics =
        json!({"segments":segments,"df":df,"validBins":valid.len(),"bandwidthHz":null});
    let mut peaks: Vec<_> = bins
        .windows(3)
        .filter(|p| {
            p.iter().all(|b| b.valid)
                && p[1].db > p[0].db
                && p[1].db >= p[2].db
                && p[1].db - p[0].db > 1e-10
        })
        .map(|p| p[1])
        .collect();
    peaks.sort_by(|a, b| b.db.total_cmp(&a.db));
    let peaks: Vec<_> = peaks
        .iter()
        .take(10)
        .map(|b| json!({"hz":b.hz,"db":b.db}))
        .collect();
    if let Some(first) = valid.first() {
        metrics["referenceDb"] = json!(first.db);
        metrics["bandwidthHz"] = json!(bins
            .iter()
            .skip_while(|b| !b.valid)
            .take_while(|b| b.valid)
            .collect::<Vec<_>>()
            .windows(2)
            .find_map(|p| {
                let level = first.db - 3.;
                (p[0].db > level && p[1].db <= level)
                    .then(|| p[0].hz + df * (level - p[0].db) / (p[1].db - p[0].db))
            }));
    }
    if q["openLoop"] == true {
        margins(&bins, &mut metrics);
    }
    let model = q["model"].as_str().unwrap_or("first");
    let fit = identify(&valid, model);
    let points: Vec<_> = bins
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let delay =
                if b.valid && i > 0 && i + 1 < bins.len() && bins[i - 1].valid && bins[i + 1].valid
                {
                    Some((bins[i - 1].phase - bins[i + 1].phase) / (720. * df))
                } else {
                    None
                };
            let prediction = fit.as_ref().map(|m| m.predict(b.hz));
            json!([
                b.hz,
                b.valid.then_some(b.db),
                b.valid.then_some(b.phase),
                b.coherence,
                b.valid,
                delay,
                prediction.map(|p| p.0),
                prediction.map(|p| p.1)
            ])
        })
        .collect();
    Ok(
        json!({"points":points,"metrics":metrics,"peaks":peaks,"fit":fit.map(|m|m.report(&valid,model))}),
    )
}

fn margins(bins: &[Bin], metrics: &mut Value) {
    let mut pm = None;
    let mut gm = None;
    for pair in bins.windows(2).filter(|p| p[0].valid && p[1].valid) {
        let (a, b) = (pair[0], pair[1]);
        let hz = |t: f64| a.hz + t * (b.hz - a.hz);
        let t = -a.db / (b.db - a.db);
        if (0.0..=1.).contains(&t) {
            let margin = wrap(a.phase + t * (b.phase - a.phase) + 180.);
            if pm.is_none_or(|(v, _): (f64, f64)| margin.abs() < v.abs()) {
                pm = Some((margin, hz(t)));
            }
        }
        let target = 180. + 360. * ((a.phase.min(b.phase) - 180.) / 360.).ceil();
        let t = (target - a.phase) / (b.phase - a.phase);
        if (0.0..=1.).contains(&t) {
            let margin = -(a.db + t * (b.db - a.db));
            if gm.is_none_or(|(v, _): (f64, f64)| margin.abs() < v.abs()) {
                gm = Some((margin, hz(t)));
            }
        }
    }
    metrics["phaseMarginDeg"] = json!(pm.map(|p| p.0));
    metrics["gainCrossHz"] = json!(pm.map(|p| p.1));
    metrics["gainMarginDb"] = json!(gm.map(|p| p.0));
    metrics["phaseCrossHz"] = json!(gm.map(|p| p.1));
}

#[derive(Clone, Copy)]
struct Model {
    fc: f64,
    zeta: Option<f64>,
    db: f64,
    negative: bool,
    delay: f64,
}

impl Model {
    fn predict(self, hz: f64) -> (f64, f64) {
        let r = hz / self.fc;
        let d = match self.zeta {
            Some(z) => Complex64::new(1. - r * r, 2. * z * r),
            None => Complex64::new(1., r),
        };
        (
            self.db - 20. * d.norm().log10(),
            if self.negative { -180. } else { 0. } - d.arg().to_degrees() - 360. * hz * self.delay,
        )
    }
    fn report(self, data: &[Bin], name: &str) -> Value {
        let (mut mag, mut phase) = (0., 0.);
        for b in data {
            let (db, p) = self.predict(b.hz);
            mag += (db - b.db).powi(2);
            phase += wrap(p - b.phase).powi(2);
        }
        let n = data.len() as f64;
        json!({"model":name,"gain":10f64.powf(self.db/20.)*if self.negative{-1.}else{1.},
            "fcHz":self.fc,"tau":self.zeta.is_none().then(||1./(TAU*self.fc)),
            "wn":self.zeta.map(|_|TAU*self.fc),"zeta":self.zeta,"delay":self.delay,
            "rmseDb":(mag/n).sqrt(),"rmsePhaseDeg":(phase/n).sqrt()})
    }
}

// A pure delay leaves magnitude unchanged. Fit poles in log space, eliminating
// gain analytically, then estimate delay from the residual phase slope.
fn identify(data: &[Bin], name: &str) -> Option<Model> {
    if data.len() < 6 || !matches!(name, "first" | "first_delay" | "second" | "second_delay") {
        return None;
    }
    let second = name.starts_with("second");
    let sample: Vec<_> = data.iter().step_by(data.len().div_ceil(512)).collect();
    let score = |freq: f64, damping: f64| {
        let mut m = Model {
            fc: freq.exp(),
            zeta: second.then(|| damping.exp()),
            db: 0.,
            negative: false,
            delay: 0.,
        };
        let (mut sum, mut sq) = (0., 0.);
        for b in &sample {
            let v = b.db - m.predict(b.hz).0;
            sum += v;
            sq += v * v;
        }
        m.db = sum / sample.len() as f64;
        (sq - sum * m.db, m)
    };
    let low = (data.first()?.hz / 10.).ln();
    let high = (data.last()?.hz * 10.).ln();
    let mut step = (high - low) / 48.;
    let mut dz = 0.4;
    let mut best = score(low, 0.);
    for i in 0..=48 {
        for j in 0..if second { 18 } else { 1 } {
            let test = score(low + step * i as f64, -4.6 + dz * j as f64);
            if test.0 < best.0 {
                best = test;
            }
        }
    }
    for _ in 0..22 {
        let f = best.1.fc.ln();
        let z = best.1.zeta.unwrap_or(1.).ln();
        for i in -1..=1 {
            for j in -1..=1 {
                let test = score(
                    (f + i as f64 * step).clamp(low, high),
                    (z + j as f64 * dz).clamp(-5., 3.),
                );
                if test.0 < best.0 {
                    best = test;
                }
            }
        }
        step *= 0.6;
        dz *= 0.6;
    }
    let mut m = best.1;
    let delayed = name.ends_with("_delay");
    if delayed {
        let mut slopes: Vec<_> = data
            .windows(2)
            .map(|p| {
                let residual = |b: Bin| b.phase - m.predict(b.hz).1;
                wrap(residual(p[0]) - residual(p[1])) / (360. * (p[1].hz - p[0].hz))
            })
            .collect();
        slopes.sort_by(f64::total_cmp);
        m.delay = slopes[slopes.len() / 2].max(0.);
    }
    m.negative = data
        .iter()
        .map(|b| (b.phase - m.predict(b.hz).1).to_radians().cos())
        .sum::<f64>()
        < 0.;
    if delayed {
        let denom = data.iter().map(|b| b.hz * b.hz).sum::<f64>();
        for _ in 0..5 {
            let correction = data
                .iter()
                .map(|b| b.hz * wrap(m.predict(b.hz).1 - b.phase))
                .sum::<f64>();
            m.delay = (m.delay + correction / (360. * denom)).max(0.);
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broadband_delay_and_band_limits() {
        let mut x = vec![0.; 1024];
        let mut y = x.clone();
        for i in (10..1024).step_by(256) {
            x[i] = 1.;
            y[i + 4] = 2.;
        }
        let r = analyze(
            &x,
            &y,
            256.,
            &json!({"nfft":256,"overlap":0,"window":"矩形","fmin":5,"fmax":100}),
        )
        .unwrap();
        assert_eq!(r["metrics"]["segments"], 4);
        assert_eq!(r["points"].as_array().unwrap().len(), 96);
        let p = &r["points"][75];
        assert!((p[1].as_f64().unwrap() - 6.0206).abs() < 0.001);
        assert!((p[2].as_f64().unwrap() + 450.).abs() < 1e-7);
        assert!((p[5].as_f64().unwrap() - 4. / 256.).abs() < 1e-8);
        assert!(r["metrics"].get("gainMarginDb").is_none());
    }

    #[test]
    fn rejects_unexcited_and_incoherent_bins() {
        let x: Vec<_> = (0..1024)
            .map(|i| (TAU * 8. * i as f64 / 256.).sin())
            .collect();
        let q = json!({"nfft":256,"overlap":0,"window":"矩形"});
        let r = analyze(&x, &x, 256., &q).unwrap();
        assert_eq!(r["metrics"]["validBins"], 1);
        assert_eq!(r["points"][7][4], true);
        assert!(r["fit"].is_null());
        let y: Vec<_> = x
            .iter()
            .enumerate()
            .map(|(i, v)| if i < 512 { *v } else { -v })
            .collect();
        let r = analyze(&x, &y, 256., &q).unwrap();
        assert_eq!(r["metrics"]["validBins"], 0);
        assert!(analyze(&x[..256], &y[..256], 256., &q).is_err());
    }

    #[test]
    fn interpolates_margins_and_skips_gaps() {
        let mut bins = [
            Bin {
                hz: 1.,
                db: 2.,
                phase: -120.,
                valid: true,
                ..Bin::default()
            },
            Bin {
                hz: 3.,
                db: -6.,
                phase: -200.,
                valid: true,
                ..Bin::default()
            },
        ];
        let mut m = json!({});
        margins(&bins, &mut m);
        assert_eq!(m["gainCrossHz"], 1.5);
        assert_eq!(m["phaseMarginDeg"], 40.);
        assert_eq!(m["phaseCrossHz"], 2.5);
        assert_eq!(m["gainMarginDb"], 4.);
        bins[1].valid = false;
        margins(&bins, &mut m);
        assert!(m["gainMarginDb"].is_null() && m["phaseMarginDeg"].is_null());
    }

    #[test]
    fn recovers_all_models() {
        for name in ["first", "first_delay", "second", "second_delay"] {
            let expected = Model {
                fc: 31.,
                zeta: name.starts_with("second").then_some(0.38),
                db: 7.,
                negative: true,
                delay: if name.ends_with("_delay") { 0.013 } else { 0. },
            };
            let data: Vec<_> = (1..200)
                .map(|i| {
                    let hz = i as f64;
                    let (db, phase) = expected.predict(hz);
                    Bin {
                        hz,
                        db,
                        phase: wrap(phase),
                        valid: true,
                        coherence: 1.,
                    }
                })
                .collect();
            let m = identify(&data, name).unwrap();
            assert!((m.fc - 31.).abs() < 0.01 && m.negative);
            assert!((m.delay - expected.delay).abs() < 1e-6);
            assert!((m.zeta.unwrap_or_default() - expected.zeta.unwrap_or_default()).abs() < 0.001);
            assert!(m.report(&data, name)["rmseDb"].as_f64().unwrap() < 0.001);
        }
    }

    #[test]
    fn moving_average_bandwidth() {
        let mut x = vec![0.; 1024];
        let mut y = x.clone();
        for i in (10..1024).step_by(256) {
            x[i] = 1.;
            y[i] = 0.5;
            y[i + 1] = 0.5;
        }
        let r = analyze(
            &x,
            &y,
            256.,
            &json!({"nfft":256,"overlap":0,"window":"矩形"}),
        )
        .unwrap();
        assert!((r["metrics"]["bandwidthHz"].as_f64().unwrap() - 64.).abs() < 0.2);
        assert!(r["peaks"].as_array().unwrap().is_empty());
    }
}
