//! Host-only, sample-clock analysis. The expression parser has no access to an
//! injector, file system or probe. All signal state belongs to one engine.
mod signal;
mod trigger;
mod wasm;
use crate::ai_engine::expr::{parse_signal, Expr};
use serde_json::Value;
use signal::Signal;
use trigger::Trigger;

pub(crate) fn signal_function(name: &str) -> bool {
    matches!(
        name,
        "wrap180"
            | "wrap360"
            | "rad"
            | "deg"
            | "unwrap"
            | "diff"
            | "integral"
            | "dsp"
            | "lowpass"
            | "highpass"
            | "mean"
            | "rms"
            | "std"
            | "peak_to_peak"
            | "delay"
    )
}

struct Formula {
    inputs: Vec<usize>,
    slots: Vec<f64>,
    stages: Vec<(Expr, Option<Signal>)>,
    expression: Expr,
}
impl Formula {
    fn new(def: &Value, names: &[String]) -> Result<Self, String> {
        let mut inputs = vec![];
        for input in def["inputs"].as_array().into_iter().flatten() {
            let name = input.as_str().ok_or("输入名称无效")?;
            inputs.push(
                names
                    .iter()
                    .position(|n| n == name)
                    .ok_or_else(|| format!("缺少输入 · {name}"))?,
            );
        }
        if inputs.len() > 26 {
            return Err("每条公式最多 26 个输入".into());
        }
        let mut aliases: Vec<_> = (0..inputs.len())
            .map(|i| ((b'A' + i as u8) as char).to_string())
            .collect();
        aliases.push("dt".into());
        let code = def["expr"].as_str().ok_or("未填写公式")?.trim();
        if code.len() > 4096 {
            return Err("代码不能超过 4096 字节".into());
        }
        // Compile once. Local values and filter results occupy successive slots.
        // Empty names reserve private filter slots without exposing them as aliases.
        let mut lines = code.strip_suffix(';').unwrap_or(code).split(';').peekable();
        let mut stages = Vec::new();
        let mut locals = 0;
        let expression = loop {
            let line = lines.next().ok_or("缺少结果表达式")?.trim();
            let (name, rhs) = if lines.peek().is_some() {
                let (name, rhs) = line
                    .strip_prefix("let ")
                    .and_then(|s| s.split_once('='))
                    .ok_or("中间变量请使用 let name = 表达式;")?;
                let name = name.trim();
                if !name.starts_with(|c: char| c.is_ascii_lowercase())
                    || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    || matches!(
                        name,
                        "t" | "e" | "pi" | "let" | "return" | "and" | "or" | "if" | "else" | "not"
                    )
                    || aliases.iter().any(|a| a == name)
                {
                    return Err(format!("无效或重复的中间变量 · {name}"));
                }
                (Some(name), rhs)
            } else {
                (None, line.strip_prefix("return ").unwrap_or(line))
            };
            let mut expr = parse_signal(rhs, &aliases)?;
            let mut ops = Vec::new();
            lower(&mut expr, aliases.len(), &mut ops)?;
            if stages.len() - locals + ops.len() > 12 {
                return Err("单条公式最多 12 个信号运算".into());
            }
            aliases.resize(aliases.len() + ops.len(), String::new());
            stages.extend(ops.into_iter().map(|(arg, op)| (arg, Some(op))));
            let Some(name) = name else { break expr };
            locals += 1;
            if locals > 12 {
                return Err("最多 12 个中间变量".into());
            }
            stages.push((expr, None));
            aliases.push(name.into());
        };
        let slots = vec![0.; aliases.len()];
        Ok(Self {
            inputs,
            slots,
            stages,
            expression,
        })
    }
    fn step(&mut self, t: f64, dt: f64, frame: &[f64]) -> f64 {
        let n = self.inputs.len();
        for (x, &i) in self.slots.iter_mut().zip(&self.inputs) {
            *x = frame[i]
        }
        self.slots[n] = dt;
        for (i, (expr, state)) in self.stages.iter_mut().enumerate() {
            let x = expr.eval(t, &self.slots).unwrap_or(f64::NAN);
            self.slots[n + 1 + i] = state.as_mut().map_or(x, |op| op.step(t, dt, x));
        }
        self.expression.eval(t, &self.slots).unwrap_or(f64::NAN)
    }
}

