//! Read-only analysis. Probe, asynchronous AI/RTT, math and magnitude columns
//! stay separate; a formula can never add a watch to the hardware plan.
use super::{Channel, Recording};
use crate::analysis::Engine;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

#[derive(Default)]
pub(super) struct Scope {
    pub config: Value,
    pub columns: Vec<Channel>,
    pub(super) math: Option<Engine>,
    trigger: Option<Engine>,
    frame: Vec<f64>,
    pub(super) hits: VecDeque<f64>,
    serial: u64,
    scan: Option<Scan>,
    pub span: f64,
    pub pin: Option<f64>,
    last_clock: Option<(bool, f64)>,
}
struct Scan {
    result: mpsc::Receiver<Scope>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
fn number(v: &Value, key: &str, default: f64) -> f64 {
    v[key].as_f64().unwrap_or(default)
}
fn defs(v: &Value) -> &[Value] {
    v["math"].as_array().map_or(&[], Vec::as_slice)
}
fn signature(v: &Value) -> Vec<[&Value; 5]> {
    defs(v)
        .iter()
        .map(|d| {
            [
                &d["name"],
                &d["inputs"],
                &d["expr"],
                &d["algorithm"],
                &d["output"],
            ]
        })
        .collect()
}
impl Scope {
    fn compile(mut config: Value, raw: &[String]) -> Result<Self, String> {
        // A legacy CLI recording starts before Qt restores the same profile.
        // An empty algorithm dictionary must not count as a CSV schema edit.
        if config["algorithms"]
            .as_object()
            .is_some_and(|m| m.is_empty())
        {
            config.as_object_mut().unwrap().remove("algorithms");
        }
        let mut names = raw.to_vec();
        let mut columns = Vec::new();
        if defs(&config).len() > 32 || config.to_string().len() > 512 * 1024 {
            return Err("最多 32 个数学通道，配置上限 512 KiB".into());
        }
        for def in defs(&config) {
            let name = def["name"].as_str().unwrap_or_default();
            if name.trim() != name
                || name.is_empty()
                || name.len() > 128
                || name.chars().any(char::is_control)
                || ["ai.", "nn.", "shadow.", "rtt.", "[模拟] "]
                    .iter()
                    .any(|p| name.starts_with(p))
                || names.iter().any(|n| n == name)
            {
                return Err(format!("无效、保留或重复的通道名 · {name}"));
            }
            names.push(name.into());
            columns.push(Channel::new_synced(name.into(), 0, 0));
        }
        let math = if columns.is_empty() {
            None
        } else {
            Some(Engine::new(
                &json!({"math":config["math"],"algorithms":config["algorithms"],"trigger":{"mode":"free"}}),
                raw,
            )?)
        };
        let tr = &config["trigger"];
        let (mut trigger, mut span) = (None, 0.);
        if !matches!(tr["mode"].as_str(), None | Some("free")) {
            let (pre, post, dwell) = (
                number(tr, "pre", 0.5),
                number(tr, "post", 1.5),
                number(tr, "dwell", 0.),
            );
            span = pre + post.max(dwell);
            if pre < 0. || post < 0. || pre + post <= 0. || span > 300. {
                return Err("前后窗总长须大于 0 且不超过 300 秒（含确认时间）".into());
            }
            trigger = Some(Engine::new(&json!({"math":[],"trigger":tr}), &names)?);
        }
        Ok(Self {
            config,
            columns,
            math,
            trigger,
            span,
            ..Default::default()
        })
    }

