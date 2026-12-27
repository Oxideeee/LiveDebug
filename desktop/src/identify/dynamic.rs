use serde_json::{json, Value};

pub(super) fn fit(q: &Value, rows: &[Vec<f64>], train: usize) -> Result<Value, String> {
    let width = rows.first().map_or(0, Vec::len);
    if width < 4
        || train < 2
        || train > rows.len()
        || rows
            .iter()
            .any(|r| r.len() != width || r.iter().any(|v| !v.is_finite()) || r[width - 1] < 0.)
        || rows.windows(2).any(|w| w[1][0] <= w[0][0])
    {
        return Err("动态辨识需要递增时间、有限数据和非负权重".into());
    }
    match q["model"].as_str() {
        Some("arx") => arx(q, rows, train, width - 3),
        Some("grey") => grey(q, rows, train, width - 3),
        _ => Err("未知动态模型".into()),
    }
}

// Incremental QR by Givens rotations, with the response in the last column.
struct Qr(Vec<Vec<f64>>);
impl Qr {
    fn new(n: usize) -> Self {
        Self(vec![vec![0.; n + 1]; n])
    }
    fn add(&mut self, row: &mut [f64]) {
        for (i, r) in self.0.iter_mut().enumerate() {
            if row[i] == 0. {
                continue;
            }
            let h = r[i].hypot(row[i]);
            let (c, s) = (r[i] / h, row[i] / h);
            for (a, b) in r[i..].iter_mut().zip(&mut row[i..]) {
                (*a, *b) = (c * *a + s * *b, c * *b - s * *a);
            }
        }
    }
    fn solve(self) -> Option<Vec<f64>> {
        let n = self.0.len();
        let mut x = vec![0.; n];
        for (i, r) in self.0.iter().enumerate().rev() {
            let scale = self.0[..=i].iter().map(|a| a[i].abs()).fold(0., f64::max);
            if r[i].abs() <= scale * 1e-11 {
                return None;
            }
            x[i] = (r[n] - dot(&r[i + 1..n], &x[i + 1..])) / r[i];
        }
        x.iter().all(|v| v.is_finite()).then_some(x)
    }
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn arx(q: &Value, r: &[Vec<f64>], train: usize, m: usize) -> Result<Value, String> {
    let auto = q["auto"].as_bool().unwrap_or(false);
    let integer = |name: &str, default: usize| {
        if q[name].is_null() {
            default
        } else {
            q[name]
                .as_f64()
                .filter(|x| x.fract() == 0. && *x >= 0.)
                .map_or(usize::MAX, |x| x as usize)
        }
    };
    let pmax = integer("order", if auto { 4 } else { 1 });
    let dmax = integer("delay", if auto { 8 } else { 1 });
    if !(1..=12).contains(&pmax) || dmax > 64 {
        return Err("ARX 阶次须为 1–12，延迟须为 0–64".into());
    }
    let candidates = if auto { pmax * (1 + dmax) } else { 1 };
    if (train as u64) * ((m + 1) * pmax).pow(2) as u64 * candidates as u64 > 600_000_000 {
        return Err("ARX 搜索量过大，请降低阶数、延迟上限或抽取样本".into());
    }
    let dt = r[1][0] - r[0][0];
    if r.windows(2)
        .any(|w| (w[1][0] - w[0][0] - dt).abs() > dt * 1e-4)
    {
        return Err("ARX 需要等间隔采样，请先重采样".into());
    }
    let y = m + 1;
    let history = |p: usize, d: usize| p + d.saturating_sub(1);
    // Compare BIC on identical training samples for every candidate.
    let start = history(pmax, dmax);
    let count = r[..train]
        .iter()
        .skip(start)
        .filter(|a| a[y + 1] > 0.)
        .count();
    let mut best = None;
    let mut score = f64::INFINITY;
    let features = |i: usize, p: usize, d: usize| {
        let mut x = Vec::with_capacity(p * (m + 1) + 1);
        for j in 1..=p {
            x.push(r[i - j][y])
        }
        for k in r[i].iter().enumerate().take(m + 1).skip(1).map(|(k, _)| k) {
            for j in 0..p {
                x.push(r[i - d - j][k])
            }
        }
        x.push(r[i][y]);
        x
    };
    for p in (if auto { 1 } else { pmax })..=pmax {
        let n = p * (m + 1);
        if count <= n || n > 256 {
            break;
        }
        for d in (if auto { 0 } else { dmax })..=dmax {
            let mut qr = Qr::new(n);
            for (i, sample) in r.iter().enumerate().take(train).skip(start) {
                let mut row = features(i, p, d);
                for a in &mut row {
                    *a *= sample[y + 1].sqrt()
                }
                qr.add(&mut row);
            }
            let Some(c) = qr.solve() else { continue };
            let mut err = 0.;
            let mut energy = 0.;
            for (i, sample) in r.iter().enumerate().take(train).skip(start) {
                let w = sample[y + 1];
                err += w * (dot(&c, &features(i, p, d)[..n]) - sample[y]).powi(2);
                energy += w * sample[y].powi(2);
            }
            let bic = count as f64
                * (err.max(energy * 1e-26).max(f64::MIN_POSITIVE) / count as f64).ln()
                + n as f64 * (count as f64).ln();
            if bic < score {
                best = Some((p, d, c));
                score = bic
            }
        }
    }
    let (p, d, c) = best.ok_or("ARX 样本不足、输入共线或系数超过 256 个")?;
    let h = history(p, d);
    let mut pred: Vec<_> = r[..h].iter().map(|a| a[y]).collect();
    for i in h..r.len() {
        let x = features(i, p, d);
        let v = dot(&c[p..], &x[p..c.len()])
            + c[..p]
                .iter()
                .enumerate()
                .map(|(j, a)| a * pred[i - j - 1])
                .sum::<f64>();
        if !v.is_finite() {
            return Err("ARX 自由仿真发散".into());
        }
        pred.push(v);
    }
    let mut den = vec![1.];
    den.extend(c[..p].iter().map(|a| -a));
    let mut num = vec![vec![0.; h + 1]; m];
    let mut params = json!({"order":p,"delay":d});
    let mut terms = Vec::new();
    let mut code = Vec::new();
    for (i, a) in c.iter().enumerate() {
        let j = i % p;
        let k = i / p;
        let (name, term, access) = if k == 0 {
            (
                format!("a{}", j + 1),
                format!("y[k-{}]", j + 1),
                format!("past_y[{j}]"),
            )
        } else {
            num[k - 1][d + j] = *a;
            (
                format!("b{k}_{}", j + 1),
                format!("x{k}[k-{}]", d + j),
                format!("x[{}][{}]", d + j, k - 1),
            )
        };
        params[name] = json!(a);
        terms.push(format!("({a})*{term}"));
        code.push(format!("({a:e})*{access}"));
    }
    // Observable companion realization in descending powers of z.
    let mut a = vec![vec![0.; h]; h];
    let mut b = vec![vec![0.; m]; h];
    let mut out = vec![0.; h];
    out[0] = 1.;
    let direct: Vec<_> = num.iter().map(|v| v[0]).collect();
    for i in 0..h {
        a[i][0] = c[..p].get(i).copied().unwrap_or(0.);
        if i + 1 < h {
            a[i][i + 1] = 1.
        }
        for k in 0..m {
            b[i][k] = num[k][i + 1] + a[i][0] * direct[k]
        }
    }
    let rhs = code.join(" + ");
    let files = json!({"arx.c":format!("// Newest first: past_y[0]=y[k-1], x[0]=current inputs\ndouble step(const double past_y[{p}], const double x[][{m}]) {{ return {rhs}; }}\n"),
 "arx.py":format!("def step(past_y, x):\n    # Newest first, x[0] contains current inputs\n    return {rhs}\n")});
    Ok(
        json!({"predicted":pred,"parameters":params,"formula":format!("y[k] = {}",terms.join(" + ")),"files":files,"warnings":[format!("前 {h} 行用实测输出初始化，后续自由仿真")],"transferFunction":{"numerator":num,"denominator":den,"dt":dt,"variable":"z^-1"},"stateSpace":{"A":a,"B":b,"C":[out],"D":[direct],"dt":dt}}),
    )
}

// Parse a restricted expression once. Exports are generated from the same tree,
// never by interpolating the user's expression or identifiers into source.
enum Expr {
    Num(f64),
    Time,
    State,
    Input(usize),
    Param(usize),
    Unary(String, Box<Expr>),
    Binary(char, Box<Expr>, Box<Expr>),
}
struct Parser<'a> {
    s: &'a str,
    names: &'a [String],
    m: usize,
}
const FUN: [&str; 7] = ["sin", "cos", "exp", "log", "sqrt", "abs", "tanh"];
impl Parser<'_> {
    fn take(&mut self, c: char) -> bool {
        self.s = self.s.trim_start();
        if let Some(rest) = self.s.strip_prefix(c) {
            self.s = rest;
            true
        } else {
            false
        }
    }
    fn parse(&mut self, min: u8, depth: usize) -> Result<Expr, String> {
        if depth > 48 {
            return Err("表达式嵌套过深".into());
        }
        let mut lhs = if self.take('(') {
            let v = self.parse(0, depth + 1)?;
            if !self.take(')') {
                return Err("缺少右括号".into());
            }
            v
        } else if self.take('-') {
            Expr::Unary("-".into(), Box::new(self.parse(3, depth + 1)?))
        } else if self.take('+') {
            self.parse(3, depth + 1)?
        } else {
            let s = self.s;
            let first = s.as_bytes().first().ok_or("缺少操作数")?;
            if first.is_ascii_digit() || *first == b'.' {
                let mut n = 0;
                for (i, c) in s.bytes().enumerate() {
                    if c.is_ascii_digit()
                        || matches!(c, b'.' | b'e' | b'E')
                        || (i > 0
                            && matches!(c, b'+' | b'-')
                            && matches!(s.as_bytes()[i - 1], b'e' | b'E'))
                    {
                        n += 1
                    } else {
                        break;
                    }
                }
                self.s = &s[n..];
                Expr::Num(
                    s[..n]
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or("数字格式错误")?,
                )
            } else {
                let n = s
                    .bytes()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                    .count();
                let id = &s[..n];
                self.s = &s[n..];
                if FUN.contains(&id) && self.take('(') {
                    let v = self.parse(0, depth + 1)?;
                    if !self.take(')') {
                        return Err("函数缺少右括号".into());
                    }
                    Expr::Unary(id.into(), Box::new(v))
                } else {
                    match id {
                        "t" => Expr::Time,
                        "y" => Expr::State,
                        "x" | "u" => Expr::Input(0),
                        _ => {
                            if let Some(i) = self.names.iter().position(|x| x == id) {
                                Expr::Param(i)
                            } else if let Some(k) = id
                                .strip_prefix('x')
                                .and_then(|x| x.parse::<usize>().ok())
                                .filter(|k| (1..=self.m).contains(k))
                            {
                                Expr::Input(k - 1)
                            } else {
                                return Err(format!("未知符号 {id}"));
                            }
                        }
                    }
                }
            }
        };
        loop {
            self.s = self.s.trim_start();
            let Some(c) = self.s.chars().next() else {
                break;
            };
            let prec = match c {
                '+' | '-' => 1,
                '*' | '/' => 2,
                '^' => 3,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.s = &self.s[1..];
            lhs = Expr::Binary(
                c,
                Box::new(lhs),
                Box::new(self.parse(prec + u8::from(c != '^'), depth + 1)?),
            );
        }
        Ok(lhs)
    }
}
impl Expr {
    fn eval(&self, t: f64, y: f64, x: &[f64], p: &[f64]) -> f64 {
        let eval = |e: &Expr| e.eval(t, y, x, p);
        match self {
            Self::Num(v) => *v,
            Self::Time => t,
            Self::State => y,
            Self::Input(i) => x[*i],
            Self::Param(i) => p[*i],
            Self::Unary(op, a) => {
                let a = eval(a);
                match op.as_str() {
                    "-" => -a,
                    "sin" => a.sin(),
                    "cos" => a.cos(),
                    "exp" => a.exp(),
                    "log" => a.ln(),
                    "sqrt" => a.sqrt(),
                    "abs" => a.abs(),
                    "tanh" => a.tanh(),
                    _ => unreachable!(),
                }
            }
            Self::Binary(op, a, b) => {
                let (a, b) = (eval(a), eval(b));
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => a / b,
                    '^' => a.powf(b),
                    _ => unreachable!(),
                }
            }
        }
    }
    fn source(&self, p: &[f64]) -> String {
        match self {
            Self::Num(v) => format!("({v:e})"),
            Self::Time => "t".into(),
            Self::State => "y".into(),
            Self::Input(i) => format!("x[{i}]"),
            Self::Param(i) => format!("({:e})", p[*i]),
            Self::Unary(op, a) => {
                format!("{}({})", if op == "abs" { "fabs" } else { op }, a.source(p))
            }
            Self::Binary(op, a, b) => {
                let (a, b) = (a.source(p), b.source(p));
                if *op == '^' {
                    format!("pow({a},{b})")
                } else {
                    format!("({a} {op} {b})")
                }
            }
        }
    }
    fn simulate(&self, r: &[Vec<f64>], p: &[f64]) -> Option<Vec<f64>> {
        let mut y = r[0][r[0].len() - 2];
        let mut out = Vec::with_capacity(r.len());
        out.push(y);
        for pair in r.windows(2) {
            let t = pair[0][0];
            let h = pair[1][0] - t;
            let f = |time, state| self.eval(time, state, &pair[0][1..], p);
            let a = f(t, y);
            let b = f(t + h / 2., y + h * a / 2.);
            let c = f(t + h / 2., y + h * b / 2.);
            let d = f(t + h, y + h * c);
            y += h * (a + 2. * b + 2. * c + d) / 6.;
            if !y.is_finite() {
                return None;
            }
            out.push(y)
        }
        Some(out)
    }
}
fn grey(q: &Value, r: &[Vec<f64>], train: usize, m: usize) -> Result<Value, String> {
    let expr = q["expr"].as_str().ok_or("请填写 dy/dt 右端")?;
    if expr.len() > 512 {
        return Err("方程超过 512 字节".into());
    }
    let mut names = Vec::new();
    let mut z = Vec::new();
    let mut logs = Vec::new();
    let mut free = Vec::new();
    for (i, item) in q["params"].as_array().into_iter().flatten().enumerate() {
        let name = item["name"].as_str().unwrap_or("");
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || matches!(name, "x" | "u" | "t" | "y")
            || FUN.contains(&name)
            || name
                .strip_prefix('x')
                .is_some_and(|s| s.parse::<usize>().is_ok())
            || names.iter().any(|a| a == name)
        {
            return Err(format!("参数名冲突或无效 {name}"));
        }
        names.push(name.to_owned());
        let log = item["log"].as_bool().unwrap_or(false);
        let init = item["initial"].as_f64().ok_or("缺少初值")?;
        let lo = item["min"]
            .as_f64()
            .unwrap_or(if log { 1e-100 } else { -1e100 });
        let hi = item["max"].as_f64().unwrap_or(1e100);
        if lo > init || init > hi || (log && lo <= 0.) {
            return Err(format!("{name} 初值超界或对数下界非正"));
        }
        let tr = |v: f64| if log { v.ln() } else { v };
        logs.push(log);
        z.push(tr(init));
        if lo < hi && !item["fixed"].as_bool().unwrap_or(false) {
            free.push((i, tr(lo), tr(hi)))
        }
    }
    if free.len() > 16 || r[1..train].iter().filter(|a| a[m + 2] > 0.).count() < free.len().max(1) {
        return Err("灰箱最多 16 个自由参数，需足够正权重样本".into());
    }
    let mut parser = Parser {
        s: expr,
        names: &names,
        m,
    };
    let tree = parser.parse(0, 0)?;
    if !parser.s.trim().is_empty() {
        return Err("方程末尾有多余字符".into());
    }
    let unpack = |v: &[f64]| {
        v.iter()
            .zip(&logs)
            .map(|(&a, &log)| if log { a.exp() } else { a })
            .collect::<Vec<_>>()
    };
    let simulate = |v: &[f64]| tree.simulate(&r[..train], &unpack(v));
    let loss = |v: &[f64]| {
        v.iter()
            .zip(r)
            .map(|(x, row)| row[m + 2] * (x - row[m + 1]).powi(2))
            .sum::<f64>()
    };
    let mut pred = simulate(&z).ok_or("初值积分发散，请调整初值或采样间隔")?;
    let mut lambda = 1e-3_f64;
    let mut warnings =
        vec!["首行实测 y 初始化，输入零阶保持，每个采样间隔执行一步 RK4".to_string()];
    // Damped Gauss-Newton with box projection in linear/log coordinates.
    for iteration in 0..80 {
        if free.is_empty() || loss(&pred) == 0. {
            break;
        }
        let mut jac = Vec::new();
        for &(i, lo, hi) in &free {
            let eps = 1e-6 * z[i].abs().max(1.);
            let mut trial = z.clone();
            let column = [eps, -eps]
                .into_iter()
                .find_map(|delta| {
                    trial[i] = (z[i] + delta).clamp(lo, hi);
                    let step = trial[i] - z[i];
                    if step == 0. {
                        return None;
                    }
                    Some(
                        simulate(&trial)?
                            .iter()
                            .zip(&pred)
                            .map(|(a, b)| (a - b) / step)
                            .collect::<Vec<_>>(),
                    )
                })
                .ok_or("参数扰动导致积分发散")?;
            jac.push(column);
        }
        let n = free.len();
        let mut qr = Qr::new(n);
        let mut row = vec![0.; n + 1];
        for i in 1..train {
            let w = r[i][m + 2].sqrt();
            for j in 0..n {
                row[j] = w * jac[j][i]
            }
            row[n] = w * (r[i][m + 1] - pred[i]);
            qr.add(&mut row);
        }
        for j in 0..n {
            row.fill(0.);
            row[j] = lambda.sqrt() * qr.0[j][j].max(1e-10);
            qr.add(&mut row)
        }
        let delta = qr.solve().ok_or("灰箱参数求解失败")?;
        let mut trial = z.clone();
        for (&(i, lo, hi), step) in free.iter().zip(delta) {
            trial[i] = (z[i] + step).clamp(lo, hi)
        }
        if trial == z {
            break;
        }
        let old = loss(&pred);
        if let Some(next) = simulate(&trial).filter(|v| loss(v) < old) {
            z = trial;
            pred = next;
            lambda = (lambda / 3.).max(1e-12);
            if old - loss(&pred) <= old * 1e-10 {
                break;
            }
        } else {
            lambda *= 10.
        }
        if lambda > 1e14 || iteration == 79 {
            warnings.push("优化停滞或达到迭代上限，请检查参数可辨识性".into());
            break;
        }
    }
    let p = unpack(&z);
    let predicted = tree.simulate(r, &p).ok_or("验证区间积分发散")?;
    let mut parameters = json!({});
    for (key, v) in names.iter().zip(&p) {
        parameters[key] = json!(v)
    }
    let rhs = tree.source(&p);
    let files = json!({"grey.c":format!("#include <math.h>
static double f(double t,double y,const double *x) {{ (void)t; (void)y; (void)x; return {rhs}; }}
double step(double t,double y,const double *x,double h) {{
    double a=f(t,y,x), b=f(t+h/2,y+h*a/2,x);
    double c=f(t+h/2,y+h*b/2,x), d=f(t+h,y+h*c,x);
    return y+h*(a+2*b+2*c+d)/6;
}}
"),"grey.py":format!("from math import sin, cos, exp, log, sqrt, fabs, tanh, pow

def f(t, y, x):
    return {rhs}

def step(t, y, x, h):
    a = f(t, y, x)
    b = f(t+h/2, y+h*a/2, x)
    c = f(t+h/2, y+h*b/2, x)
    d = f(t+h, y+h*c, x)
    return y+h*(a+2*b+2*c+d)/6
")});
    Ok(
        json!({"predicted":predicted,"parameters":parameters,"formula":format!("dy/dt = {expr}"),"files":files,"warnings":warnings}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(d: usize) -> Vec<Vec<f64>> {
        let mut rows: Vec<Vec<f64>> = Vec::new();
        for i in 0..100 {
            let x = ((i * 37 + 13) % 53) as f64;
            let u = ((i * i + 11) % 31) as f64;
            let (a, b) = if d == 0 {
                (x, u)
            } else if i >= d {
                (rows[i - d][1], rows[i - d][2])
            } else {
                (0., 0.)
            };
            let y = 0.4 * rows.last().map_or(0., |v| v[3]) + 2. * a - 0.7 * b;
            rows.push(vec![i as f64, x, u, y, 1.]);
        }
        rows
    }
    #[test]
    fn auto_delay_and_free_validation() {
        let mut r = data(3);
        let expected = r[99][3];
        for row in &mut r[75..] {
            row[3] = 9999.
        }
        let v = fit(
            &json!({"model":"arx","order":3,"delay":5,"auto":true}),
            &r,
            75,
        )
        .unwrap();
        assert_eq!(v["parameters"]["order"], 1);
        assert_eq!(v["parameters"]["delay"], 3);
        assert!((v["predicted"][99].as_f64().unwrap() - expected).abs() < 1e-9);
        assert!((v["transferFunction"]["numerator"][1][3].as_f64().unwrap() + 0.7).abs() < 1e-9);
    }
    #[test]
    fn realization_matches_direct_and_delayed_inputs() {
        for d in [0, 1, 3] {
            let r = data(d);
            let v = fit(&json!({"model":"arx","order":1,"delay":d}), &r, 80).unwrap();
            let s = &v["stateSpace"];
            let mat =
                |name: &str| serde_json::from_value::<Vec<Vec<f64>>>(s[name].clone()).unwrap();
            let (a, b, c, e) = (mat("A"), mat("B"), mat("C"), mat("D"));
            let mut state = vec![0.; a.len()];
            for row in r {
                let u = &row[1..3];
                assert!((dot(&c[0], &state) + dot(&e[0], u) - row[3]).abs() < 1e-9);
                state = a
                    .iter()
                    .zip(&b)
                    .map(|(x, y)| dot(x, &state) + dot(y, u))
                    .collect();
            }
        }
    }
    #[test]
    fn grey_log_fixed_weights_and_bounds() {
        let mut r: Vec<_> = (0..50)
            .map(|i| {
                let t = i as f64 / 10.;
                vec![t, 1., 2. * (1. - (-t).exp()), 1.]
            })
            .collect();
        r[12][2] = 1000.;
        r[12][3] = 0.;
        let mut q = json!({"model":"grey","expr":"(k*x1-y)/tau","params":[{"name":"k","initial":0.5,"min":0.1,"max":5,"log":true},{"name":"tau","initial":1,"fixed":true}]});
        let v = fit(&q, &r, 35).unwrap();
        assert!((v["parameters"]["k"].as_f64().unwrap() - 2.).abs() < 1e-5);
        assert_eq!(v["parameters"]["tau"], 1.);
        assert!((v["predicted"][49].as_f64().unwrap() - r[49][2]).abs() < 1e-5);
        q["params"][0]["max"] = json!(1.5);
        assert_eq!(fit(&q, &r, 35).unwrap()["parameters"]["k"], 1.5);
    }
    #[test]
    fn rejects_bad_data_and_unsafe_syntax() {
        let mut r = data(1);
        for expr in ["x3", "y;exit()", "exp(", "1/0", "sqrt(-1)", "x1**2"] {
            assert!(fit(&json!({"model":"grey","expr":expr}), &r, 50).is_err());
        }
        r[1][0] = 0.9;
        assert!(fit(&json!({"model":"arx"}), &r, 50).is_err());
        for row in &mut r {
            row[4] = 0.
        }
        assert!(fit(&json!({"model":"grey","expr":"x1"}), &r, 50).is_err());
    }
    #[test]
    fn time_power_and_zero_order_hold() {
        let r = vec![
            vec![0., 2., 0., 1.],
            vec![1., 8., 0., 1.],
            vec![2., 0., 0., 1.],
        ];
        let v = fit(
            &json!({"model":"grey","expr":"-x^2 + 3*t^2 + abs(-1e-1)"}),
            &r,
            2,
        )
        .unwrap();
        assert!((v["predicted"][2].as_f64().unwrap() + 59.8).abs() < 1e-10);
    }
}
