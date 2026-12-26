//! Probe-owned periodic writes. Only snapshots and timestamped plot points cross back to Qt.
use super::{ProbeOp, Sampler};
use crate::{
    ai_engine::InternalInjectorBinding,
    http_bridge::io::{Memory, Target},
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Window {
    last: Option<Instant>,
    intervals: VecDeque<f64>,
    count: u64,
    late: u64,
    saturated: u64,
}
#[derive(Default)]
pub(crate) struct Stats(Mutex<Window>);
impl Stats {
    fn record(&self, now: Instant, period: f64, saturated: u64, lane_late: Option<bool>) -> bool {
        let mut w = self.0.lock().unwrap();
        let mut late = false;
        if let Some(prev) = w.last.replace(now) {
            let dt = now.saturating_duration_since(prev).as_secs_f64();
            late = dt > 1.5 * period;
            if w.intervals.len() == 256 {
                w.intervals.pop_front();
            }
            w.intervals.push_back(dt * 1000.);
        }
        w.count += 1;
        w.saturated += saturated;
        w.late += u64::from(lane_late.unwrap_or(late));
        late
    }
    pub fn fill(&self, v: &mut Value) {
        let w = self.0.lock().unwrap().clone();
        let mut dt = Vec::from(w.intervals);
        dt.sort_unstable_by(f64::total_cmp);
        let total = dt.iter().sum::<f64>();
        v["write_count"] = json!(w.count);
        v["actual_write_hz"] = json!(if total > 0. {
            1000. * dt.len() as f64 / total
        } else {
            0.
        });
        v["p95_dt_ms"] = json!(dt
            .get((dt.len() * 95).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or_default());
        v["max_dt_ms"] = json!(dt.last().copied().unwrap_or_default());
        v["late_count"] = json!(w.late);
        v["saturation_count"] = json!(w.saturated);
    }
    pub fn info(&self) -> Value {
        let mut v = json!({});
        self.fill(&mut v);
        v
    }
}
pub(crate) struct Status {
    pub valid: AtomicBool,
    pub stats: Stats,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            valid: AtomicBool::new(true),
            stats: Stats::default(),
        }
    }
}

// Sampler::op replies synchronously on this very thread. Never enqueue a command to ourselves.
struct Direct<'a, S>(&'a mut S);
impl<S: Sampler> Memory for Direct<'_, S> {
    fn read_mem(&mut self, addr: u32, len: usize) -> Result<Vec<u8>, String> {
        let (reply, rx) = mpsc::channel();
        self.0.op(ProbeOp::ReadMem { addr, len, reply });
        rx.try_recv().map_err(|_| "missing probe read result")?
    }
    fn write_mem(&mut self, addr: u32, data: Vec<u8>) -> Result<(), String> {
        let (reply, rx) = mpsc::channel();
        self.0.op(ProbeOp::WriteMem { addr, data, reply });
        rx.try_recv().map_err(|_| "missing probe write result")?
    }
}

