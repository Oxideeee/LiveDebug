use super::Live;
use rustfft::FftPlanner;
use serde_json::{json, Value};

impl Live {
    pub fn analyze(&self, data: &Value, a: &Value) -> Value {
        let window = a["window_s"].as_f64().unwrap_or(5.);
        let k = a["fft_top_k"].as_u64().unwrap_or(5) as usize;
        let points = a["points"].as_u64().unwrap_or(0) as usize;
        let f = self.shared.frame.lock().unwrap();
        if !f.error.is_empty() {
            return json!({"ok":false,"error":f.error});
        }
        let cutoff = f.t - window;
        let start = f.history.partition_point(|r| r.0 < cutoff);
        let truncated = f.discarded_through.is_some_and(|t| t >= cutoff);
        let history: Vec<_> = f.history.range(start..).cloned().collect();
        drop(f);
        let names: Vec<_> = a
            .get("vars")
            .unwrap_or(&a["names"])
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut channels = vec![];
        let mut matched = std::collections::HashSet::new();
        let mut index = 0;
        let mut planner = FftPlanner::new();
        for w in data["profile"]["watch"].as_array().unwrap() {
            let name = w["name"].as_str().unwrap();
            let count = w["count"].as_u64().unwrap_or(1);
            let scale = super::display::scale(w);
            let group = names.is_empty() || names.contains(&name);
            let norm = count > 1 && a["elements"] != true;
            if group && norm {
                matched.insert(name.to_owned());
                let samples: Vec<_> = history
                    .iter()
                    .filter_map(|(t, row)| {
                        let v = row.get(index..index + count as usize)?;
                        let y = v.iter().fold(0f64, |acc, &x| acc.hypot(x)) * scale;
                        y.is_finite().then_some((*t, y))
                    })
                    .collect();
                channels.push(summary(name, &samples, k, points, &mut planner));
            }
            for i in 0..count {
                let label = if count == 1 {
                    name.to_owned()
                } else {
                    format!("{name}[{i}]")
                };
                if (group && !norm) || names.contains(&label.as_str()) {
                    matched.insert(name.to_owned());
                    matched.insert(label.clone());
                    let samples: Vec<_> = history
                        .iter()
                        .filter_map(|(t, v)| {
                            v.get(index)
                                .filter(|y| y.is_finite())
                                .map(|y| (*t, *y * scale))
                        })
                        .collect();
                    channels.push(summary(&label, &samples, k, points, &mut planner));
                }
                index += 1;
            }
        }
        let missing: Vec<_> = names
            .into_iter()
            .filter(|n| !matched.contains(*n))
            .collect();
        json!({"ok":true,"simulated":self.demo,"window_s":window,"truncated":truncated,"channels":channels,"missing":missing})
    }

    pub fn fit(&self, data: &Value, a: &Value) -> Value {
        let target = a["var"].as_str().unwrap_or("").trim();
        if target.is_empty() {
            return json!({"ok": false, "error": "missing var"});
        }
        let window = a["window_s"].as_f64().unwrap_or(5.);
        let f = self.shared.frame.lock().unwrap();
        if !f.error.is_empty() {
            return json!({"ok": false, "error": f.error});
        }
        let cutoff = f.t - window;
        let start = f.history.partition_point(|r| r.0 < cutoff);
        let history: Vec<_> = f.history.range(start..).cloned().collect();
        drop(f);
        let mut index = 0usize;
        let mut ts = Vec::new();
        let mut ys = Vec::new();
        let mut found = false;
        for w in data["profile"]["watch"].as_array().unwrap() {
            let name = w["name"].as_str().unwrap();
            let count = w["count"].as_u64().unwrap_or(1);
            let scale = super::display::scale(w);
            if count > 1 && target == name {
                found = true;
                for (t, row) in &history {
                    if let Some(v) = row.get(index..index + count as usize) {
                        let y = v.iter().fold(0f64, |acc, &x| acc.hypot(x)) * scale;
                        if y.is_finite() {
                            ts.push(*t);
                            ys.push(y);
                        }
                    }
                }
                break;
            }
            for i in 0..count {
                let label = if count == 1 {
                    name.to_owned()
                } else {
                    format!("{name}[{i}]")
                };
                if label == target {
                    found = true;
                    for (t, row) in &history {
                        if let Some(&v) = row.get(index) {
                            let y = v * scale;
                            if y.is_finite() {
                                ts.push(*t);
                                ys.push(y);
                            }
                        }
                    }
                    break;
                }
                index += 1;
            }
            if found {
                break;
            }
        }
        if !found {
            return json!({"ok": false, "error": format!("unknown watch variable: {target}")});
        }
        let mut out = crate::recording::fit::fit_xy(&ts, &ys, a);
        if out["ok"] == true {
            out["var"] = json!(target);
            out["simulated"] = json!(self.demo);
            // Omit dense plot grid from MCP JSON response to keep agent context compact
            if let Some(obj) = out.as_object_mut() {
                obj.remove("t_grid");
                obj.remove("y_grid");
            }
        }
        out
    }
}

