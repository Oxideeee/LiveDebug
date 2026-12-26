//! Live and shadow signal generator, LQR matrix controller, and MLP policy evaluator (#23).
use serde_json::{json, Value};
use std::f64::consts::TAU;

fn clamp_opt(v: f64, lo: Option<f64>, hi: Option<f64>) -> f64 {
    let mut x = v;
    if let Some(a) = lo.filter(|v| v.is_finite()) {
        x = x.max(a);
    }
    if let Some(b) = hi.filter(|v| v.is_finite()) {
        x = x.min(b);
    }
    x
}

fn eval_signal(spec: &Value, t: f64) -> Result<f64, String> {
    let kind = spec["kind"].as_str().unwrap_or("const");
    let amp = spec["amp"].as_f64().unwrap_or(1.0);
    let offset = spec["offset"].as_f64().unwrap_or(0.0);
    let freq = spec["freq_hz"].as_f64().unwrap_or(1.0).max(0.0);
    let phase = spec["phase"].as_f64().unwrap_or(0.0);
    let val = match kind {
        "const" => spec["value"].as_f64().unwrap_or(offset),
        "sine" => offset + amp * (TAU * freq * t + phase).sin(),
        "square" => {
            let duty = spec["duty"].as_f64().unwrap_or(0.5).clamp(0.01, 0.99);
            offset
                + if (freq * t + phase / TAU).rem_euclid(1.) < duty {
                    amp
                } else {
                    -amp
                }
        }
        "triangle" => {
            let cyc = (freq * t + phase / TAU).rem_euclid(1.0);
            let tri = 1.0 - 4.0 * (cyc - 0.5).abs();
            offset + amp * tri
        }
        "ramp" => offset + t * spec["slope"].as_f64().unwrap_or(amp),
        "step" => {
            let t_step = spec["t_step"].as_f64().unwrap_or(0.0);
            let low = spec["low"].as_f64().unwrap_or(offset);
            let high = spec["high"].as_f64().unwrap_or(offset + amp);
            if t >= t_step {
                high
            } else {
                low
            }
        }
        "chirp" => {
            let f0 = spec["f0_hz"].as_f64().unwrap_or(0.5).max(0.0);
            let f1 = spec["f1_hz"].as_f64().unwrap_or(5.0).max(0.0);
            let dur = spec["duration_s"].as_f64().unwrap_or(5.0).max(1e-6);
            let u = t.rem_euclid(dur);
            let k = (f1 - f0) / dur;
            offset + amp * (TAU * (f0 * u + 0.5 * k * u * u) + phase).sin()
        }
        _ => return Err(format!("unsupported signal kind: {kind}")),
    };
    if !val.is_finite() {
        return Err("non-finite signal output".into());
    }
    Ok(clamp_opt(val, spec["min"].as_f64(), spec["max"].as_f64()))
}

