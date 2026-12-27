//! Static regression. Only the training prefix participates in optimization.
mod search;
use crate::ai_engine::expr::{parse_signal, Expr};
use serde_json::{json, Value};

struct Param {
    name: String,
    initial: f64,
    lo: f64,
    hi: f64,
    fixed: bool,
    log: bool,
    scale: f64,
}

impl Param {
    fn new(name: String, spec: &Value) -> Result<Self, String> {
        let number = |key: &str, default: f64| {
            if spec[key].is_null() {
                Ok(default)
            } else {
                spec[key]
                    .as_f64()
                    .ok_or_else(|| format!("{name}.{key} 无效"))
            }
        };
        let log = spec["log"] == true;
        let lo = number(
            "min",
            if log {
                f64::MIN_POSITIVE
            } else {
                f64::NEG_INFINITY
            },
        )?;
        let hi = number("max", f64::INFINITY)?;
        let scale = number("scale", 1.)?;
        if lo > hi || scale <= 0. || (log && lo < 0.) {
            return Err(format!("{name} 参数边界或尺度无效"));
        }
        let initial = number("initial", if log { 1. } else { 0. })?.clamp(lo, hi);
        if log && initial <= 0. {
            return Err(format!("{name} 对数初值必须为正"));
        }
        Ok(Self {
            name,
            initial,
            lo,
            hi,
            fixed: spec["fixed"] == true || lo == hi,
            log,
            scale,
        })
    }
    fn shift(&self, x: f64, d: f64) -> f64 {
        let y = if self.log {
            (x.ln() + d * self.scale).exp().max(f64::MIN_POSITIVE)
        } else {
            x + d * self.scale
        };
        y.clamp(self.lo, self.hi)
    }
}

fn mul(a: Expr, b: Expr) -> Expr {
    Expr::Binary("*".into(), Box::new(a), Box::new(b))
}

// Enumerate nondecreasing index tuples so each interaction occurs once.
fn powers(
    n: usize,
    start: usize,
    left: usize,
    path: &mut Vec<usize>,
    basis: &mut Vec<Expr>,
) -> Result<(), String> {
    if left == 0 {
        if basis.len() >= 64 {
            return Err("多项式项数超过 64".into());
        }
        basis.push(path.iter().map(|&i| Expr::Input(i)).reduce(mul).unwrap());
    } else {
        for i in start..n {
            path.push(i);
            powers(n, i, left - 1, path, basis)?;
            path.pop();
        }
    }
    Ok(())
}

