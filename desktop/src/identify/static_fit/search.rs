use super::*;

// A reproducible coarse search on a bounded training subset, followed by LM
// over all training rows. Never inspect the holdout when choosing a seed.
pub(super) fn global(
    e: &Expr,
    params: &mut [Param],
    rows: &[Vec<f64>],
    swarm: bool,
) -> Result<(), String> {
    let free: Vec<_> = params
        .iter()
        .enumerate()
        .filter_map(|(i, s)| (!s.fixed).then_some(i))
        .collect();
    if free.is_empty() {
        return Ok(());
    }
    if free.len() > 12
        || free.iter().any(|&i| {
            let s = &params[i];
            !(s.hi - s.lo).is_finite() || s.log && s.lo <= 0.
        })
    {
        return Err("全局搜索需要 1–12 个自由参数并指定有限上下界".into());
    }
    let mut seed = 42u64;
    let mut random = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 11) as f64 / ((1u64 << 53) as f64)
    };
    let decode = |u: &[f64]| {
        let mut v: Vec<_> = params.iter().map(|s| s.initial).collect();
        for (&i, &x) in free.iter().zip(u) {
            let s = &params[i];
            v[i] = if s.log {
                (s.lo.ln() + x * (s.hi.ln() - s.lo.ln())).exp()
            } else {
                s.lo + x * (s.hi - s.lo)
            };
        }
        v
    };
    let y = rows[0].len() - 2;
    let mut buf = vec![];
    let mut score = |u: &[f64]| {
        let v = decode(u);
        let mut loss = 0.;
        for r in rows.iter().step_by(rows.len().div_ceil(512)) {
            let Ok(z) = predict(e, r, &v, &mut buf) else {
                return f64::INFINITY;
            };
            loss += r[y + 1] * (z - r[y]).powi(2);
        }
        loss
    };
    let count = (4 * free.len()).max(16);
    let mut pos: Vec<Vec<_>> = (0..count)
        .map(|_| free.iter().map(|_| random()).collect())
        .collect();
    let mut velocity = vec![vec![0.; free.len()]; count];
    let mut best = pos.clone();
    let mut cost: Vec<_> = pos.iter().map(|v| score(v)).collect();
    let winner = |c: &[f64]| (0..count).min_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap();
    for _ in 0..30 {
        let leader = best[winner(&cost)].clone();
        for i in 0..count {
            let mut candidate = pos[i].clone();
            let mut indices = vec![i];
            while indices.len() < 4 {
                let k = (random() * count as f64) as usize;
                if !indices.contains(&k) {
                    indices.push(k)
                }
            }
            let required = (random() * free.len() as f64) as usize;
            for (j, x) in candidate.iter_mut().enumerate() {
                if swarm {
                    let v = 0.7 * velocity[i][j]
                        + 1.4 * random() * (best[i][j] - *x)
                        + 1.4 * random() * (leader[j] - *x);
                    velocity[i][j] = v.clamp(-0.5, 0.5);
                    *x += velocity[i][j];
                } else if j == required || random() < 0.8 {
                    *x = pos[indices[1]][j] + 0.7 * (pos[indices[2]][j] - pos[indices[3]][j]);
                }
                *x = x.clamp(0., 1.);
            }
            let z = score(&candidate);
            if swarm || z < cost[i] {
                pos[i] = candidate.clone()
            }
            if z < cost[i] {
                cost[i] = z;
                best[i] = candidate
            }
        }
    }
    let k = winner(&cost);
    if !cost[k].is_finite() {
        return Err("全局搜索未找到有效参数".into());
    }
    let seed = decode(&best[k]);
    for (p, s) in params.iter_mut().zip(seed) {
        p.initial = s.clamp(p.lo, p.hi)
    }
    Ok(())
}

// Sequential weighted least squares for models linear in their coefficients.
pub(super) fn recursive(e: &Expr, params: &[Param], rows: &[Vec<f64>]) -> Result<Vec<f64>, String> {
    if params
        .iter()
        .any(|p| p.fixed || p.log || p.lo.is_finite() || p.hi.is_finite())
    {
        return Err("递推最小二乘只接受无约束系数".into());
    }
    let n = params.len();
    let mut beta = vec![0.; n];
    let mut cov = vec![vec![0.; n]; n];
    for (i, row) in cov.iter_mut().enumerate() {
        row[i] = 1e6
    }
    let mut buf = vec![];
    let mut basis = vec![0.; n];
    let mut unit = vec![0.; n];
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(v, w)| v * w).sum::<f64>();
    for row in rows {
        let y = row.len() - 2;
        if row[y + 1] == 0. {
            continue;
        }
        for i in 0..n {
            unit[i] = 1.;
            basis[i] = predict(e, row, &unit, &mut buf)?;
            unit[i] = 0.;
        }
        let gain: Vec<_> = cov.iter().map(|a| dot(a, &basis)).collect();
        let denom = 1. / row[y + 1] + dot(&basis, &gain);
        if !denom.is_finite() || denom <= 0. {
            return Err("递推矩阵不稳定，请缩放输入".into());
        }
        let innovation = row[y] - dot(&basis, &beta);
        for i in 0..n {
            beta[i] += gain[i] * innovation / denom;
            for (a, g) in cov[i].iter_mut().zip(&gain) {
                *a -= gain[i] * g / denom
            }
        }
    }
    Ok(beta)
}

#[test]
fn optimization_modes() {
    let rows: Vec<_> = (0..60)
        .map(|i| {
            let x = i as f64 / 10.;
            vec![x, x, 2. * x + 1., 1.]
        })
        .collect();
    for solver in ["de", "pso", "rls"] {
        let mut q = json!({"model":"linear","solver":solver});
        if solver != "rls" {
            q["params"] = json!([{"name":"b","min":-5,"max":5},{"name":"k","min":-5,"max":5}])
        }
        let res = fit(&q, &rows, 40).unwrap();
        assert!((res["predicted"][59].as_f64().unwrap() - 12.8).abs() < 1e-5);
    }
}
