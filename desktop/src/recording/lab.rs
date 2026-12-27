//! Copy only the requested raw interval on the GUI thread. All resampling,
//! FFTs, model fitting and serialization run on an owned worker snapshot.
use super::{frequency, timing, Recording};
use serde_json::{json, Value};

pub(super) type Trace = Vec<(f64, f64)>;
pub struct LabJob {
    q: Value,
    traces: Vec<Trace>,
}

impl Recording {
    pub fn lab_job(&self, request: &str) -> Result<Box<LabJob>, String> {
        let mut q: Value = serde_json::from_str(request).map_err(|_| "请求格式错误")?;
        if !q.is_object() {
            return Err("需要分析参数".into());
        }
        if q["nfft"].is_null() {
            q["nfft"] = json!(4096)
        }
        if q["nfft"].as_u64().is_none() {
            return Err("FFT 点数须为整数".into());
        }
        if q["kind"] == "identify"
            && (q["datasets"].is_array()
                || q["captureIds"].as_array().is_some_and(|a| !a.is_empty()))
        {
            return Ok(Box::new(LabJob { q, traces: vec![] }));
        }
        let end = q["end"].as_f64().unwrap_or(self.end).min(self.end);
        let start = q["start"]
            .as_f64()
            .unwrap_or(end - q["seconds"].as_f64().unwrap_or(12.))
            .max(self.start);
        if end <= start {
            return Err("分析时间范围无效".into());
        }
        let mut traces = Vec::new();
        let indices = match q["kind"].as_str() {
            Some("identify") => q["indices"]
                .as_array()
                .filter(|v| (2..=24).contains(&v.len()))
                .ok_or("请检查辨识通道数")?
                .clone(),
            Some("filter" | "waterfall") => vec![q["xi"].clone()],
            _ => vec![q["xi"].clone(), q["yi"].clone()],
        };
        let limit = 524288.min(4_000_000 / indices.len());
        for index in indices {
            let c = index
                .as_u64()
                .and_then(|i| self.channel(i as usize))
                .ok_or("请选择有效采样通道")?;
            let ts = c.times(&self.shared_t);
            let a = ts.partition_point(|&t| t < start);
            let b = ts.partition_point(|&t| t <= end);
            if b - a < 16 || b - a > limit {
                return Err(format!("每路需要 16 至 {limit} 个原始点，请调整区间"));
            }
            if c.archive
                .range(start, end)
                .iter()
                .any(|v| v.last.0 >= start)
            {
                return Err("压缩历史不能用于精确分析，请打开原始会话".into());
            }
            traces.push(
                ts[a..b]
                    .iter()
                    .copied()
                    .zip(c.y[a..b].iter().copied())
                    .collect(),
            );
        }
        if q["kind"] == "shadow" {
            let id = q["algorithm"].as_str().unwrap_or_default();
            q["timing"] = self
                .scope
                .math
                .as_ref()
                .map(|m| m.latency(id))
                .unwrap_or_default();
        }
        Ok(Box::new(LabJob { q, traces }))
    }
}