// Evaluate stateful subexpressions once per frame, even inside conditional
// expressions. Postorder keeps nested filters on the same sample clock.
fn lower(e: &mut Expr, base: usize, stages: &mut Vec<(Expr, Signal)>) -> Result<(), String> {
    match e {
        Expr::Index(_) => return Err("请使用 A 至 Z 的变量别名".into()),
        Expr::Input(i) if *i >= base => return Err("变量序号越界".into()),
        Expr::Unary(_, a) => lower(a, base, stages)?,
        Expr::Binary(_, a, b) => {
            lower(a, base, stages)?;
            lower(b, base, stages)?
        }
        Expr::Compare(a, rest) => {
            lower(a, base, stages)?;
            for (_, b) in rest {
                lower(b, base, stages)?
            }
        }
        Expr::If(a, b, c) => {
            for v in [a, b, c] {
                lower(v, base, stages)?
            }
        }
        Expr::Call(name, args) => {
            for a in &mut *args {
                lower(a, base, stages)?
            }
            if signal_function(name) {
                let op = Signal::new(name, args)?;
                if stages.len() >= 12 {
                    return Err("单条公式最多 12 个信号运算".into());
                }
                let arg = args.remove(0);
                *e = Expr::Input(base + stages.len());
                stages.push((arg, op));
            }
        }
        _ => {}
    }
    Ok(())
}
enum Operation {
    Formula(usize, Formula),
    Algorithm(wasm::Worker),
}
impl Operation {
    fn inputs(&self) -> &[usize] {
        match self {
            Self::Formula(_, f) => &f.inputs,
            Self::Algorithm(w) => &w.inputs,
        }
    }
}
pub(crate) struct Engine {
    raw: usize,
    frame: Vec<f64>,
    plan: Vec<Operation>,
    trigger: Option<Trigger>,
    last: Option<f64>,
}
impl Engine {
    pub fn new(config: &Value, raw: &[String]) -> Result<Self, String> {
        let mut names = raw.to_vec();
        let defs = config["math"].as_array().map_or(&[][..], Vec::as_slice);
        for d in defs {
            let n = d["name"].as_str().ok_or("缺少通道名称")?;
            if names.iter().any(|s| s == n) {
                return Err(format!("通道重名 · {n}"));
            }
            names.push(n.to_owned());
        }
        let mut pending = Vec::new();
        for (i, d) in defs.iter().enumerate() {
            let index = i + raw.len();
            if let Some(id) = d["algorithm"].as_str() {
                let spec = &config["algorithms"][id];
                let output = spec["outputs"]
                    .as_array()
                    .and_then(|a| a.iter().position(|v| v == &d["output"]))
                    .ok_or("缺少算法输出")?;
                let inputs = d["inputs"]
                    .as_array()
                    .ok_or("缺少输入")?
                    .iter()
                    .map(|v| {
                        names
                            .iter()
                            .position(|n| v == n)
                            .ok_or_else(|| format!("缺少算法输入 · {v}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let worker = pending.iter_mut().find_map(|op| match op {
                    Operation::Algorithm(w) if w.id == id => Some(w),
                    _ => None,
                });
                if let Some(w) = worker {
                    if w.inputs != inputs {
                        return Err("同一算法各输出必须使用相同输入".into());
                    }
                    w.outputs.push((index, output));
                } else {
                    if pending
                        .iter()
                        .filter(|op| matches!(op, Operation::Algorithm(_)))
                        .count()
                        >= 4
                    {
                        return Err("最多同时运行 4 个算法".into());
                    }
                    let mut w = wasm::Worker::new(id, spec, inputs)?;
                    w.outputs.push((index, output));
                    pending.push(Operation::Algorithm(w));
                }
            } else {
                let f = Formula::new(d, &names).map_err(|e| format!("{} · {e}", names[index]))?;
                pending.push(Operation::Formula(index, f));
            }
        }
        let mut plan = Vec::new();
        let mut ready = vec![false; names.len()];
        ready[..raw.len()].fill(true);
        while !pending.is_empty() {
            let i = pending
                .iter()
                .position(|op| op.inputs().iter().all(|&j| ready[j]))
                .ok_or("数学通道循环引用")?;
            let op = pending.swap_remove(i);
            match &op {
                Operation::Formula(i, _) => ready[*i] = true,
                Operation::Algorithm(w) => {
                    for &(i, _) in &w.outputs {
                        ready[i] = true
                    }
                }
            }
            plan.push(op);
        }
        let trigger = Trigger::new(&config["trigger"], &names)?;
        Ok(Self {
            raw: raw.len(),
            frame: vec![0.; names.len()],
            plan,
            trigger,
            last: None,
        })
    }
    pub fn step(&mut self, t: f64, raw: &[f64], boundary: bool) -> Option<f64> {
        let dt = self
            .last
            .replace(t)
            .filter(|&p| !boundary && t > p)
            .map_or(0., |p| t - p);
        if raw.len() != self.raw {
            self.frame.fill(f64::NAN);
            self.last = None;
            return None;
        }
        self.frame[..self.raw].copy_from_slice(raw);
        for op in &mut self.plan {
            match op {
                Operation::Formula(i, f) => self.frame[*i] = f.step(t, dt, &self.frame),
                Operation::Algorithm(w) => w.step(t, dt, &mut self.frame),
            }
        }
        self.trigger.as_mut()?.step(t, dt, &self.frame)
    }
    pub fn starting(&self) -> bool {
        self.plan
            .iter()
            .any(|op| matches!(op, Operation::Algorithm(w) if w.starting()))
    }
    pub fn latency(&self, id: &str) -> Value {
        for op in &self.plan {
            if let Operation::Algorithm(w) = op {
                if w.id == id && w.calls > 0 {
                    return serde_json::json!({"calls":w.calls,"meanUs":w.elapsed_ns as f64 / (1000. * w.calls as f64)});
                }
            }
        }
        Value::Null
    }
    pub fn algorithm_errors(&self) -> Value {
        let mut errors = serde_json::Map::new();
        for op in &self.plan {
            if let Operation::Algorithm(w) = op {
                if let Some(e) = &w.error {
                    errors.insert(w.id.clone(), Value::String(e.clone()));
                }
            }
        }
        Value::Object(errors)
    }
    pub fn values(&self) -> &[f64] {
        &self.frame[self.raw..]
    }
    pub fn force(&mut self) {
        if let Some(tr) = &mut self.trigger {
            tr.force = true
        }
    }
    pub fn status(&self) -> &'static str {
        self.trigger.as_ref().map_or("free", |tr| tr.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn engine(formulas: &[&str]) -> Engine {
        let math: Vec<_> = formulas
            .iter()
            .enumerate()
            .map(|(i, e)| json!({"name":format!("M{i}"),"expr":e,"inputs":["raw"]}))
            .collect();
        Engine::new(&json!({"math":math}), &["raw".into()]).unwrap()
    }
    #[test]
    fn designed_filter_matches_formula_and_resets() {
        let data:Vec<_>=(0..256).map(|i|(i as f64*0.3).sin()).collect();
        let q=json!({"stages":[{"type":"notch","fc":100,"q":4},{"type":"butter","fc":60,"n":4},{"type":"median","n":5}],"export":true});
        let preview=crate::filters::preview(&data,1000.,&q).unwrap();
        let mut e=engine(&[preview["expr"].as_str().unwrap()]);
        for (i,x) in data.iter().enumerate(){
            e.step(i as f64/1000.,&[*x],false);
            assert!((e.values()[0]-preview["points"][i][2].as_f64().unwrap()).abs()<1e-10)
        }
        e.step(1.,&[0.],true);
        assert_eq!(e.values(),&[0.]);
    }
    #[test]
    fn local_values_are_ordered_and_evaluated_once() {
        let mut e = engine(&["let area = integral(A);\nlet gain = area * 2;\nreturn gain + area;"]);
        e.step(0., &[1.], false);
        e.step(1., &[3.], false);
        assert_eq!(e.values(), &[6.]);
        e.step(2., &[4.], true);
        assert_eq!(e.values(), &[0.]);
        for expr in [
            "let a = a; a",
            "let dt = 1; dt",
            "let a = A; let a = 2; a",
            "let a = A;",
        ] {
            assert!(Formula::new(&json!({"inputs":["raw"],"expr":expr}), &["raw".into()]).is_err());
        }
    }
    #[test]
    fn actual_dt_and_discontinuities() {
        let mut e = engine(&[
            "diff(A)",
            "integral(A)",
            "unwrap(A)",
            "wrap360(A)",
            "wrap180(A)",
            "deg(rad(A))",
            "dt",
            "diff(unwrap(A))",
        ]);
        e.step(0., &[179.], false);
        assert!(e.values()[0].is_nan());
        e.step(0.5, &[-179.], false);
        assert_eq!(e.values(), &[-716., 0., 181., 181., -179., -179., 0.5, 4.]);
        e.step(0.75, &[-177.], false);
        assert_eq!(e.values()[1], -44.5);
        e.step(3., &[40.], true);
        assert!(e.values()[0].is_nan());
        assert_eq!(&e.values()[1..3], &[0., 40.]);
    }
    #[test]
    fn rolling_std_preserves_small_changes_on_large_offsets() {
        let mut e = engine(&["std(A,2)"]);
        for (t, offset, expected) in [(0., 0., 0.), (1., 1., 0.5), (2., 4., 1.5), (5., 7., 0.)] {
            e.step(t, &[1e8 + offset], false);
            assert_eq!(e.values(), &[expected]);
        }
        e.step(6., &[0.], true);
        assert_eq!(e.values(), &[0.]);
        let mut e = engine(&["std(A,3)"]);
        for (i, x) in [1e9, 1., 2., 3.].into_iter().enumerate() {
            e.step(i as f64, &[x], false);
        }
        assert_eq!(e.values(), &[(2_f64 / 3.).sqrt()]);
        let mut e = engine(&["std(A,3)"]);
        for i in 0..10 {
            e.step(i as f64, &[1e8 + i as f64], false);
            if i >= 2 {
                assert_eq!(e.values(), &[(2_f64 / 3.).sqrt()]);
            }
        }
    }

    #[test]
    fn derivative_gap_defers_worker_reset_until_valid_input() {
        // Minimal WASM counter: ld_step increments the f64 at output address 8.
        let wasm = concat!(
            "0061736d01000000010d036000017f60000060027c7c00030504000001020503",
            "010001074106066d656d6f72790200086c645f696e7075740000096c645f7061",
            "72616d730000096c645f6f75747075740001076c645f696e69740002076c645f",
            "7374657000030a2504040041000b040041080b02000b1600410841082b030044",
            "000000000000f03fa03903000b",
        );
        check_derivative_gap(json!({"inputs":["A"],"outputs":["value"],"wasm":wasm}));
    }

    #[test]
    #[ignore = "requires system CPython and bubblewrap"]
    fn derivative_gap_resets_python_worker() {
        check_derivative_gap(json!({
            "language":"python","params":{},"inputs":["A"],"outputs":["value"],
            "code":"def step(x,t,dt):\n    state['n']=state.get('n',0)+1\n    return state['n']"
        }));
    }

    fn check_derivative_gap(spec: Value) {
        let config = json!({
            "math":[{"name":"d","expr":"diff(A)","inputs":["raw"]},
                    {"name":"count","algorithm":"counter","inputs":["d"],"output":"value"}],
            "algorithms":{"counter":spec}
        });
        let mut e = Engine::new(&config, &["raw".into()]).unwrap();
        for t in 0..6 {
            e.step(t as f64, &[t as f64], t == 3);
            if t % 3 == 0 {
                assert!(e.values().iter().all(|v| v.is_nan()));
            } else {
                assert_eq!(
                    e.values(),
                    &[1., (t % 3) as f64],
                    "{}",
                    e.algorithm_errors()
                );
            }
        }
    }

    #[test]
    fn rolling_windows_delay_and_complementary_filters() {
        let mut e = engine(&[
            "mean(A,1)",
            "rms(A,1)",
            "std(A,1)",
            "peak_to_peak(A,1)",
            "delay(A,1)",
            "lowpass(A,2)+highpass(A,2)",
        ]);
        e.step(0., &[10.], false);
        assert!(e.values()[4].is_nan());
        e.step(0.5, &[3.], false);
        e.step(1., &[5.], false);
        let x = e.values();
        assert_eq!(&x[..5], &[4., 17f64.sqrt(), 1., 2., 10.]);
        assert!((x[5] - 5.).abs() < 1e-10);
        e.step(2.5, &[6.], false);
        assert_eq!(e.values()[4], 5.);
        assert_eq!(e.values()[3], 0.);
    }
    #[test]
    fn dependencies_and_errors_are_isolated() {
        let mut defs = json!({"math":[{"name":"b","inputs":["a"],"expr":"A*2"},{"name":"a","inputs":["raw"],"expr":"1/A"}]});
        let names = ["raw".into()];
        let mut e = Engine::new(&defs, &names).unwrap();
        e.step(0., &[0.], false);
        assert!(e.values().iter().all(|x| x.is_nan()));
        e.step(1., &[0.5], false);
        assert_eq!(e.values(), &[4., 2.]);
        defs["math"][1]["inputs"] = json!(["b"]);
        assert!(Engine::new(&defs, &names).is_err());
        for formula in ["A", "x[0]", "lowpass(1,0)", "exec(0)", "unknown(1)"] {
            assert!(Engine::new(
                &json!({"math":[{"name":"bad","expr":formula,"inputs":[]}]}),
                &names
            )
            .is_err());
        }
    }
    fn trace(tr: Value, ys: &[f64]) -> Vec<f64> {
        let mut e = Engine::new(&json!({"trigger":tr}), &["v".into()]).unwrap();
        ys.iter()
            .enumerate()
            .filter_map(|(i, &y)| e.step(i as f64, &[y], false))
            .collect()
    }
    #[test]
    fn invalid_trigger_captures_nonfinite_once() {
        let q = json!({"source":"v","mode":"normal","kind":"invalid","post":0,"holdoff":0});
        assert_eq!(trace(q,&[1., f64::NAN, f64::NAN, 0., f64::INFINITY]),vec![1.,4.]);
    }
    #[test]
    fn trigger_modes_edges_window_and_slope() {
        let q = json!({"source":"v","level":2,"low":0,"mode":"normal","post":0,"holdoff":0});
        for (kind, expected) in [
            ("rise", vec![1., 5.]),
            ("fall", vec![2.]),
            ("either", vec![1., 2., 5.]),
            ("enter", vec![2., 4.]),
            ("exit", vec![3., 5.]),
            ("rate", vec![1., 3.]),
        ] {
            let mut tr = q.clone();
            tr["kind"] = json!(kind);
            assert_eq!(trace(tr, &[-1., 3., 1.5, -1., 1., 3.]), expected, "{kind}");
        }
        let mut tr = q;
        tr["kind"] = json!("expr");
        tr["expr"] = json!("abs(A)>2 and A<10");
        tr["inputs"] = json!(["v"]);
        assert_eq!(trace(tr, &[0., 3., 11., -3.]), vec![1., 3.]);
    }
    #[test]
    fn dwell_uses_first_crossing_and_holdoff_rejects_chatter() {
        let q = json!({"source":"v","kind":"rise","level":2,"hysteresis":0.5,"dwell":1,"mode":"normal","post":2,"holdoff":3});
        assert_eq!(
            trace(q, &[0., 3., 0., 3., 1.8, 3., 0., 3., 0., 3., 3., 3.]),
            vec![3., 9.]
        );
        let mut e = Engine::new(
            &json!({"trigger":{"mode":"auto","source":"v","level":2,"post":0}}),
            &["v".into()],
        )
        .unwrap();
        e.step(0., &[0.], false);
        e.step(1.1, &[0.], false);
        assert_eq!(e.status(), "auto");
        assert_eq!(e.step(2., &[3.], true), None);
        e.force();
        assert_eq!(e.step(3., &[3.], false), Some(3.));
    }
}