fn eval_lqr(spec: &Value, state: &[f64]) -> Result<Vec<f64>, String> {
    let k_mat = spec["K"].as_array().ok_or("LQR requires 2D matrix K")?;
    let x_ref: Vec<f64> = spec["x_ref"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_else(|| vec![0.0; state.len()]);
    let u_ff: Vec<f64> = spec["u_ff"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_else(|| vec![0.0; k_mat.len()]);
    let lo = spec["min"].as_f64();
    let hi = spec["max"].as_f64();
    let mut out = Vec::with_capacity(k_mat.len());
    for (row_idx, row_v) in k_mat.iter().enumerate() {
        let row = row_v.as_array().ok_or("invalid K row")?;
        if row.len() != state.len() {
            return Err(format!(
                "LQR dimension mismatch: row {} has {} cols, state has {}",
                row_idx,
                row.len(),
                state.len()
            ));
        }
        let mut acc = u_ff.get(row_idx).copied().unwrap_or(0.0);
        for (j, kv) in row.iter().enumerate() {
            let k_ij = kv.as_f64().ok_or("non-numeric K entry")?;
            let err = state[j] - x_ref.get(j).copied().unwrap_or(0.0);
            acc -= k_ij * err;
        }
        if !acc.is_finite() {
            return Err("non-finite LQR output".into());
        }
        out.push(clamp_opt(acc, lo, hi));
    }
    Ok(out)
}

pub(crate) mod expr;
mod mlp;

fn merged(a: &Value) -> Value {
    let mut spec = a.clone();
    if let (Some(obj), Some(params)) = (spec.as_object_mut(), a["params"].as_object()) {
        obj.extend(params.clone())
    }
    spec
}

enum Policy {
    Expressions(Vec<expr::Expr>),
    Network(Vec<mlp::Layer>),
}
impl Policy {
    fn prepare(mode: &str, spec: &Value, inputs: &[String]) -> Result<Self, String> {
        match mode {
            "expr" => Ok(Self::Expressions(expr::compile(spec, inputs)?)),
            "mlp" => Ok(Self::Network(mlp::load(spec)?)),
            _ => Err("invalid policy".into()),
        }
    }
    fn run(&self, t: f64, x: &[f64], count: Option<usize>) -> Result<Vec<f64>, String> {
        match self {
            Self::Expressions(es) => (0..count.unwrap_or(es.len()))
                .map(|i| es[i.min(es.len() - 1)].eval(t, x))
                .collect(),
            Self::Network(layers) => {
                let mut y = mlp::eval(layers, x)?;
                if let Some(n) = count {
                    y.resize(n, 0.)
                }
                Ok(y)
            }
        }
    }
}
fn shadow_policy(mode: &str, a: &Value) -> Result<Vec<f64>, String> {
    let s = merged(a);
    let x: Vec<f64> = serde_json::from_value(s.get("state").cloned().unwrap_or(json!([])))
        .map_err(|_| "expected numeric state")?;
    let inputs: Vec<String> = serde_json::from_value(s.get("inputs").cloned().unwrap_or(json!([])))
        .map_err(|_| "invalid inputs")?;
    let policy = Policy::prepare(mode, &s, &inputs)?;
    let mut y = policy.run(s["t"].as_f64().unwrap_or(0.), &x, None)?;
    for v in &mut y {
        *v = clamp_opt(*v, s["min"].as_f64(), s["max"].as_f64())
    }
    Ok(y)
}

/// Evaluate a shadow-only signal, expression, LQR gain, or MLP policy.
pub fn eval_shadow(args: &Value) -> Value {
    let mode = args["mode"].as_str().unwrap_or("signal");
    match mode {
        "signal" => {
            let t = args["t"].as_f64().unwrap_or(0.0);
            match eval_signal(args, t) {
                Ok(v) => {
                    json!({"ok": true, "shadow": true, "mode": "signal", "t": t, "output": [v]})
                }
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        "lqr" => {
            let Some(state) = args["state"]
                .as_array()
                .and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>())
            else {
                return json!({"ok": false, "error": "LQR requires numeric state array"});
            };
            match eval_lqr(args, &state) {
                Ok(u) => json!({"ok": true, "shadow": true, "mode": "lqr", "output": u}),
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        "expr" | "mlp" => match shadow_policy(mode, args) {
            Ok(output) => json!({"ok":true,"shadow":true,"mode":mode,"output":output}),
            Err(e) => json!({"ok":false,"error":e}),
        },
        _ => json!({"ok": false, "error": format!("unsupported shadow mode: {mode}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_signals_lqr_and_mlp_with_hard_clamps() {
        let s = eval_shadow(
            &json!({"mode": "signal", "kind": "sine", "amp": 10.0, "freq_hz": 1.0, "t": 0.25, "min": -5.0, "max": 5.0}),
        );
        assert_eq!(s["ok"], true);
        assert_eq!(s["output"][0], 5.0);

        let st = eval_shadow(
            &json!({"mode": "signal", "kind": "step", "t_step": 1.0, "low": 0.0, "high": 3.0, "t": 1.5}),
        );
        assert_eq!(st["output"][0], 3.0);

        let lqr = eval_shadow(&json!({
            "mode": "lqr",
            "K": [[2.0, 0.5]],
            "x_ref": [1.0, 0.0],
            "u_ff": [0.2],
            "state": [3.0, 2.0],
            "min": -4.0,
            "max": 4.0
        }));
        // u = 0.2 - (2*(3-1) + 0.5*(2-0)) = 0.2 - 5.0 = -4.8 -> clamped to -4.0
        assert_eq!(lqr["ok"], true);
        assert_eq!(lqr["output"][0], -4.0);

        let mlp = eval_shadow(&json!({
            "mode": "mlp",
            "state": [1.0, -2.0],
            "layers": [
                {"w": [[1.0, 1.0], [2.0, -1.0]], "b": [0.0, 0.0], "act": "relu"},
                {"w": [[1.0, 0.5]], "b": [0.25], "act": "linear"}
            ]
        }));
        // h0 = relu(-1) = 0, h1 = relu(4) = 4 => out = 0 + 0.5*4 + 0.25 = 2.25
        assert_eq!(mlp["ok"], true);
        assert!((mlp["output"][0].as_f64().unwrap() - 2.25).abs() < 1e-12);
    }
}

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct Output {
    pub name: String,
    pub target: String,
    lo: Option<f64>,
    hi: Option<f64>,
    pub safe: f64,
}
impl Output {
    pub fn clamp(&self, x: f64) -> (String, f64, bool) {
        let y = clamp_opt(x, self.lo, self.hi);
        (self.name.clone(), y, x != y)
    }
}
#[derive(Clone)]
pub struct Binding {
    pub id: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<Output>,
    pub write: bool,
}
impl Binding {
    pub fn parse(a: &Value, external: bool) -> Result<Self, String> {
        let id = a["id"]
            .as_str()
            .unwrap_or(if external { "nn0" } else { "sig0" })
            .trim();
        let write = match a["mode"].as_str().unwrap_or("shadow") {
            "write" => true,
            "shadow" => false,
            _ => return Err("invalid mode".into()),
        };
        let inputs: Vec<String> =
            serde_json::from_value(a.get("inputs").cloned().unwrap_or(json!([])))
                .map_err(|_| "invalid inputs")?;
        let raw = a["outputs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(a));
        if id.is_empty() || raw.is_empty() || raw.len() > 64 || inputs.len() > 256 {
            return Err("invalid binding dimensions or id".into());
        }
        let mut outputs = vec![];
        for (i, v) in raw.iter().enumerate() {
            let target = v
                .as_str()
                .or_else(|| v["target"].as_str())
                .unwrap_or("")
                .trim();
            if write && target.is_empty() {
                return Err("missing write target".into());
            }
            let name = v["virtual_name"]
                .as_str()
                .or_else(|| v["virtual"].as_str())
                .filter(|n| !n.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}.{id}.out{i}", if external { "nn" } else { "ai" }));
            let number = |k: &str| {
                v.get(k)
                    .or_else(|| a.get(k))
                    .filter(|n| !n.is_null())
                    .map(|n| n.as_f64().ok_or("invalid output bound"))
                    .transpose()
            };
            let (lo, hi) = (number("min")?, number("max")?);
            if lo.zip(hi).is_some_and(|(l, h)| l > h)
                || outputs.iter().any(|o: &Output| o.name == name)
            {
                return Err("invalid bounds or duplicate output".into());
            }
            let safe = clamp_opt(number("safe_value")?.unwrap_or(0.), lo, hi);
            outputs.push(Output {
                name,
                target: target.to_owned(),
                lo,
                hi,
                safe,
            });
        }
        Ok(Self {
            id: id.into(),
            inputs,
            outputs,
            write,
        })
    }
    pub fn info(&self) -> Value {
        json!({"id":self.id,"inputs":self.inputs,"mode":if self.write{"write"}else{"shadow"},"outputs":self.outputs.iter().map(|o|json!({"target":o.target,"virtual_name":o.name,"min":o.lo,"max":o.hi,"safe_value":o.safe})).collect::<Vec<_>>()})
    }
    pub fn fallback(&self) -> Vec<Output> {
        if self.write {
            self.outputs.clone()
        } else {
            vec![]
        }
    }
}

#[derive(Clone)]
pub struct InternalInjectorBinding {
    pub worker: Option<std::sync::Arc<crate::stream::injection::Status>>,
    pub binding: Binding,
    spec: Value,
    policy: Option<std::sync::Arc<Policy>>,
    saturation_count: u64,
    start: f64,
    next: f64,
    period: f64,
    duration: Option<f64>,
}
impl InternalInjectorBinding {
    pub fn new(binding: Binding, a: &Value, start: f64) -> Result<Self, String> {
        let mut spec = merged(a);
        let policy = match spec["kind"].as_str() {
            Some(mode @ ("expr" | "mlp")) => Some(Policy::prepare(mode, &spec, &binding.inputs)?),
            _ => None,
        };
        let rate = spec["rate_hz"]
            .as_f64()
            .unwrap_or(if binding.write { 1000. } else { 100. });
        let duration = spec["duration_s"].as_f64();
        if !(0.0..=2000.).contains(&rate) || rate == 0. || duration.is_some_and(|d| d <= 0.) {
            return Err("invalid rate_hz or duration_s".into());
        }
        let obj = spec.as_object_mut().ok_or("invalid signal")?;
        obj.remove("min");
        obj.remove("max");
        obj.entry("kind").or_insert(json!("sine"));
        for (dst, src) in [
            ("freq_hz", "freq"),
            ("f0_hz", "freq_hz"),
            ("f1_hz", "freq_end"),
            ("offset", "bias"),
            ("x_ref", "ref"),
            ("u_ff", "offset"),
            ("t_step", "step_time"),
            ("t_step", "step_t"),
            ("low", "initial"),
            ("high", "value"),
        ] {
            if let Some(v) = obj.get(src).cloned() {
                obj.entry(dst).or_insert(v);
            }
        }
        obj.entry("t_step").or_insert(json!(0.5));
        obj.entry("f1_hz").or_insert(json!(10.));
        if let Some(d) = obj.get("period").cloned() {
            obj.insert("duration_s".into(), d);
        }
        if let Some(v) = spec["phase_deg"].as_f64() {
            spec.as_object_mut()
                .unwrap()
                .entry("phase")
                .or_insert(json!(v.to_radians()));
        }
        if spec["K"][0].is_number() {
            spec["K"] = json!([spec["K"]]);
        }
        if spec["u_ff"].is_number() {
            spec["u_ff"] = json!([spec["u_ff"]]);
        }
        // The prepared policy owns the decoded weights and expressions.
        if policy.is_some() {
            spec = json!({"kind":spec["kind"]});
        }
        let b = Self {
            binding,
            spec,
            policy: policy.map(Into::into),
            worker: None,
            saturation_count: 0,
            start,
            next: start,
            period: 1. / rate,
            duration,
        };
        // A valid expression such as 1/x0 need not be defined at a synthetic zero state.
        if b.policy.is_none() {
            b.raw(start, &vec![0.; b.binding.inputs.len()])?;
        }
        Ok(b)
    }
    pub fn restart(&mut self, start: f64) {
        self.start = start;
        self.next = start;
    }
    pub fn info(&self) -> Value {
        let mut v = self.binding.info();
        v["saturation_count"] = json!(self.saturation_count);
        v["kind"] = self.spec["kind"].clone();
        v["rate_hz"] = json!(1. / self.period);
        v["duration_s"] = json!(self.duration);
        if let Some(status) = &self.worker {
            status.stats.fill(&mut v);
        }
        v
    }
    pub fn period(&self) -> f64 {
        self.period
    }
    pub fn next_deadline(&self) -> f64 {
        self.next
            .min(self.duration.map_or(f64::INFINITY, |d| self.start + d))
    }
    pub fn expired(&self, now: f64) -> bool {
        self.duration.is_some_and(|d| now >= self.start + d)
    }
    pub fn due(&self, now: f64) -> bool {
        now >= self.next
    }
    fn raw(&self, now: f64, x: &[f64]) -> Result<Vec<f64>, String> {
        let n = self.binding.outputs.len();
        if let Some(policy) = &self.policy {
            return policy.run((now - self.start).max(0.), x, Some(n));
        }
        let y = match self.spec["kind"].as_str() {
            Some("lqr") => eval_lqr(&self.spec, x)?,
            _ => vec![eval_signal(&self.spec, (now - self.start).max(0.))?; n],
        };
        if y.len() != n {
            return Err("output dimension mismatch".into());
        }
        Ok(y)
    }
    pub fn evaluate(&mut self, now: f64, x: &[f64]) -> Result<Vec<(String, f64, bool)>, String> {
        if self.expired(now) || !self.due(now) {
            return Ok(vec![]);
        }
        // Skip missed deadlines rather than burst stale hardware writes.
        self.next = self.start + (((now - self.start) / self.period).floor() + 1.) * self.period;
        let outputs: Vec<_> = self
            .binding
            .outputs
            .iter()
            .zip(self.raw(now, x)?)
            .map(|(o, y)| o.clamp(y))
            .collect();
        self.saturation_count += outputs.iter().filter(|o| o.2).count() as u64;
        Ok(outputs)
    }
}
pub struct ExternalPolicyBinding {
    pub binding: Binding,
    pub watchdog_ms: u64,
    pub last_step_instant: Instant,
    pub steps: u64,
}
impl ExternalPolicyBinding {
    pub fn info(&self) -> Value {
        let mut v = self.binding.info();
        v["watchdog_ms"] = json!(self.watchdog_ms);
        v["step_count"] = json!(self.steps);
        v
    }
}
#[derive(Default)]
pub struct ClosedLoopControllerHub {
    pub injectors: BTreeMap<String, InternalInjectorBinding>,
    pub policies: BTreeMap<String, ExternalPolicyBinding>,
}
impl ClosedLoopControllerHub {
    pub fn check_watchdogs(&mut self, now: Instant) -> Vec<ExternalPolicyBinding> {
        self.policies
            .extract_if(.., |_, p| {
                now.saturating_duration_since(p.last_step_instant)
                    >= Duration::from_millis(p.watchdog_ms)
            })
            .map(|(_, p)| p)
            .collect()
    }
    pub fn emergency_stop(&mut self) -> (usize, Vec<Output>) {
        let n = self.injectors.len() + self.policies.len();
        let safe = self
            .injectors
            .values()
            .filter(|i| i.worker.is_none())
            .map(|i| &i.binding)
            .chain(self.policies.values().map(|p| &p.binding))
            .flat_map(Binding::fallback)
            .collect();
        self.injectors.clear();
        self.policies.clear();
        (n, safe)
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    #[test]
    fn injection_rates() {
        for (mode, default) in [("shadow", 100.), ("write", 1000.)] {
            let mut a = json!({"mode":mode,"target":"motor"});
            let compile =
                |a: &Value| InternalInjectorBinding::new(Binding::parse(a, false).unwrap(), a, 0.);
            assert_eq!(compile(&a).unwrap().info()["rate_hz"], default);
            for rate in [-1., 0., 0.1, 1001., 2000., 2001.] {
                a["rate_hz"] = json!(rate);
                assert_eq!(compile(&a).is_ok(), rate > 0. && rate <= 2000.);
            }
        }
    }
    #[test]
    fn generators_rate_saturation_and_duration() {
        for kind in ["sine", "square", "step", "ramp", "chirp", "lqr", "mlp"] {
            let a = json!({"kind":kind,"min":-0.1,"max":0.1,"inputs":["x"],"K":[2],"layers":[{"W":[[2]]}],"rate_hz":10,"duration_s":1,"offset":3,"value":3});
            let mut i =
                InternalInjectorBinding::new(Binding::parse(&a, false).unwrap(), &a, 1.).unwrap();
            let y = i.evaluate(1., &[1.]).unwrap();
            assert_eq!(y[0].1.abs(), 0.1);
            assert!(y[0].2);
            assert!(i.evaluate(1.01, &[1.]).unwrap().is_empty());
            assert_eq!(i.evaluate(1.2, &[1.]).unwrap().len(), 1);
            assert!(i.expired(2.) && i.evaluate(2., &[1.]).unwrap().is_empty());
        }
    }
    #[test]
    fn watchdog_and_stop_collect_only_write_targets() {
        let mut h = ClosedLoopControllerHub::default();
        let now = Instant::now();
        let b = Binding::parse(
            &json!({"mode":"write","target":"motor","safe_value":9,"max":1}),
            true,
        )
        .unwrap();
        for ms in [50, 100] {
            h.policies.insert(
                ms.to_string(),
                ExternalPolicyBinding {
                    binding: b.clone(),
                    watchdog_ms: ms,
                    last_step_instant: now,
                    steps: 0,
                },
            );
        }
        h.injectors.insert(
            "a".into(),
            InternalInjectorBinding::new(
                Binding::parse(&json!({}), false).unwrap(),
                &json!({}),
                0.,
            )
            .unwrap(),
        );
        assert_eq!(h.check_watchdogs(now + Duration::from_millis(50)).len(), 1);
        let (n, v) = h.emergency_stop();
        assert_eq!(n, 2);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].safe, 1.);
        assert_eq!(h.emergency_stop().0, 0);
    }
}

#[cfg(test)]
pub(crate) mod policy_tests;
