//! Step experiments use seconds on the recording clock. Only plot data is decimated.
use super::{Channel, Recording};
use serde_json::{json, Value};

type Sample = (f64, f64);
type Row = (f64, f64, f64, Option<f64>);

fn samples(c: &Channel, clock: &[f64], left: f64, right: f64, period: f64) -> Vec<Sample> {
    let (t, y) = c.archive.vertices(left, right);
    let ts = c.times(clock);
    let a = ts.partition_point(|&t| t < left).saturating_sub(5);
    let b = ts.partition_point(|&t| t <= right);
    let mut out: Vec<Sample> = Vec::new();
    for (t, mut y) in t
        .into_iter()
        .zip(y)
        .chain(ts.iter().copied().zip(c.y.iter().copied()).take(b).skip(a))
    {
        if !t.is_finite() || !y.is_finite() {
            continue;
        }
        if let Some(&(prev, v)) = out.last() {
            if t < prev {
                continue;
            }
            if period > 0. {
                y = v + delta(y - v, period);
            }
            if t == prev {
                out.pop();
            }
        }
        out.push((t, y));
    }
    out
}

fn delta(d: f64, period: f64) -> f64 {
    if period > 0. && d.abs() > period / 2. {
        (d + period / 2.).rem_euclid(period) - period / 2.
    } else {
        d
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    let n = (v.len() - 1) / 2;
    *v.select_nth_unstable_by(n, f64::total_cmp).1
}

fn held(data: &[Sample], t: f64) -> Option<f64> {
    let i = data.partition_point(|p| p.0 <= t);
    Some(data.get(i.checked_sub(1)?)?.1)
}

// Reject single-sample impulses and slow ramps. Estimate noise from first differences.
fn steps(x: &[Sample], threshold: f64) -> Vec<(f64, f64, f64)> {
    if x.len() < 5 {
        return vec![];
    }
    let noise = median(x.windows(2).map(|w| (w[1].1 - w[0].1).abs()).collect());
    let floor = if threshold > 0. {
        threshold
    } else {
        noise * 8.
    };
    let mut result = vec![];
    for i in 2..x.len() - 2 {
        let jump = x[i].1 - x[i - 1].1;
        if jump.abs() < floor || jump == 0. {
            continue;
        }
        let before = &x[i.saturating_sub(5)..i];
        let after = &x[i..(i + 5).min(x.len())];
        let from = median(before.iter().map(|p| p.1).collect());
        let to = median(after.iter().map(|p| p.1).collect());
        let amp = to - from;
        if amp.abs() >= floor
            && amp != 0.
            && (jump - amp).abs() <= amp.abs() * 0.5
            && x[i - 2..i]
                .iter()
                .all(|p| (p.1 - from).abs() <= amp.abs() * 0.35)
            && x[i..i + 3]
                .iter()
                .all(|p| (p.1 - to).abs() <= amp.abs() * 0.35)
        {
            result.push((x[i].0, from, to));
        }
    }
    result
}

impl Recording {
    pub fn response(&self, request: &str) -> String {
        let result = serde_json::from_str::<Value>(request)
            .map_err(|_| "请求格式错误")
            .and_then(|q| self.experiment(&q));
        result
            .unwrap_or_else(|e| json!({"ok":false,"error":e}))
            .to_string()
    }

    fn experiment(&self, q: &Value) -> Result<Value, &'static str> {
        let number = |key: &str, default: f64| {
            if q[key].is_null() {
                Ok(default)
            } else {
                q[key].as_f64().ok_or("参数必须是数字")
            }
        };
        let channel = |key: &str| {
            q[key]
                .as_u64()
                .and_then(|i| self.channel(i as usize))
                .ok_or("通道不存在")
        };
        let target = channel("target")?;
        let feedback = channel("feedback")?;
        let output = if q["output"].is_null() || q["output"] == -1 {
            None
        } else {
            Some(channel("output")?)
        };
        let pre = number("pre", 0.2)?;
        let post = number("post", 2.)?;
        let period = number("period", 0.)?;
        let limit = number("limit", 0.)?;
        let threshold = number("threshold", 0.)?;
        let band = number("band", 0.02)?;
        let max = number("maxPoints", 120_002.)?.clamp(8., 120_002.) as usize;
        let manual = !q["start"].is_null() || !q["end"].is_null();
        let right = number("end", self.end)?.min(self.end);
        let after = number("after", self.start)?;
        let hold = number("hold", 0.2)?;
        let trigger = number("trigger", right)?;
        let right = right.min(trigger + post);
        let pinned = !q["trigger"].is_null();
        let left = number(
            "start",
            if manual {
                self.start
            } else {
                trigger - pre - (post * 2.).max(if q["scan"] == true { 1. } else { 0. })
            },
        )?
        .max(self.start);
        if pre < 0.
            || post <= 0.
            || period < 0.
            || limit < 0.
            || threshold < 0.
            || band <= 0.
            || band >= 1.
            || left >= right
            || (pinned && !(left..=right).contains(&trigger))
        {
            return Err("时间窗口或阶跃参数无效");
        }
        let x = samples(target, &self.shared_t, left - pre.max(0.01), right, period);
        let changes = steps(&x, threshold);
        let mut candidates = changes
            .iter()
            .enumerate()
            .filter(|(_, p)| p.0 >= left.max(after));
        let selected = if pinned {
            candidates.min_by(|a, b| {
                (a.1 .0 - trigger)
                    .abs()
                    .total_cmp(&(b.1 .0 - trigger).abs())
            })
        } else if manual || !q["after"].is_null() {
            candidates.next()
        } else {
            candidates.next_back()
        };
        let (i, &(t, from, to)) = selected.ok_or("未检测到持续阶跃")?;
        let start = if manual {
            left
        } else {
            (t - pre).max(self.start)
        };
        let stop = if manual { right } else { t + post };
        let next = changes.get(i + 1).map_or(f64::INFINITY, |p| p.0);
        let truncated = next <= stop;
        let end = stop.min(right).min(next);
        let ys = samples(feedback, &self.shared_t, start, end, period);
        let us = output
            .map(|c| samples(c, &self.shared_t, start, end, 0.))
            .unwrap_or_default();
        let mut rows = Vec::new();
        for (time, y) in ys {
            if time < start || time >= next {
                continue;
            }
            if let Some(goal) = held(&x, time) {
                rows.push((
                    time - t,
                    goal,
                    if period > 0. {
                        goal + delta(y - goal, period)
                    } else {
                        y
                    },
                    held(&us, time),
                ));
            }
        }
        let post_rows = &rows[rows.partition_point(|r| r.0 < 0.)..];
        if post_rows.len() < 3 {
            return Err("阶跃后的反馈样本不足");
        }
        let last = post_rows.last().unwrap().0;
        let dt = median(post_rows.windows(2).map(|w| w[1].0 - w[0].0).collect());
        let complete = truncated || t + last + dt >= stop;
        let (mut metrics, gaps) = measure(post_rows, from, to, band, limit, dt, hold);
        if !complete {
            metrics["settling"] = Value::Null;
        }
        let points = plot_samples(&rows, dt, max);
        let plot_hz = (points.len() - 1) as f64 / (points.last().unwrap().0 - points[0].0);
        Ok(
            json!({"ok":true,"trigger":t,"start":t+rows[0].0,"end":t+last,"from":from,"to":to,
            "complete":complete,"truncated":truncated,"settled":!metrics["settling"].is_null(),
            "gaps":gaps,"metrics":metrics,"points":points,"sourceHz":1./dt,"plotHz":plot_hz,"plotPeriod":dt.max(0.001),
            "archived":start<self.archive_end()}),
        )
    }
}