    pub(super) fn starting(&self) -> bool {
        self.math.as_ref().is_some_and(Engine::starting)
    }
    pub fn step(&mut self, t: f64, raw: &[f64], boundary: bool) {
        if let Some(m) = &mut self.math {
            m.step(t, raw, boundary);
        }
        let Some(trigger) = &mut self.trigger else {
            return;
        };
        self.frame.clear();
        self.frame.extend_from_slice(raw);
        if let Some(m) = &self.math {
            self.frame.extend_from_slice(m.values());
        }
        if let Some(hit) = trigger.step(t, &self.frame, boundary) {
            if self.hits.len() >= 256 {
                self.hits.pop_front();
            }
            self.hits.push_back(hit);
            self.serial += 1;
            self.pin = Some(hit - number(&self.config["trigger"], "pre", 0.5));
        }
        if trigger.status() == "auto" {
            self.pin = None
        }
    }
    pub fn append(&mut self, idx: usize, origin: usize) {
        if let Some(math) = &self.math {
            for (c, &v) in self.columns.iter_mut().zip(math.values()) {
                if c.y.is_empty() {
                    c.t_offset = idx;
                    let (h1, h2) = super::aligned_heads(idx + origin);
                    c.mip.clear_with_heads(h1, h2);
                }
                c.push_synced(v);
            }
        }
    }
    pub fn values(&self) -> &[f64] {
        self.math.as_ref().map_or(&[], Engine::values)
    }
    pub fn changed_clock(&mut self, timing: crate::stream::Timing) -> bool {
        let clock = (timing.hss, timing.target_ms);
        self.last_clock.replace(clock).is_some_and(|p| p != clock) || timing.boundary
    }
}

impl Recording {
    pub fn scope_sources(&self) -> Vec<String> {
        self.channels[..self.probe_count()]
            .iter()
            .map(|c| c.name.trim_start_matches("[模拟] ").to_owned())
            .collect()
    }
    pub(super) fn reset_scope(&mut self) {
        self.scope =
            Scope::compile(self.scope.config.clone(), &self.scope_sources()).unwrap_or_default();
    }
    pub(super) fn rebind_scope(&mut self) {
        let columns = std::mem::take(&mut self.scope.columns);
        self.reset_scope();
        if self.scope.columns.len() == columns.len() {
            self.scope.columns = columns;
        }
        self.cache.set_analysis(&self.scope.config);
    }
    fn scope_compile(&self, cfg: Value) -> Result<Scope, String> {
        let scope = Scope::compile(cfg, &self.scope_sources())?;
        if scope.columns.iter().any(|c| {
            self.magnitudes.iter().any(|m| m.data.name == c.name)
                || self.channels[self.probe_count()..]
                    .iter()
                    .any(|v| v.name == c.name)
        }) {
            return Err("数学通道与已有通道重名".into());
        }
        Ok(scope)
    }
    pub fn validate_scope(&self, request: &str, sources: &str) -> Result<(), String> {
        let cfg = serde_json::from_str(request).map_err(|e| e.to_string())?;
        let names = serde_json::from_str::<Vec<String>>(sources).map_err(|e| e.to_string())?;
        Scope::compile(cfg, &names).map(|_| ())
    }
    pub fn configure_scope(&mut self, request: &str, sources: &str) -> Result<(), String> {
        if self.stream.is_none() && self.shared_t.is_empty() {
            return self.validate_scope(request, sources);
        }
        let cfg: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
        let mut next = self.scope_compile(cfg)?;
        if self.stream.is_none() && !self.shared_t.is_empty() && self.probe_count() == 0 {
            return Err("缺少同步采样源".into());
        }
        let same = signature(&next.config) == signature(&self.scope.config)
            && next.config["algorithms"] == self.scope.config["algorithms"];
        if self.capture.is_some() && !same {
            return Err("请先结束 CSV 录制再更改数学公式".into());
        }
        if self.stream.is_some() {
            // Re-arming or dragging the level must not erase integrator/filter state.
            if same {
                next.math = self.scope.math.take();
                next.columns = std::mem::take(&mut self.scope.columns);
            }
            self.cache.set_analysis(&next.config);
            self.scope = next;
        } else if !self.shared_t.is_empty() && (next.trigger.is_some() || next.math.is_some()) {
            let n = self.shared_t.len();
            if n.saturating_mul(self.probe_count() + next.columns.len() + 1) > 64 * 1024 * 1024 {
                return Err("重算数据超过 512 MiB，请缩短回放区间".into());
            }
            let mut waiting = Scope::compile(next.config.clone(), &self.scope_sources())?;
            let (tx, result) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let stop = cancel.clone();
            let input = self.analysis_input(0, n);
            std::thread::Builder::new()
                .name("scope-replay".into())
                .spawn(move || {
                    if !input.evaluate(&mut next, &stop) {
                        return;
                    }
                    let _ = tx.send(next);
                })
                .map_err(|e| e.to_string())?;
            waiting.scan = Some(Scan { result, cancel });
            self.scope = waiting;
        } else {
            self.scope = next
        }
        Ok(())
    }
    fn analysis_input(&self, from: usize, end: usize) -> Input {
        let times = &self.shared_t[from..end];
        // Bulk-copy only the requested columns here. Sparse joins, expression
        // evaluation and mipmap construction run on the replay worker.
        let columns = self.channels[..self.probe_count()]
            .iter()
            .map(|c| {
                let ts = c.times(&self.shared_t);
                let a = ts.partition_point(|&t| t < times[0]);
                let b = ts.partition_point(|&t| t <= times[times.len() - 1]);
                let stamps = if c.synced && c.t_offset + a == from && b - a == times.len() {
                    None
                } else {
                    Some(ts[a..b].to_vec())
                };
                (c.y[a..b].to_vec(), stamps)
            })
            .collect();
        let gaps = self
            .breaks
            .iter()
            .skip_while(|(t, _)| *t < times[0])
            .map(|p| p.0)
            .collect();
        Input {
            times: times.to_vec(),
            columns,
            gaps,
        }
    }
    pub fn preview_stats(&self, request: &str, name: &str) -> Result<String, String> {
        let mut scope =
            self.scope_compile(serde_json::from_str(request).map_err(|e| e.to_string())?)?;
        let i = scope
            .columns
            .iter()
            .position(|c| c.name == name)
            .ok_or("找不到预览通道")?;
        let n = self.shared_t.len();
        if n == 0 {
            return Ok(json!({"samples":0,"finite":0}).to_string());
        }
        let input = self.analysis_input(n.saturating_sub(128), n);
        input.evaluate(&mut scope, &AtomicBool::new(false));
        let y = &scope.columns[i].y;
        let values: Vec<_> = y.iter().copied().filter(|x| x.is_finite()).collect();
        Ok(json!({"samples":y.len(),"finite":values.len(),"last":y.last(),
            "min":values.iter().copied().reduce(f64::min),"max":values.iter().copied().reduce(f64::max),
            "mean":values.iter().sum::<f64>() / values.len() as f64,
            "start":input.times.first(),"end":input.times.last()}).to_string())
    }
    pub fn preview_scope(&self, request: &str, name: &str) -> Result<String, String> {
        let mut s =
            self.scope_compile(serde_json::from_str(request).map_err(|e| e.to_string())?)?;
        let Some(i) = s.columns.iter().position(|c| c.name == name) else {
            return Ok("配置有效".into());
        };
        let n = self.shared_t.len();
        if n > 0 {
            let input = self.analysis_input(n.saturating_sub(128), n);
            input.evaluate(&mut s, &AtomicBool::new(false));
            let v = s.values()[i];
            if v.is_finite() {
                return Ok(format!("{v:.6} · 最近 {} 帧", input.times.len()));
            }
        }
        Ok("暂无有效样本".into())
    }
    pub fn scope_state(&mut self, command: &str) -> String {
        if let Some(scan) = self.scope.scan.as_ref() {
            match scan.result.try_recv() {
                Ok(done) => self.scope = done,
                Err(mpsc::TryRecvError::Empty) => return json!({"status":"busy"}).to_string(),
                Err(_) => {
                    self.scope.scan = None;
                    return json!({"status":"error"}).to_string();
                }
            }
        }
        let s = &mut self.scope;
        if command == "force" {
            if let Some(e) = &mut s.trigger {
                e.force()
            }
        }
        let status = s.trigger.as_ref().map_or("free", Engine::status);
        json!({"algorithm_errors":s.math.as_ref().map(Engine::algorithm_errors),"status":status,"serial":s.serial,"hits":s.hits,"first":self.shared_t.first()})
            .to_string()
    }
    pub fn trigger_snapshot(&self, zero: f64) -> Result<Box<Self>, String> {
        let tr = &self.scope.config["trigger"];
        let valid = self.scope.hits.iter().any(|hit| (hit - zero).abs() <= 1e-10);
        if !valid {
            return Err("捕获已过期".into());
        }
        self.interval_snapshot(zero, number(tr, "pre", 0.5), number(tr, "post", 1.5))
    }
    pub(super) fn interval_snapshot(&self, zero: f64, pre: f64, post: f64) -> Result<Box<Self>, String> {
        let lo = zero - pre;
        let hi = zero + post;
        let ts = &self.shared_t;
        let a = ts.partition_point(|&t| t < lo);
        let b = ts.partition_point(|&t| t <= hi);
        if a >= b || ts[a] > zero + 1e-10 {
            return Err("捕获已过期".into());
        }
        let mut out = Self {
            shared_t: ts[a..b].to_vec(),
            ..Default::default()
        };
        out.breaks = self
            .breaks
            .iter()
            .copied()
            .filter(|&(t, _)| t >= lo && t <= hi)
            .collect();
        for (i, c) in self.channels[..self.probe_count()]
            .iter()
            .chain(&self.scope.columns)
            .enumerate()
        {
            let times = c.times(ts);
            let range = times.partition_point(|&t| t < lo)..times.partition_point(|&t| t <= hi);
            out.channels.push(Channel {
                name: if i < self.probe_count() {
                    c.name.clone()
                } else {
                    format!("ƒx {}", c.name)
                },
                y: c.y[range.clone()].to_vec(),
                t_own: times[range].to_vec(),
                ..Default::default()
            });
        }
        Ok(Box::new(out))
    }
}
struct Input {
    times: Vec<f64>,
    columns: Vec<(Vec<f64>, Option<Vec<f64>>)>,
    gaps: Vec<f64>,
}
impl Input {
    fn evaluate(&self, scope: &mut Scope, stop: &AtomicBool) -> bool {
        let mut frame = vec![0.; self.columns.len()];
        let mut cursors = vec![0; self.columns.len()];
        let mut gaps = self.gaps.iter().copied().peekable();
        for (i, &t) in self.times.iter().enumerate() {
            if i % 1024 == 0 && stop.load(Ordering::Relaxed) {
                return false;
            }
            for ((values, stamps), (j, v)) in
                self.columns.iter().zip(cursors.iter_mut().zip(&mut frame))
            {
                *v = if let Some(ts) = stamps {
                    if ts.get(*j) == Some(&t) {
                        *j += 1;
                        values[*j - 1]
                    } else {
                        f64::NAN
                    }
                } else {
                    values[i]
                };
            }
            let boundary = gaps.next_if(|&time| time <= t).is_some();
            scope.step(t, &frame, boundary);
            scope.append(i, 0);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{recording::streaming_tests::wait_for, stream::Stream};
    fn config() -> Value {
        json!({"math":[{"name":"err","expr":"wrap180(A-B)","inputs":["ref","yaw"]}],
        "trigger":{"mode":"single","kind":"rise","source":"err","level":5,"pre":0.011,"post":0.015,"dwell":0.005}})
    }
    #[test]
    fn single_captures_math_without_stopping_probe_or_changing_capture_schema() {
        let mut r = Recording::streaming(
            vec!["[模拟] ref".into(), "[模拟] yaw".into()],
            Stream::spawn(|t| Ok(vec![if t < 0.04 { 179. } else { -170. }, 179.])),
        );
        assert!(r
            .validate_scope(&config().to_string(), r#"["ref"]"#)
            .is_err());
        r.validate_scope(&config().to_string(), r#"["ref","yaw"]"#)
            .unwrap();
        assert!(r.scope.columns.is_empty());
        r.configure_scope(&config().to_string(), "[]").unwrap();
        let path = std::env::temp_dir().join(format!("scope-{}.csv", std::process::id()));
        r.record(path.to_str().unwrap()).unwrap();
        let mut restored = config();
        restored["algorithms"] = json!({});
        r.configure_scope(&restored.to_string(), "[]").unwrap();
        assert!(r.configure_scope("{}", "[]").is_err());
        wait_for(&mut r, |r| r.end > 0.090);
        r.end_capture().unwrap();
        assert_eq!(r.at(2, 1.), 11.);
        assert_eq!(r.scope.hits.len(), 1);
        let hit = r.scope.hits[0];
        assert!(hit >= 0.04 && r.end > hit + 0.015);
        let snap = r.trigger_snapshot(hit).unwrap();
        assert!(snap.shared_t[0] >= hit - 0.011 && *snap.shared_t.last().unwrap() <= hit + 0.015);
        assert_eq!(snap.channels[2].name, "ƒx err");
        let csv = Recording::read(std::fs::File::open(&path).unwrap()).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(csv.names()[2], "ƒx err");
        assert_eq!(csv.at(2, 1.), 11.);
        assert_eq!(r.probe_count(), 2);
        let before = r.scope.columns[0].y.len();
        r.configure_scope(&config().to_string(), "[]").unwrap();
        assert_eq!(r.scope.columns[0].y.len(), before);
        r.scope_state("force");
        let now = r.end;
        wait_for(&mut r, |r| r.end > now + 0.04);
        assert!(r.scope.hits[0] > now);
        r.run(false);
        r.run(true);
        assert!(r.scope.hits.is_empty());
        assert!(r.scope.columns[0].y.is_empty());
    }
    #[test]
    fn replay_recalculates_after_index_gap_and_ignores_stale_scan() {
        let mut r=Recording::read(&b"Index,Time,ref,yaw\n0,0,2,2\n3,0.01,10,2\n4,0.02,10,2\n5,0.03,1,1\n6,0.04,10,2\n7,0.05,11,2\n8,0.06,12,2\n"[..]).unwrap();
        let mut cfg = config();
        cfg["math"][0]["expr"] = json!("B");
        r.configure_scope(&cfg.to_string(), "[]").unwrap();
        r.configure_scope(&config().to_string(), "[]").unwrap();
        for _ in 0..500 {
            if !r.scope_state("").contains("busy") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(r.scope.hits, VecDeque::from([0.04]));
        assert_eq!(r.scope.columns[0].y, [0., 8., 8., 0., 8., 9., 10.]);
        let stats: Value =
            serde_json::from_str(&r.preview_stats(&config().to_string(), "err").unwrap()).unwrap();
        assert_eq!(stats["samples"], 7);
        assert_eq!(stats["max"], 10.);
        assert_eq!(r.ai_samples("err", 0.).unwrap().1, &[10.]);
        assert_eq!(r.interval(2, 0., 0.06, "折线")[5], 10.);
        assert_eq!(r.at(2, 1.), 10.);
        assert!(!r.points(2, 200, 1., 1.).is_empty());
        assert!(!r
            .preview_scope(&config().to_string(), "err")
            .unwrap()
            .is_empty());
        let mut bad = config();
        bad["math"][0]["name"] = json!("ref");
        assert!(r.configure_scope(&bad.to_string(), "[]").is_err());
        assert_eq!(r.at(2, 1.), 10.);
    }

    #[test]
    fn computed_columns_feed_xy_spectrum_fit_and_export() {
        let mut r = Recording::demo();
        r.configure_scope(
            r#"{"math":[{"name":"double","inputs":["sin"],"expr":"2*A"}]}"#,
            "[]",
        )
        .unwrap();
        for _ in 0..2500 {
            if !r.scope_state("").contains("busy") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(r.at(2, 1.), r.at(0, 1.) * 2.);
        let fft: Value =
            serde_json::from_str(&r.spectra(0., 1., r#"{"channels":[{"id":2}]}"#)).unwrap();
        assert_eq!(fft[0]["id"], 2);
        let fit: Value = serde_json::from_str(&r.fit_interval(2, 0., 0.1, "{}")).unwrap();
        assert_eq!(fit["ok"], true);
        assert_ne!(
            r.xy(r#"{"x":0,"y":2,"end":1,"win_secs":1,"width":300,"height":160}"#),
            "null"
        );
        let snapshot = r.history_snapshot();
        assert_eq!(snapshot.names()[2], "ƒx double");
        assert_eq!(snapshot.at(2, 1.), snapshot.at(0, 1.) * 2.);
    }
}
