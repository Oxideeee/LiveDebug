use super::Recording;
use rustfft::{num_complex::Complex, FftPlanner};
use serde_json::{json, Value};
use std::f64::consts::TAU;

pub(crate) fn spectrum(
    samples: &[(f64, f64)],
    options: &Value,
    planner: &mut FftPlanner<f64>,
) -> Option<Value> {
    // Preserve the native sample rate. Decimating the entire window without
    // filtering folds high-frequency components into spurious low peaks.
    let requested = samples.len();
    let samples = &samples[requested.saturating_sub(16384)..];
    let count = samples.len();
    let rolling = options["rolling"] == true;
    if count < (if rolling { 16 } else { 8 }) {
        return None;
    }
    let span = samples.last()?.0 - samples[0].0;
    if span <= 1e-6 || !span.is_finite() {
        return None;
    }
    let n = count.max(32);
    // Zero padding an exact Nyquist tone doubles the adjacent interpolated
    // bins in a one-sided spectrum. Keep the native grid for this case.
    let nyquist = count.is_multiple_of(2) && samples.windows(3).all(|w| w[0].1 == w[2].1);
    let pad = if rolling || nyquist { 1 } else { (2048 / n).clamp(4, 16) };
    let size = (n * pad).min(65536);
    let remove_dc = options["dc"] != false;
    let db = options["db"] == true;
    let mut data = vec![Complex::default(); size];
    let mut j = 0;
    let mut sum = 0.;
    for (i, z) in data[..n].iter_mut().enumerate() {
        let t = samples[0].0 + span * (i as f64 / (n - 1) as f64);
        while j + 1 < count && samples[j + 1].0 <= t {
            j += 1
        }
        let (x, y) = samples[j];
        z.re = if j + 1 < count {
            let (x1, y1) = samples[j + 1];
            y + (y1 - y) * ((t - x) / (x1 - x))
        } else {
            y
        };
        sum += z.re;
    }
    let dc = if remove_dc { sum / n as f64 } else { 0. };
    let mut weight = 0.;
    for (i, z) in data[..n].iter_mut().enumerate() {
        let angle = TAU * i as f64 / (n - 1) as f64;
        let w = match options["window"].as_str() {
            Some("矩形") => 1.,
            Some("Blackman") => 0.42 - 0.5 * angle.cos() + 0.08 * (2. * angle).cos(),
            Some("Hamming") => 0.54 - 0.46 * angle.cos(),
            _ => 0.5 - 0.5 * angle.cos(),
        };
        weight += w;
        z.re = (z.re - dc) * w;
    }
    planner.plan_fft_forward(size).process(&mut data);
    let step = (n - 1) as f64 / span / size as f64;
    let mags: Vec<_> = data[..=size / 2]
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let m = z.norm() * if i == 0 || i * 2 == size { 1. } else { 2. } / weight;
            if db {
                20. * m.max(1e-9).log10()
            } else {
                m
            }
        })
        .collect();
    if mags.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let start = usize::from(remove_dc);
    let peak = (start..mags.len()).reduce(|a, b| if mags[b] > mags[a] { b } else { a })?;
    let threshold = if db {
        mags[peak] - 16.
    } else {
        mags[peak] * 0.15
    };
    let mut candidates: Vec<_> = (1..mags.len())
        .filter(|&i| {
            mags[i] >= threshold
                && (i == start || mags[i] >= mags[i - 1])
                && (i + 1 == mags.len() || mags[i] > mags[i + 1])
        })
        .collect();
    candidates.sort_by(|&a, &b| mags[b].total_cmp(&mags[a]));
    let mut selected = vec![];
    for i in candidates {
        if selected.iter().all(|&j| i.abs_diff(j) >= 2 * pad) {
            selected.push(i)
        }
        if selected.len() == options["peak_limit"].as_u64().unwrap_or(6).clamp(1, 20) as usize {
            break;
        }
    }
    if selected.is_empty() && peak > 0 {
        selected.push(peak)
    }
    let peaks: Vec<_> = selected
        .iter()
        .map(|&i| [i as f64 * step, mags[i]])
        .collect();
    Some(
        json!({"count":count,"requested":requested,"from":samples[0].0,"fs":(count-1) as f64/span,"step":step,"peaks":peaks,"dominant":[peak as f64*step,mags[peak]],"mags":mags}),
    )
}