fn model(q: &Value, n: usize) -> Result<(Expr, Vec<Param>), String> {
    let specs = if q["params"].is_null() {
        &[][..]
    } else {
        q["params"].as_array().ok_or("参数列表无效")?.as_slice()
    };
    if specs.len() > 64 {
        return Err("最多 64 个参数".into());
    }
    let mut params = vec![];
    let mut names: Vec<_> = (1..=n).map(|i| format!("x{i}")).collect();
    for s in specs {
        let name = s["name"].as_str().ok_or("缺少参数名")?;
        if name.is_empty()
            || !name
                .bytes()
                .enumerate()
                .all(|(i, b)| b.is_ascii_alphabetic() || b == b'_' || (i > 0 && b.is_ascii_digit()))
            || matches!(
                name,
                "t" | "x" | "e" | "pi" | "True" | "False" | "if" | "else" | "and" | "or" | "not"
            )
            || name
                .strip_prefix('x')
                .is_some_and(|v| v.parse::<usize>().is_ok())
            || names.iter().any(|v| v == name)
        {
            return Err(format!("参数名无效或重复 · {name}"));
        }
        names.push(name.into());
        params.push(Param::new(name.into(), s)?);
    }
    let kind = q["model"].as_str().unwrap_or("linear");
    if kind == "custom" {
        let source = q["expr"]
            .as_str()
            .ok_or("缺少自定义表达式")?
            .replace('^', "**");
        if source.len() > 4096 {
            return Err("表达式过长".into());
        }
        // The shared parser falls back to positional xN slots. Reject unknown
        // indices before they can alias the appended parameter slots.
        let inputs = regex::Regex::new(r"\bx[0-9]*\b").unwrap();
        if inputs.find_iter(&source).any(|m| m.as_str() == "x0") {
            for (i, name) in names[..n].iter_mut().enumerate() {
                *name = format!("x{i}");
            }
        }
        let mut rewritten = String::new();
        let mut end = 0;
        for m in inputs.find_iter(&source) {
            rewritten.push_str(&source[end..m.start()]);
            end = m.end();
            if m.as_str() == "x" {
                rewritten.push_str(if source[end..].trim_start().starts_with('[') {
                    "x"
                } else {
                    &names[0]
                });
            } else if names[..n].iter().any(|v| v == m.as_str()) {
                rewritten.push_str(m.as_str());
            } else {
                return Err("输入下标越界".into());
            }
        }
        rewritten.push_str(&source[end..]);
        let mut expr = parse_signal(&rewritten, &names)?;
        normalize(&mut expr, n)?;
        return Ok((expr, params));
    }
    let degree = match kind {
        "linear" => 1,
        "polynomial" | "trig" if q["degree"].is_null() => {
            if kind == "trig" {
                1
            } else {
                2
            }
        }
        "polynomial" | "trig" => q["degree"]
            .as_u64()
            .filter(|d| (1..=16).contains(d))
            .ok_or("阶数须为 1 到 16")? as usize,
        _ => return Err("未知静态模型".into()),
    };
    let mut terms = vec![];
    for d in 1..=degree {
        if kind == "trig" {
            for i in 0..n {
                for op in ["sin", "cos"] {
                    terms.push(Expr::Call(
                        op.into(),
                        vec![mul(Expr::Number(d as f64), Expr::Input(i))],
                    ));
                }
            }
        } else {
            powers(n, 0, d, &mut vec![], &mut terms)?;
        }
    }
    if terms.len() >= 64 || params.len() > terms.len() + 1 {
        return Err("模型参数数目不匹配或超过 64".into());
    }
    for i in params.len()..=terms.len() {
        let name = format!("c{i}");
        if names.contains(&name) {
            return Err("模型参数重名".into());
        }
        params.push(Param::new(name, &Value::Null)?);
    }
    let expr = terms
        .into_iter()
        .enumerate()
        .fold(Expr::Input(n), |acc, (i, e)| {
            Expr::Binary(
                "+".into(),
                Box::new(acc),
                Box::new(mul(Expr::Input(n + i + 1), e)),
            )
        });
    Ok((expr, params))
}

// Resolve static aliases before fitting. Indexing may never access a parameter.
fn normalize(e: &mut Expr, n: usize) -> Result<(), String> {
    match e {
        Expr::Index(i) => {
            let Expr::Number(k) = **i else {
                return Err("仅支持常量输入下标".into());
            };
            if k.fract() != 0. || k < 0. || k >= n as f64 {
                return Err("输入下标越界".into());
            }
            *e = Expr::Input(k as usize);
        }
        Expr::Unary(_, a) => normalize(a, n)?,
        Expr::Binary(_, a, b) => {
            normalize(a, n)?;
            normalize(b, n)?;
        }
        Expr::Call(name, args) => {
            if crate::analysis::signal_function(name) {
                return Err("静态模型不支持有状态信号函数".into());
            }
            for a in args {
                normalize(a, n)?;
            }
        }
        Expr::Compare(a, rest) => {
            normalize(a, n)?;
            for (_, b) in rest {
                normalize(b, n)?;
            }
        }
        Expr::If(a, b, c) => {
            normalize(a, n)?;
            normalize(b, n)?;
            normalize(c, n)?;
        }
        _ => {}
    }
    Ok(())
}