// Delay is time to 10%. Do not interpolate crossings or integrate over missing frames.
fn measure(
    rows: &[Row],
    from: f64,
    to: f64,
    band: f64,
    limit: f64,
    dt: f64,
    hold: f64,
) -> (Value, usize) {
    let amp = to - from;
    let progress = |r: &Row| (r.2 - from) / amp;
    let gap = dt * 3.;
    let crossing = |level: f64| {
        let i = rows.iter().position(|r| progress(r) >= level)?;
        let b = &rows[i];
        if i == 0 {
            return (b.0 <= gap).then_some(b.0);
        }
        let a = &rows[i - 1];
        (b.0 - a.0 <= gap)
            .then(|| a.0 + (b.0 - a.0) * (level - progress(a)) / (progress(b) - progress(a)))
    };
    let delay = crossing(0.1);
    let rise = delay.zip(crossing(0.9)).map(|(a, b)| b - a);
    let mut peak = &rows[0];
    let mut gaps = usize::from(rows[0].0 > gap);
    let mut stable = 0;
    let (mut area, mut squares, mut duration) = (0., 0., 0.);
    let (mut saturated, mut observed) = (0., 0.);
    for (i, b) in rows.iter().enumerate() {
        if progress(b) > progress(peak) {
            peak = b;
        }
        if (b.2 - to).abs() > amp.abs() * band {
            stable = i + 1;
        }
        if i == 0 {
            continue;
        }
        let a = &rows[i - 1];
        let h = b.0 - a.0;
        if h > gap {
            gaps += 1;
            stable = stable.max(i);
            continue;
        }
        let (e, f) = (a.1 - a.2, b.1 - b.2);
        area += h * (e.abs() + f.abs()) / 2.;
        squares += h * (e * e + f * f) / 2.;
        duration += h;
        if let Some(u) = a.3.filter(|_| limit > 0.) {
            observed += h;
            if u.abs() >= limit {
                saturated += h;
            }
        }
    }
    let last = rows.last().unwrap().0;
    let settling = rows
        .get(stable)
        .filter(|r| rows.len() - stable >= 3 && last - r.0 >= hold)
        .map(|r| r.0);
    let tail = &rows[rows
        .partition_point(|r| r.0 < last * 0.9)
        .min(rows.len() - 3)..];
    let error = to - median(tail.iter().map(|r| r.2).collect());
    (
        json!({"delay":delay,"rise":rise,"peakTime":peak.0,
        "overshoot":(progress(peak)-1.).max(0.)*100.,"settling":settling,
        "error":error,"rmse":(duration>0.).then(||(squares/duration).sqrt()),
        "iae":(duration>0.).then_some(area),"saturation":(observed>0.).then(||100.*saturated/observed)}),
        gaps,
    )
}

