//! Evaluate user models with the same sandbox as F(x). Pass candidate parameters
//! as additional inputs to avoid compiling code in the optimization loop.
use crate::algorithm::{compile, Processor};
use serde_json::{json, Value};
use std::time::Instant;

pub(super) fn fit(q: &Value, rows: &[Vec<f64>], train: usize) -> Result<Value, String> {
    let python = q["model"] == "python";
    if rows.len() > if python { 4096 } else { 65536 } {
        return Err("代码模型最多 Python 4096 / C++ 65536 点，请提高抽取步长".into());
    }
    let n = rows[0].len() - 3;
    let mut names: Vec<_> = (1..=n).map(|i| format!("x{i}")).collect();
    let mut bounds = vec![];
    let mut p = vec![];
    let mut steps = vec![];
    for param in q["params"]
        .as_array()
        .filter(|v| v.len() <= 8)
        .ok_or("代码模型最多 8 个参数")?
    {
        let name = param["name"].as_str().ok_or("缺少参数名")?.to_owned();
        if names.contains(&name) {
            return Err("参数名冲突".into());
        }
        names.push(name);
        let v = param["initial"].as_f64().ok_or("请填写参数初值")?;
        let lo = param["min"].as_f64().unwrap_or(-1e12);
        let hi = param["max"].as_f64().unwrap_or(1e12);
        if !(lo..=hi).contains(&v) || param["log"] == true {
            return Err("代码参数仅支持边界内的线性初值".into());
        }
        p.push(v);
        bounds.push((lo, hi));
        steps.push(if param["fixed"] == true {
            0.
        } else {
            v.abs().max(1.)
        });
    }
    let mut spec =
        json!({"language":q["model"],"code":q["code"],"inputs":names,"outputs":["y"],"params":{}});
    if !python {
        spec["wasm"] = json!(compile(&spec)?);
    }
    let mut engine = Processor::new(&spec)?;
    let start = Instant::now();
    let mut evaluate = |p: &[f64], count: usize| -> Result<(f64, Vec<f64>), String> {
        let mut values = Vec::with_capacity(count);
        let mut cost = 0.;
        let mut args = vec![0.; names.len()];
        args[n..].copy_from_slice(p);
        for (i, r) in rows[..count].iter().enumerate() {
            if start.elapsed().as_secs() >= 12 {
                return Err("代码计算超时，请缩短区间或抽取样本".into());
            }
            args[..n].copy_from_slice(&r[1..=n]);
            let dt = if i == 0 { 0. } else { r[0] - rows[i - 1][0] };
            let v = engine.step(r[0], dt, &args, i == 0)?[0];
            cost += r[n + 2] * (v - r[n + 1]).powi(2);
            values.push(v);
        }
        if !cost.is_finite() {
            return Err("代码预测发散".into());
        }
        Ok((cost, values))
    };
    let mut cost = evaluate(&p, train)?.0;
    let mut warnings = vec![];
    for _ in 0..40 {
        if steps.iter().all(|s| *s < 1e-7) || cost < 1e-20 {
            break;
        }
        for j in 0..p.len() {
            if steps[j] == 0. {
                continue;
            }
            let base = p[j];
            let mut best = base;
            for sign in [-1., 1.] {
                p[j] = (base + sign * steps[j]).clamp(bounds[j].0, bounds[j].1);
                let c = evaluate(&p, train)?.0;
                if c < cost {
                    cost = c;
                    best = p[j];
                }
            }
            p[j] = best;
            steps[j] *= if best == base { 0.5 } else { 1.2 };
        }
    }
    if cost > 1e-20 && steps.iter().any(|s| *s > 1e-5) {
        warnings.push("局部搜索尚未收敛，请检查初值、约束和验证误差")
    }
    let parameters: serde_json::Map<_, _> = names[n..]
        .iter()
        .zip(&p)
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let file = if python { "model.py" } else { "model.cpp" };
    Ok(
        json!({"formula":"step(x1…xn, parameters)","parameters":parameters,"predicted":evaluate(&p,rows.len())?.1,"warnings":warnings,"files":{(file):q["code"]}}),
    )
}

#[test]
#[ignore = "requires clang/wasm-ld, Bubblewrap and CPython"]
fn calibrated_code() {
    let rows: Vec<_> = (0..28)
        .map(|i| vec![i as f64, i as f64, 2. * i as f64, 1.])
        .collect();
    for (lang, code) in [
        (
            "cpp",
            "void init(){} void step(const Input& in, Output& out,double dt){out.y=in.k*in.x1;}",
        ),
        ("python", "def step(x,t,dt):\n    return x.k*x.x1"),
    ] {
        if lang == "python" && !cfg!(target_os = "linux") {
            continue;
        }
        let v = fit(
            &json!({"model":lang,"params":[{"name":"k","initial":1}],"code":code}),
            &rows,
            20,
        )
        .unwrap();
        assert_eq!(v["parameters"]["k"], 2.);
    }
}