// Partial pivoting on the column-normalized normal equations. An undamped
// solve at the final point checks local identifiability independently of LM.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>, lambda: f64) -> Option<Vec<f64>> {
    let m = b.len();
    let norms: Vec<_> = (0..m).map(|i| a[i][i].sqrt().max(1e-100)).collect();
    for (i, row) in a.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v /= norms[i] * norms[j];
        }
        row[i] += lambda;
        b[i] /= norms[i];
    }
    for i in 0..m {
        let k = (i..m).max_by(|&j, &k| a[j][i].abs().total_cmp(&a[k][i].abs()))?;
        a.swap(i, k);
        b.swap(i, k);
        let pivot = a[i][i];
        if !pivot.is_finite() || pivot.abs() < 1e-11 {
            return None;
        }
        for v in &mut a[i][i..] {
            *v /= pivot;
        }
        b[i] /= pivot;
        let row = a[i].clone();
        for (j, r) in a.iter_mut().enumerate() {
            if j == i {
                continue;
            }
            let factor = r[i];
            for k in i..m {
                r[k] -= factor * row[k];
            }
            b[j] -= factor * b[i];
        }
    }
    for (v, n) in b.iter_mut().zip(norms) {
        *v /= n;
    }
    b.iter().all(|v| v.is_finite()).then_some(b)
}

fn predict(e: &Expr, row: &[f64], p: &[f64], buf: &mut Vec<f64>) -> Result<f64, String> {
    buf.clear();
    buf.extend_from_slice(&row[1..row.len() - 2]);
    buf.extend_from_slice(p);
    e.eval(row[0], buf)
}

fn optimize(
    e: &Expr,
    params: &[Param],
    rows: &[Vec<f64>],
    robust: bool,
    warnings: &mut Vec<String>,
) -> Result<Vec<f64>, String> {
    let mut p: Vec<_> = params.iter().map(|s| s.initial).collect();
    let free: Vec<_> = (0..p.len()).filter(|&i| !params[i].fixed).collect();
    let m = free.len();
    let y = rows[0].len() - 2;
    let mut buf = vec![];
    let mut lambda = 1e-3;
    let mut done = m == 0;
    for iteration in 0..=100 {
        let residuals = rows
            .iter()
            .map(|r| Ok(r[y] - predict(e, r, &p, &mut buf)?))
            .collect::<Result<Vec<_>, String>>()?;
        let delta = if robust {
            let mut errors: Vec<_> = residuals
                .iter()
                .zip(rows)
                .filter(|(_, r)| r[y + 1] > 0.)
                .map(|(v, _)| v.abs())
                .collect();
            let mid = errors.len() / 2;
            1.995
                * errors
                    .select_nth_unstable_by(mid, f64::total_cmp)
                    .1
                    .max(1e-12)
        } else {
            f64::INFINITY
        };
        let mut a = vec![vec![0.; m]; m];
        let mut b = vec![0.; m];
        let mut jac = vec![0.; m];
        let mut loss = 0.;
        let mut weights = Vec::with_capacity(rows.len());
        for (r, &res) in rows.iter().zip(&residuals) {
            let w = r[y + 1] * (delta / res.abs()).min(1.);
            weights.push(w);
            if w == 0. {
                continue;
            }
            loss += w * res * res;
            for (j, &i) in free.iter().enumerate() {
                let s = &params[i];
                let old = p[i];
                let h = if s.log {
                    1e-5 / s.scale
                } else {
                    1e-5 * (old.abs() / s.scale).max(1.)
                };
                let mut side = |d| {
                    p[i] = s.shift(old, d);
                    let step = if s.log {
                        p[i].ln() - old.ln()
                    } else {
                        p[i] - old
                    };
                    let out = predict(e, r, &p, &mut buf)
                        .ok()
                        .map(|v| (step / s.scale, v));
                    p[i] = old;
                    out.unwrap_or((0., r[y] - res))
                };
                let (u, hi) = side(h);
                let (l, lo) = side(-h);
                jac[j] = if u > l { (hi - lo) / (u - l) } else { 0. };
            }
            for j in 0..m {
                b[j] += w * jac[j] * res;
                for k in 0..=j {
                    a[j][k] += w * jac[j] * jac[k];
                }
            }
        }
        if !loss.is_finite() {
            return Err("拟合残差溢出，请调整尺度".into());
        }
        for j in 0..m {
            for k in 0..j {
                a[k][j] = a[j][k];
            }
        }
        if done || iteration == 100 {
            if solve(a, b, 0.).is_none() {
                warnings.push("雅可比矩阵秩不足，部分自由参数不可辨识".into());
            }
            if !done {
                warnings.push("达到迭代上限，拟合未收敛".into());
            }
            break;
        }
        // Remove outward directions on active bounds before solving for
        // correlated free parameters (projecting the full step biases them).
        for (j, &i) in free.iter().enumerate() {
            if (p[i] == params[i].lo && b[j] < 0.) || (p[i] == params[i].hi && b[j] > 0.) {
                for row in &mut a {
                    row[j] = 0.;
                }
                a[j].fill(0.);
                a[j][j] = 1.;
                b[j] = 0.;
            }
        }
        let step = solve(a, b, lambda).ok_or("求解失败，请检查数据尺度")?;
        let mut trial = p.clone();
        for (&i, d) in free.iter().zip(step) {
            trial[i] = params[i].shift(p[i], d);
        }
        let next = rows
            .iter()
            .zip(weights)
            .try_fold(0., |sum, (r, w)| {
                predict(e, r, &trial, &mut buf).map(|v| sum + w * (r[y] - v).powi(2))
            })
            .unwrap_or(f64::INFINITY);
        if next <= loss {
            done = trial == p || (loss - next) <= 1e-12 * loss;
            p = trial;
            lambda = (lambda / 3.).max(1e-10);
        } else {
            lambda *= 10.;
            if lambda > 1e14 {
                warnings.push("无法进一步降低残差，请检查初值和边界".into());
                done = true;
            }
        }
    }
    Ok(p)
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    C,
    Python,
    Fx,
}