// One real feedback sample per millisecond, aligned to the trigger. Keep
// hardware timestamps and gaps. Do not fabricate data on slower recordings.
fn plot_samples(rows: &[Row], dt: f64, max: usize) -> Vec<Row> {
    if dt >= 0.001 - 1e-12 {
        return decimate(rows, max);
    }
    let mut previous = None;
    let mut points = Vec::with_capacity(rows.len().min(max));
    for &row in rows {
        let bucket = (row.0.mul_add(1000., 1e-7)).floor();
        if previous != Some(bucket) {
            points.push(row);
            previous = Some(bucket);
        }
    }
    // Very short captures must still have a drawable start and end.
    if points.len() < 2 {
        return rows.to_vec();
    }
    if points.len() > max {
        decimate(&points, max)
    } else {
        points
    }
}

// Preserve both sides of the trigger and feedback extrema in each bucket.
fn decimate(rows: &[Row], max: usize) -> Vec<Row> {
    if rows.len() <= max {
        return rows.to_vec();
    }
    let edge = rows.partition_point(|r| r.0 < 0.);
    let mut indices = vec![0, edge.saturating_sub(1), edge, rows.len() - 1];
    let output = max >= 12 && rows.iter().any(|r| r.3.is_some());
    let size = rows.len().div_ceil((max - 4) / if output { 4 } else { 2 });
    for (i, chunk) in rows.chunks(size).enumerate() {
        let mut lo = 0;
        let mut hi = 0;
        for j in 1..chunk.len() {
            if chunk[j].2 < chunk[lo].2 {
                lo = j;
            }
            if chunk[j].2 > chunk[hi].2 {
                hi = j;
            }
        }
        indices.extend([i * size + lo, i * size + hi]);
        if output {
            let values = chunk
                .iter()
                .enumerate()
                .filter_map(|(j, r)| r.3.map(|v| (j, v)));
            if let Some((j, _)) = values.clone().min_by(|a, b| a.1.total_cmp(&b.1)) {
                indices.push(i * size + j);
            }
            if let Some((j, _)) = values.max_by(|a, b| a.1.total_cmp(&b.1)) {
                indices.push(i * size + j);
            }
        }
    }
    indices.sort_unstable();
    indices.dedup();
    indices.into_iter().map(|i| rows[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_uses_real_samples_at_one_khz_without_filling_gaps() {
        let rows: Vec<Row> = (-1000..=6000)
            .map(|i| {
                (
                    i as f64 / 2000.,
                    if i < 0 { 0. } else { 1. },
                    i as f64,
                    None,
                )
            })
            .collect();
        let points = plot_samples(&rows, 0.0005, 120_002);
        assert_eq!(points.len(), 3501);
        assert_eq!(points[500], rows[1000]);
        assert!(points
            .windows(2)
            .all(|w| (w[1].0 - w[0].0 - 0.001).abs() < 1e-10));
        let sparse: Vec<Row> = rows.iter().step_by(4).copied().collect();
        assert_eq!(plot_samples(&sparse, 0.002, 120_002), sparse);
        let gap: Vec<Row> = rows
            .into_iter()
            .filter(|r| r.0 <= 0. || r.0 >= 1.)
            .collect();
        assert_eq!(plot_samples(&gap, 0.0005, 120_002)[501].0, 1.);
    }

    fn recording() -> Recording {
        let mut csv = String::from("Index,Time,x,y,u\n");
        for i in 0..=40 {
            let x = if (10..30).contains(&i) { 10 } else { 0 };
            let y = match i {
                0..=10 => 0,
                11 => 1,
                12 => 5,
                13 => 9,
                14 => 12,
                15..=30 => 10,
                31 => 9,
                32 => 5,
                33 => 1,
                34 => -2,
                _ => 0,
            };
            csv.push_str(&format!(
                "{i},{i},{x},{y},{}\n",
                if i < 15 { -5 } else { 0 }
            ));
        }
        Recording::read(csv.as_bytes()).unwrap()
    }

    fn run(r: &Recording, q: Value) -> Value {
        serde_json::from_str(&r.response(&q.to_string())).unwrap()
    }

    fn close(v: &Value, want: f64) {
        assert!((v.as_f64().unwrap() - want).abs() < 1e-8, "{v} != {want}");
    }

    #[test]
    fn first_history_and_latest_math() {
        let mut r = recording();
        let a = run(
            &r,
            json!({"target":0,"feedback":1,"output":2,"limit":5,"start":0,"end":40,"maxPoints":8}),
        );
        assert_eq!(a["truncated"], true, "{a}");
        close(&a["trigger"], 10.);
        close(&a["end"], 29.);
        let m = &a["metrics"];
        close(&m["delay"], 1.);
        close(&m["rise"], 2.);
        close(&m["peakTime"], 4.);
        close(&m["overshoot"], 20.);
        close(&m["settling"], 5.);
        close(&m["error"], 0.);
        close(&m["saturation"], 500. / 19.);
        close(&m["iae"], 22.);
        close(&m["rmse"], (161_f64 / 19.).sqrt());
        let points = a["points"].as_array().unwrap();
        assert!(points.len() <= 8 && points.iter().any(|p| p[2] == 12.));
        r.scope.columns.push(r.channels.remove(1));
        let b = run(&r, json!({"target":0,"feedback":2,"post":10,"pre":4}));
        close(&b["trigger"], 30.);
        close(&b["metrics"]["overshoot"], 20.);
        assert!(b["metrics"]["saturation"].is_null());
        assert_eq!(b["complete"], true);
    }

    #[test]
    fn manual_edge_pinned_selection_and_pending_response() {
        let r = recording();
        let a = run(&r, json!({"target":0,"feedback":1,"start":10,"end":25}));
        close(&a["trigger"], 10.);
        let b = run(
            &r,
            json!({"target":0,"feedback":1,"start":0,"end":40,"trigger":30}),
        );
        close(&b["trigger"], 30.);
        let c = run(&r, json!({"target":0,"feedback":1,"post":20}));
        assert_eq!(c["complete"], false);
        let rows: Vec<_> = (0..100)
            .map(|i| (i as f64, 0., 0., Some(if i == 75 { 9. } else { 0. })))
            .collect();
        assert!(decimate(&rows, 12).iter().any(|r| r.3 == Some(9.)));
    }

    #[test]
    fn auto_waits_for_post_window_and_respects_hold() {
        let r = recording();
        let a = run(
            &r,
            json!({"target":0,"feedback":1,"after":8,"post":18,"pre":2,"hold":16}),
        );
        close(&a["trigger"], 10.);
        close(&a["start"], 8.);
        assert_eq!(a["complete"], true);
        assert_eq!(a["settled"], false);
        let b = run(
            &r,
            json!({"target":0,"feedback":1,"after":10.001,"post":16}),
        );
        close(&b["trigger"], 30.);
        assert_eq!(b["complete"], false);
        assert_eq!(b["settled"], false);
    }

    #[test]
    fn wrapped_angles_and_unsettled_tail() {
        let mut r = recording();
        let times: Vec<_> = (0..=40).map(f64::from).collect();
        r.channels[0].set_owned_samples(
            times.clone(),
            (0..=40).map(|i| if i < 10 { 359. } else { 1. }).collect(),
        );
        r.channels[1].set_owned_samples(
            times,
            (0..=40).map(|i| if i <= 10 { 359. } else { 0. }).collect(),
        );
        let a = run(
            &r,
            json!({"target":0,"feedback":1,"period":360,"start":0,"end":40}),
        );
        close(&a["from"], 359.);
        close(&a["to"], 361.);
        assert_eq!(a["settled"], false);
        assert!(a["metrics"]["rise"].is_null());
        assert!(a["metrics"]["settling"].is_null());
        close(&a["metrics"]["error"], 1.);
    }

    #[test]
    fn gaps_do_not_contribute_area_or_fake_crossings() {
        let rows =
            [0., 1., 2., 10., 11., 12.].map(|t| (t, 1., if t < 10. { 0. } else { 1. }, None));
        let (m, gaps) = measure(&rows, 0., 1., 0.02, 0., 1., 0.2);
        assert_eq!(gaps, 1);
        assert!(m["delay"].is_null());
        close(&m["iae"], 2.);
        close(&m["rmse"], 0.5_f64.sqrt());
        close(&m["settling"], 10.);
    }

    #[test]
    fn reject_noise_spike_and_invalid_requests() {
        let x: Vec<_> = (0..100)
            .map(|i| {
                (
                    f64::from(i),
                    if i == 50 {
                        20.
                    } else {
                        f64::from(i % 3) * 0.01
                    },
                )
            })
            .collect();
        assert!(steps(&x, 0.).is_empty());
        let r = recording();
        for q in [
            json!({}),
            json!({"target":0,"feedback":99}),
            json!({"target":0,"feedback":1,"threshold":11,"start":0,"end":40}),
        ] {
            assert_eq!(run(&r, q)["ok"], false);
        }
    }
}