pub(crate) type Points = Arc<Mutex<VecDeque<(Instant, String, f64)>>>;
pub(crate) struct Job {
    pub program: InternalInjectorBinding,
    pub inputs: Vec<(Option<usize>, Target)>,
    pub outputs: Vec<Option<Target>>,
    pub status: Arc<Status>,
    pub total: Arc<Stats>,
    pub points: Points,
    pub done: Box<dyn FnOnce(Option<String>) + Send>,
    pub start: Instant,
}
impl Job {
    fn point(&self, now: Instant, name: &str, value: f64) {
        if let Ok(mut q) = self.points.try_lock() {
            if q.len() == 4096 {
                q.pop_front();
            }
            q.push_back((now, name.into(), value));
        }
    }
    fn step(&mut self, port: &mut impl Memory, latest: &[f64]) -> Result<bool, String> {
        if !self.status.valid.load(Ordering::Acquire) {
            return Ok(false);
        }
        let t = self.start.elapsed().as_secs_f64();
        if self.program.expired(t) {
            return Ok(false);
        }
        if !self.program.due(t) {
            return Ok(true);
        }
        let mut x = Vec::with_capacity(self.inputs.len());
        for (index, target) in &self.inputs {
            if !self.status.valid.load(Ordering::Acquire) {
                return Ok(false);
            }
            let value = match index.and_then(|i| latest.get(i)) {
                Some(v) => *v,
                None => target.read(port)?[0],
            };
            if !value.is_finite() {
                return Err("non-finite input".into());
            }
            x.push(value);
        }
        let values = self
            .program
            .evaluate(self.start.elapsed().as_secs_f64(), &x)?;
        if values.is_empty() {
            return Ok(false);
        }
        let mut saturated = 0;
        for ((o, target), (name, y, clipped)) in self
            .program
            .binding
            .outputs
            .iter()
            .zip(&self.outputs)
            .zip(values)
        {
            if !self.status.valid.load(Ordering::Acquire) {
                return Ok(false);
            }
            if let Some(target) = target {
                target.write(port, target.encode(&json!(y))?, &self.status.valid)?;
            } else if o.target != name {
                self.point(Instant::now(), &o.target, y);
            }
            self.point(Instant::now(), &name, y);
            saturated += u64::from(clipped);
        }
        // Count one successful control update, independent of the number of output lanes.
        let now = Instant::now();
        let late = self
            .status
            .stats
            .record(now, self.program.period(), saturated, None);
        self.total
            .record(now, self.program.period(), saturated, Some(late));
        Ok(true)
    }
    fn finish(self, port: &mut impl Memory, mut error: Option<String>) {
        self.status.valid.store(false, Ordering::Release);
        for (o, target) in self.program.binding.outputs.iter().zip(&self.outputs) {
            if let Some(target) = target {
                if let Err(e) = target
                    .encode(&json!(o.safe))
                    .and_then(|b| target.write(port, b, &AtomicBool::new(true)))
                {
                    error = Some(format!(
                        "{} 安全值失败 · {} · {e}",
                        error.unwrap_or_default(),
                        o.target
                    ));
                    continue;
                }
            } else if o.target != o.name {
                self.point(Instant::now(), &o.target, o.safe);
            }
            self.point(Instant::now(), &o.name, o.safe);
        }
        (self.done)(error)
    }
}

#[derive(Default)]
pub(super) struct Scheduler {
    jobs: Vec<Job>,
    latest: Vec<f64>,
    pause: Option<Instant>,
}
impl Scheduler {
    pub fn add(&mut self, mut j: Box<Job>) {
        j.start = self.pause.unwrap_or_else(Instant::now);
        j.program.restart(0.);
        if self.jobs.is_empty() {
            j.total.0.lock().unwrap().last = None;
        }
        if !self.jobs.iter().any(|job| !job.inputs.is_empty()) {
            self.latest.clear();
        }
        self.jobs.push(*j);
    }
    pub fn wait(&self) -> Option<Duration> {
        self.jobs
            .iter()
            .map(|j| {
                Duration::from_secs_f64(
                    (j.program.next_deadline() - j.start.elapsed().as_secs_f64()).clamp(0., 86400.),
                )
            })
            .min()
    }
    pub fn capture(&mut self, y: &[f64]) {
        if self.jobs.iter().any(|j| !j.inputs.is_empty()) {
            self.latest.clear();
            self.latest.extend_from_slice(y);
        }
    }
    pub fn invalidate(&mut self) {
        self.latest.clear();
    }
    pub fn reindex(&mut self, names: &[String]) {
        self.invalidate();
        for j in &mut self.jobs {
            for ((index, _), name) in j.inputs.iter_mut().zip(&j.program.binding.inputs) {
                *index = names
                    .iter()
                    .position(|n| n == name || n.strip_suffix("[0]") == Some(name));
            }
        }
    }
    pub fn pause(&mut self) {
        self.pause.get_or_insert_with(Instant::now);
        self.latest.clear();
    }
    pub fn resume(&mut self) {
        if let Some(at) = self.pause.take() {
            let delay = at.elapsed();
            for j in &mut self.jobs {
                j.start += delay;
                for stats in [&j.status.stats, &j.total] {
                    stats.0.lock().unwrap().last = None;
                }
            }
        }
    }
    pub fn run(&mut self, sampler: &mut impl Sampler) {
        let mut port = Direct(sampler);
        let mut i = 0;
        while i < self.jobs.len() {
            let j = &mut self.jobs[i];
            let result = if self.pause.is_some() {
                Ok(j.status.valid.load(Ordering::Acquire))
            } else {
                j.step(&mut port, &self.latest)
            };
            if matches!(result, Ok(true)) {
                i += 1;
            } else {
                self.jobs.remove(i).finish(&mut port, result.err());
            }
        }
    }
    pub fn clear(&mut self, sampler: &mut impl Sampler) {
        for j in self.jobs.drain(..) {
            j.finish(&mut Direct(sampler), None);
        }
    }
}