fn render(e: &Expr, n: usize, p: &[f64], target: Target) -> String {
    let emit = |v: &Expr| render(v, n, p, target);
    let c = target == Target::C;
    match e {
        Expr::Number(x) => format!("({x:?})"),
        Expr::Time => "t".into(),
        Expr::Input(i) if *i >= n => format!("({:?})", p[*i - n]),
        Expr::Input(i) if target == Target::Fx => char::from(b'A' + *i as u8).to_string(),
        Expr::Input(i) => format!("x[{i}]"),
        Expr::Index(_) => unreachable!(),
        Expr::Unary(op, a) => format!("({} {})", if c && op == "not" { "!" } else { op }, emit(a)),
        Expr::Binary(op, a, b) => {
            let (a, b) = (emit(a), emit(b));
            match op.as_str() {
                "**" if c => format!("pow({a},{b})"),
                "//" if c => format!("floor((double){a}/{b})"),
                "%" if c => format!("fit_mod({a},{b})"),
                "/" if c => format!("((double){a}/{b})"),
                "and" if c => format!("({a} && {b})"),
                "or" if c => format!("({a} || {b})"),
                "and" | "or" => format!("(({a} != 0) {op} ({b} != 0))"),
                _ => format!("({a} {op} {b})"),
            }
        }
        Expr::If(cond, a, b) => {
            let (cond, a, b) = (emit(cond), emit(a), emit(b));
            if c {
                format!("({cond} ? {a} : {b})")
            } else {
                format!("({a} if {cond} else {b})")
            }
        }
        Expr::Compare(first, rest) => {
            let mut prev = emit(first);
            let mut parts = vec![];
            for (op, b) in rest {
                let next = emit(b);
                parts.push(format!("({prev} {op} {next})"));
                prev = next;
            }
            format!("({})", parts.join(if c { " && " } else { " and " }))
        }
        Expr::Call(name, args) => {
            let a: Vec<_> = args.iter().map(emit).collect();
            match name.as_str() {
                "abs" if c => format!("fabs({})", a[0]),
                "log" if c && a.len() == 2 => format!("(log({})/log({}))", a[0], a[1]),
                "min" | "max" if c => a
                    .into_iter()
                    .reduce(|x, y| format!("f{name}({x},{y})"))
                    .unwrap(),
                "sign" if c => format!("fit_sign({})", a[0]),
                "sign" if target == Target::Python => format!("fit_sign({})", a[0]),
                "clip" | "clamp" if target != Target::Fx => {
                    let f = if c { "f" } else { "" };
                    format!("{f}max({f}min({},{}),{})", a[0], a[2], a[1])
                }
                _ => format!("{name}({})", a.join(",")),
            }
        }
    }
}