fn period(data: &Trace) -> Result<f64, String> {
    let mut d: Vec<_> = data.windows(2).map(|p| p[1].0 - p[0].0).collect();
    let mid = d.len() / 2;
    let step = *d.select_nth_unstable_by(mid, f64::total_cmp).1;
    if step <= 0.
        || d.iter().any(|&v| v < 0. || v > step * 5.)
        || data.iter().any(|p| !p.1.is_finite() || !p.0.is_finite())
    {
        return Err("区间存在采样缺口或无效点，请缩短区间".into());
    }
    Ok((data.last().unwrap().0 - data[0].0) / (data.len() - 1) as f64)
}
fn align(data: &Trace, t: f64, fs: f64, n: usize) -> Vec<f64> {
    let mut j = 0;
    (0..n)
        .map(|i| {
            let at = t + i as f64 / fs;
            while j + 1 < data.len() && data[j + 1].0 <= at {
                j += 1
            }
            let (a, x) = data[j];
            if j + 1 == data.len() {
                return x;
            }
            let (b, y) = data[j + 1];
            x + (y - x) * (at - a) / (b - a)
        })
        .collect()
}
impl LabJob {
    pub fn lab_result(&self) -> String {
        self.evaluate()
            .unwrap_or_else(|e| json!({"ok":false,"error":e}))
            .to_string()
    }
    pub(crate) fn evaluate(&self) -> Result<Value, String> {
        let q = &self.q;
        if q["kind"] == "identify" && self.traces.is_empty() {
            if q["captureIds"].as_array().is_some_and(|a| !a.is_empty()) {
                return crate::identify::captures(q, super::blackbox::directory()?);
            }
            return crate::identify::datasets(q);
        }
        if q["kind"] == "shadow" {
            return super::shadow::compare(&self.traces[0], &self.traces[1], &q["timing"]);
        }
        let start = self
            .traces
            .iter()
            .map(|v| v[0].0)
            .fold(f64::NEG_INFINITY, f64::max);
        let end = self
            .traces
            .iter()
            .map(|v| v.last().unwrap().0)
            .fold(f64::INFINITY, f64::min);
        let mut step = 0_f64;
        for v in &self.traces {
            step = step.max(period(v)?)
        }
        let source = 1. / step;
        let fs = match q["fs"].as_f64() {
            Some(v) if v != 0. => v,
            _ => source,
        };
        if !fs.is_finite() || fs <= 0. || fs > source * 1.05 {
            return Err("指定采样率超出源数据能力".into());
        }
        let count = ((end - start) * fs + 1.000001).floor() as usize;
        if !(16..=524288).contains(&count) {
            return Err("通道没有足够的重叠样本".into());
        }
        if q["kind"] == "identify" {
            let columns: Vec<_> = self
                .traces
                .iter()
                .map(|v| align(v, start, fs, count))
                .collect();
            let rows = (0..count)
                .map(|i| {
                    std::iter::once(start + i as f64 / fs)
                        .chain(columns.iter().map(|v| v[i]))
                        .collect()
                })
                .collect();
            return crate::identify::fit(q, rows, None);
        }
        let lo = q["fmin"].as_f64().unwrap_or(0.);
        let hi = q["fmax"].as_f64().unwrap_or(fs / 2.);
        if lo < 0. || lo >= hi || lo >= fs / 2. {
            return Err("分析频段无效".into());
        }
        let size = q["nfft"].as_u64().unwrap_or(4096);
        if !size.is_power_of_two()
            || !(256..=65536).contains(&size)
            || !(0.0..=0.9).contains(&q["overlap"].as_f64().unwrap_or(0.5))
        {
            return Err("FFT 点数或重叠率无效".into());
        }
        let x = align(&self.traces[0], start, fs, count);
        let y = self
            .traces
            .get(1)
            .map(|v| align(v, start, fs, count))
            .unwrap_or_default();
        let mut out = match q["kind"].as_str() {
            Some("frequency") => frequency::analyze(&x, &y, fs, q)?,
            Some("delay") => timing::delay(&x, &y, fs, q)?,
            Some("waterfall") => timing::waterfall(&x, fs, q)?,
            Some("filter") => crate::filters::preview(&x, fs, q)?,
            _ => return Err("未知分析类型".into()),
        };
        out["ok"] = json!(true);
        out["fs"] = json!(fs);
        out["sourceHz"] = json!(source);
        out["start"] = json!(start);
        out["end"] = json!(end);
        out["samples"] = json!(count);
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asynchronous_grid_and_gap() {
        let mut x = vec![(0., 1.), (0.01, 2.), (0.02, 3.), (0.03, 4.)];
        assert_eq!(align(&x, 0.005, 100., 2), [1.5, 2.5]);
        x.push((1., 5.));
        assert!(period(&x).is_err());
    }
}