pub(crate) fn summary(
    name: &str,
    s: &[(f64, f64)],
    k: usize,
    points: usize,
    planner: &mut FftPlanner<f64>,
) -> Value {
    let n = s.len();
    if n == 0 {
        return json!({"name":name,"sample_count":0});
    }
    let (t0, y0) = s[0];
    let (t1, last) = s[n - 1];
    let span = t1 - t0;
    let mut min = y0;
    let mut max = y0;
    let mut mean = 0.;
    let mut variance = 0.;
    for (i, &(_, y)) in s.iter().enumerate() {
        min = min.min(y);
        max = max.max(y);
        let delta = y - mean;
        mean += delta / (i + 1) as f64;
        variance += delta * (y - mean);
    }
    let std = (variance / n as f64).sqrt();
    let rate = if span > 1e-9 {
        (n - 1) as f64 / span
    } else {
        0.
    };
    let mut out = json!({"name":name,"sample_count":n,"t_start":t0,"t_end":t1,"rate_hz":rate,"latest":last,"min":min,"max":max,"mean":mean,"rms":mean.hypot(std),"vpp":max-min,"std":std});
    if span > 1e-9 {
        out["slope"] = json!((last - y0) / span);
    }
    if points > 0 {
        let m = points.min(n);
        out["samples"] = json!((0..m)
            .map(|i| s[i * (n - 1) / (m - 1).max(1)])
            .collect::<Vec<_>>());
    }
    if k > 0 && n >= 16 {
        let mut peaks = vec![];
        if min < max {
            if let Some(spec) =
                crate::recording::spectrum::spectrum(s, &json!({"peak_limit":k}), planner)
            {
                for p in spec["peaks"].as_array().into_iter().flatten() {
                    peaks.push(json!({"freq_hz":p[0],"amp":p[1]}));
                }
            }
        }
        out["fft_peaks"] = json!(peaks);
    }
    out
}

#[test]
fn sine_statistics_and_peak() {
    let samples: Vec<_> = (0..1024)
        .map(|i| {
            let t = i as f64 / 1024.;
            (t, 3. + 2. * (std::f64::consts::TAU * 32. * t).sin())
        })
        .collect();
    let v = summary("wave", &samples, 1, 5, &mut FftPlanner::new());
    for (key, want) in [
        ("mean", 3.),
        ("std", 2f64.sqrt()),
        ("rms", 11f64.sqrt()),
        ("vpp", 4.),
        ("rate_hz", 1024.),
    ] {
        assert!((v[key].as_f64().unwrap() - want).abs() < 1e-8);
    }
    assert_eq!(v["fft_peaks"][0]["freq_hz"], 32.);
    assert!((v["fft_peaks"][0]["amp"].as_f64().unwrap() - 2.).abs() < 0.001);
    assert_eq!(v["samples"][4][0], samples[1023].0);
}

#[test]
fn window_and_array_selection() {
    let live = Live {
        shared: Default::default(),
        worker: None,
        demo: true,
    };
    let data = json!({"profile":{"watch":[{"name":"a","count":2}]}});
    {
        let mut f = live.shared.frame.lock().unwrap();
        f.t = 3.;
        f.discarded_through = Some(1.);
        for t in [2., 3.] {
            f.history.push_back((t, vec![t, -t].into()));
        }
    }
    let v = live.analyze(
        &data,
        &json!({"vars":["a[1]","other"],"window_s":1.,"points":1}),
    );
    assert_eq!(v["missing"], json!(["other"]));
    assert_eq!(v["channels"][0]["slope"], -1.);
    assert_eq!(v["channels"][0]["samples"], json!([[2., -2.]]));
    assert_eq!(v["truncated"], false);
    let v = live.analyze(&data, &json!({"vars":["a"],"window_s":2.}));
    assert_eq!(v["channels"].as_array().unwrap().len(), 1);
    assert_eq!(v["channels"][0]["latest"], 3f64.hypot(3.));
    let mut scaled = data.clone();
    scaled["profile"]["watch"][0]["dtype"] = json!("i16");
    scaled["profile"]["watch"][0]["fmt"] = json!("q1");
    let elements = live.analyze(&scaled, &json!({"elements":true}));
    assert_eq!(elements["channels"].as_array().unwrap().len(), 2);
    assert_eq!(elements["channels"][1]["latest"], -1.5);
    assert_eq!(
        live.analyze(&scaled, &json!({}))["channels"][0]["latest"],
        3f64.hypot(3.) / 2.
    );
    assert_eq!(v["truncated"], true);
}