pub(super) fn fit(q: &Value, rows: &[Vec<f64>], train: usize) -> Result<Value, String> {
    if train == 0 || train > rows.len() {
        return Err("训练集长度无效".into());
    }
    let width = rows[0].len();
    if !(4..=29).contains(&width)
        || rows
            .iter()
            .any(|r| r.len() != width || r.iter().any(|v| !v.is_finite()) || r[width - 1] < 0.)
        || !rows[..train].iter().any(|r| r[width - 1] > 0.)
    {
        return Err("请检查输入列数（1–26）、有限数值及非负权重，训练集至少需要一个正权重".into());
    }
    let n = width - 3;
    let (expr, mut params) = model(q, n)?;
    let mut warnings = vec![];
    let solver = q["solver"].as_str().unwrap_or("lm");
    let p = match solver {
        "rls" if q["model"] != "custom" && q["robust"] != true => {
            search::recursive(&expr, &params, &rows[..train])?
        }
        "lm" | "de" | "pso" => {
            if solver != "lm" {
                search::global(&expr, &mut params, &rows[..train], solver == "pso")?;
            }
            optimize(
                &expr,
                &params,
                &rows[..train],
                q["robust"] == true,
                &mut warnings,
            )?
        }
        _ => return Err("请检查求解器，RLS 仅用于非鲁棒的线性、多项式或谐波拟合".into()),
    };
    let mut buf = vec![];
    let predicted = rows
        .iter()
        .map(|r| predict(&expr, r, &p, &mut buf))
        .collect::<Result<Vec<_>, _>>()?;
    let mut values = json!({});
    for (s, &v) in params.iter().zip(&p) {
        values[&s.name] = json!(v);
    }
    let formula = render(&expr, n, &p, Target::Fx);
    let aliases: Vec<_> = (0..n)
        .map(|i| char::from(b'A' + i as u8).to_string())
        .collect();
    if let Err(err) = parse_signal(&formula, &aliases) {
        warnings.push(format!("F(x) 公式超出解析器限制，请拆分使用 · {err}"));
    }
    let body = render(&expr, n, &p, Target::C);
    let mut c = String::from("#include <math.h>\n");
    if body.contains("fit_mod(") {
        c.push_str("static double fit_mod(double a,double b) { double r=fmod(a,b); return r!=0 && ((r<0)!=(b<0)) ? r+b : r; }\n");
    }
    if body.contains("fit_sign(") {
        c.push_str("static double fit_sign(double a) { return (a>0)-(a<0); }\n");
    }
    c.push_str(&format!("double predict(double t, const double *x) {{\n    (void)t; (void)x;\n    return {body};\n}}\n"));
    let py = format!(
        "from math import *\n\ndef fit_sign(a):\n    return int(a>0)-int(a<0)\n\ndef predict(t, x):\n    return float({})\n",
        render(&expr, n, &p, Target::Python)
    );
    Ok(
        json!({"predicted":predicted,"parameters":values,"formula":formula,"files":{"model.c":c,"model.py":py,"formula.txt":formula},"warnings":warnings}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(x: &Value, y: f64) {
        assert!((x.as_f64().unwrap() - y).abs() < 1e-6, "{x} != {y}");
    }
    #[test]
    fn weighted_linear_holdout() {
        let rows = vec![
            vec![0., 0., 0., 1., 1.],
            vec![1., 1., 0., 3., 1.],
            vec![2., 0., 1., -2., 2.],
            vec![3., 2., 2., 99., 0.],
            vec![4., 3., 1., 900., 100.],
        ];
        let out = fit(&json!({"model":"linear"}), &rows, 4).unwrap();
        near(&out["predicted"][4], 4.);
        near(&out["parameters"]["c2"], -3.);
        assert_eq!(out["warnings"], json!([]));
        let e = parse_signal(out["formula"].as_str().unwrap(), &["A".into(), "B".into()]).unwrap();
        assert!((e.eval(0., &[3., 1.]).unwrap() - 4.).abs() < 1e-6);
    }

    #[test]
    fn polynomial_interaction_and_trig() {
        let rows: Vec<_> = (0..16)
            .map(|i| {
                let x = (i % 4) as f64;
                let z = (i / 4) as f64;
                vec![0., x, z, x * z + x * x - 2., 1.]
            })
            .collect();
        let out = fit(&json!({"model":"polynomial","degree":2}), &rows, 15).unwrap();
        near(&out["predicted"][15], 16.);
        let rows: Vec<_> = (0..20)
            .map(|i| {
                let x = i as f64 / 3.;
                vec![0., x, 2. * x.sin() - (2. * x).cos(), 1.]
            })
            .collect();
        let out = fit(&json!({"model":"trig","degree":2}), &rows, 19).unwrap();
        near(&out["predicted"][19], rows[19][2]);
    }

    #[test]
    fn custom_log_fixed_and_export() {
        let rows: Vec<_> = (0..24)
            .map(|i| {
                let x = i as f64 / 10.;
                vec![0., x, 3. * (-0.7 * x).exp() + 1., 1.]
            })
            .collect();
        let q = json!({"model":"custom","expr":"a*exp(-b*x1)+k","params":[{"name":"a","initial":2.,"scale":2.},{"name":"b","initial":0.3,"min":0.01,"max":1.,"log":true},{"name":"k","initial":1.,"fixed":true}]});
        let out = fit(&q, &rows, 20).unwrap();
        near(&out["parameters"]["a"], 3.);
        near(&out["parameters"]["b"], 0.7);
        near(&out["parameters"]["k"], 1.);
        for file in ["model.c", "model.py"] {
            assert!(out["files"][file].as_str().unwrap().contains("exp("));
        }
    }

    #[test]
    fn robust_bounds_and_rank() {
        let mut rows: Vec<_> = (-10..=10)
            .map(|i| vec![0., i as f64, 2. * i as f64 + 1., 1.])
            .collect();
        rows[10][2] = 10000.;
        let out = fit(&json!({"model":"linear","robust":true}), &rows, 21).unwrap();
        near(&out["parameters"]["c0"], 1.);
        let q = json!({"model":"custom","expr":"a*x[0]","params":[{"name":"a","max":1.}]});
        near(&fit(&q, &rows, 21).unwrap()["parameters"]["a"], 1.);
        let out = fit(&json!({"model":"linear"}), &rows, 1).unwrap();
        assert!(out["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.as_str().unwrap().contains("不可辨识")));
    }

    #[test]
    fn invalid_inputs() {
        let rows = vec![vec![0., 1., 2., 1.]];
        for expr in ["x2", "x[1]", "x99", "bad(x)", "1/0"] {
            assert!(fit(
                &json!({"model":"custom","expr":expr,"params":[{"name":"a"}]}),
                &rows,
                1
            )
            .is_err());
        }
        assert!(fit(&json!({"model":"linear"}), &rows, 0).is_err());
        assert!(fit(&json!({"model":"linear"}), &[vec![0., 1., 2., -1.]], 1).is_err());
    }
}