impl Recording {
    pub fn spectra(&self, a: f64, b: f64, request: &str) -> String {
        let Ok(options) = serde_json::from_str::<Value>(request) else {
            return "[]".into();
        };
        let mut planner = FftPlanner::new();
        let mut output = vec![];
        for item in options["channels"].as_array().into_iter().flatten() {
            let Some(id) = item["id"].as_u64() else {
                continue;
            };
            let Some(c) = self.channel(id as usize) else {
                continue;
            };
            let factor = item["scale"].as_f64().unwrap_or(1.);
            let left = a.min(b);
            let right = a.max(b);
            let ts = c.times(&self.shared_t);
            let begin = ts.partition_point(|&t| t < left);
            let end = ts.partition_point(|&t| t <= right);
            let mut samples: Vec<_> = c
                .archive
                .range(left, right)
                .iter()
                .filter(|bin| bin.last.0 <= right)
                .map(|bin| (bin.last.0, bin.last.1 * factor))
                .collect();
            let archived = !samples.is_empty();
            samples.extend(
                ts[begin..end]
                    .iter()
                    .zip(&c.y[begin..end])
                    .filter(|(_, v)| v.is_finite())
                    .map(|(&t, &v)| (t, v * factor)),
            );
            if let Some(mut result) = spectrum(&samples, &options, &mut planner) {
                result["id"] = json!(id);
                result["archived"] = json!(archived);
                output.push(result);
            }
        }
        Value::Array(output).to_string()
    }
}

#[test]
fn spectrum_matches_uniform_tones_and_dc() {
    let mut planner = FftPlanner::new();
    let samples: Vec<_> = (0..1024)
        .map(|i| {
            let t = i as f64 / 1024.;
            (
                t,
                4. + 2. * (TAU * 64. * t).sin() + 0.7 * (TAU * 160. * t).cos(),
            )
        })
        .collect();
    let result = spectrum(&samples, &json!({"window":"矩形"}), &mut planner).unwrap();
    assert_eq!(result["peaks"][0][0], 64.);
    assert_eq!(result["peaks"][1][0], 160.);
    assert!((result["dominant"][1].as_f64().unwrap() - 2.).abs() < 1e-9);
    let dc = spectrum(
        &samples,
        &json!({"window":"矩形","dc":false,"db":true}),
        &mut planner,
    )
    .unwrap();
    assert!((dc["mags"][0].as_f64().unwrap() - 20. * 4f64.log10()).abs() < 1e-9);
    assert!(spectrum(&samples[..7], &Value::Null, &mut planner).is_none());
}

#[test]
fn jittered_samples_match_python_fft() {
    let samples: Vec<_> = (0..73)
        .map(|i| {
            let x = i as f64;
            let t = x * 0.013 + x.sin() * 0.0007;
            (t, (TAU * 8. * t).cos() + 0.4)
        })
        .collect();
    let mut planner = FftPlanner::new();
    for (window, hz, amp) in [
        ("Hann", 7.967402233557544, 0.992563297191948),
        ("Hamming", 8.033248533008432, 0.994502111936193),
        ("Blackman", 7.967402233557544, 0.9926803947989848),
        ("矩形", 8.033248533008432, 1.00577789766576),
    ] {
        let r = spectrum(&samples, &json!({"window":window}), &mut planner).unwrap();
        assert!((r["dominant"][0].as_f64().unwrap() - hz).abs() < 1e-10);
        assert!((r["dominant"][1].as_f64().unwrap() - amp).abs() < 1e-10);
    }
}

#[test]
fn rolling_fft_uses_unpadded_samples() {
    let mut planner = FftPlanner::new();
    let samples: Vec<_> = (0..128)
        .map(|i| {
            let t = i as f64 / 128.;
            (t, (TAU * 12. * t).sin())
        })
        .collect();
    let options = json!({"rolling":true,"window":"矩形"});
    assert!(spectrum(&samples[..15], &options, &mut planner).is_none());
    let result = spectrum(&samples, &options, &mut planner).unwrap();
    assert_eq!(result["mags"].as_array().unwrap().len(), 65);
    assert_eq!(result["dominant"][0], 12.);
}

#[test]
fn fft_preserves_high_tones_and_nyquist_amplitude() {
    let mut planner = FftPlanner::new();
    let options = json!({"rolling":true,"window":"矩形"});
    let alternating: Vec<_> = (0..32).map(|i| (f64::from(i), if i % 2 == 0 { 1. } else { -1. })).collect();
    let ny = spectrum(&alternating, &options, &mut planner).unwrap();
    assert!((ny["mags"][16].as_f64().unwrap() - 1.).abs() < 1e-10);
    let padded = spectrum(&alternating, &json!({"window":"矩形"}), &mut planner).unwrap();
    assert_eq!(padded["dominant"], json!([0.5, 1.0]));
    let tone: Vec<_> = (0..32767).map(|i| {
        let t = f64::from(i) / 32766.;
        (t, (TAU * 10000. * t).cos())
    }).collect();
    let fft = spectrum(&tone, &options, &mut planner).unwrap();
    assert!((fft["dominant"][0].as_f64().unwrap() - 10000.).abs() < 2.);
    assert_eq!(fft["count"], 16384);
    assert_eq!(fft["requested"], 32767);
}
