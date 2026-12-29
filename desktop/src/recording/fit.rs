//! 8-model A/B interval curve fitting aligned with `live_debug/core.py::fit_interval_curve`.
use super::Recording;
use rustfft::{num_complex::Complex, FftPlanner};
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

fn fmt_c(v: f64) -> String {
    let fv = if v.abs() < 1e-14 { 0.0 } else { v };
    let sci = format!("{fv:.5e}");
    let Some((mantissa, exp)) = sci.split_once('e') else {
        return sci;
    };
    let e: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&e) {
        let m = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{m}e{e:+03}")
    } else {
        let digits = (5 - e).max(0) as usize;
        let text = format!("{fv:.digits$}");
        if digits == 0 {
            text
        } else {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    }
}

fn signed_term(coef: f64, body: &str, first: bool) -> String {
    let fv = if coef.abs() < 1e-14 { 0.0 } else { coef };
    if !first && fv == 0.0 {
        return String::new();
    }
    let mag = fmt_c(fv.abs());
    if first {
        if fv < 0.0 {
            format!("-{mag}{body}")
        } else {
            format!("{mag}{body}")
        }
    } else if fv < 0.0 {
        format!(" - {mag}{body}")
    } else {
        format!(" + {mag}{body}")
    }
}

fn sup_str(k: usize) -> String {
    k.to_string()
        .chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            other => other,
        })
        .collect()
}

fn format_poly_expr(coeffs_desc: &[f64], var_math: &str, var_code: &str) -> (String, String) {
    let deg = coeffs_desc.len().saturating_sub(1);
    let mut m_parts = String::new();
    let mut c_parts = String::new();
    for (idx, &c) in coeffs_desc.iter().enumerate() {
        let p = deg - idx;
        if !m_parts.is_empty() && c.abs() < 1e-14 {
            continue;
        }
        let first = m_parts.is_empty();
        if p == 0 {
            m_parts.push_str(&signed_term(c, "", first));
            c_parts.push_str(&signed_term(c, "", first));
        } else if p == 1 {
            m_parts.push_str(&signed_term(c, &format!("·{var_math}"), first));
            c_parts.push_str(&signed_term(c, &format!("*{var_code}"), first));
        } else {
            m_parts.push_str(&signed_term(
                c,
                &format!("·{var_math}{}", sup_str(p)),
                first,
            ));
            c_parts.push_str(&signed_term(c, &format!("*({var_code}**{p})"), first));
        }
    }
    if m_parts.is_empty() {
        ("0".into(), "0.0".into())
    } else {
        (m_parts, c_parts)
    }
}

/// Solve `A x = b` via Gaussian elimination with partial pivoting.
fn solve_linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let mut pivot = col;
        let mut best = a[col][col].abs();
        for (r, row) in a.iter().enumerate().skip(col + 1) {
            let v = row[col].abs();
            if v > best {
                best = v;
                pivot = r;
            }
        }
        if !best.is_finite() || best < 1e-18 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let diag = a[col][col];
        for r in (col + 1)..n {
            let factor = a[r][col] / diag;
            a[r][col] = 0.0;
            for c in (col + 1)..n {
                a[r][c] -= factor * a[col][c];
            }
            b[r] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let mut sum = b[r];
        for c in (r + 1)..n {
            sum -= a[r][c] * x[c];
        }
        let v = sum / a[r][r];
        if !v.is_finite() {
            return None;
        }
        x[r] = v;
    }
    Some(x)
}

/// Linear least squares `min ||X beta - y||_2` via Householder QR (numerically stable up to high degree).
fn lstsq(cols: &[Vec<f64>], y: &[f64]) -> Option<Vec<f64>> {
    let p = cols.len();
    let n = y.len();
    if p == 0 || n < p {
        return None;
    }
    // Column scaling improves conditioning for Vandermonde matrices.
    let scales: Vec<f64> = cols
        .iter()
        .map(|col| {
            let norm = col.iter().map(|v| v * v).sum::<f64>().sqrt();
            if norm > 1e-18 && norm.is_finite() {
                norm
            } else {
                1.0
            }
        })
        .collect();
    let mut r_cols: Vec<Vec<f64>> = cols
        .iter()
        .zip(&scales)
        .map(|(col, &s)| col.iter().map(|&v| v / s).collect())
        .collect();
    let mut qtb = y.to_vec();

    for k in 0..p {
        let norm_sq: f64 = r_cols[k][k..n].iter().map(|&v| v * v).sum();
        let norm = norm_sq.sqrt();
        if !norm.is_finite() || norm < 1e-15 {
            continue;
        }
        let sign = if r_cols[k][k] >= 0.0 { 1.0 } else { -1.0 };
        let u0 = r_cols[k][k] + sign * norm;
        let mut v = vec![0.0; n - k];
        v[0] = u0;
        v[1..].copy_from_slice(&r_cols[k][(k + 1)..n]);
        let v_norm_sq: f64 = v.iter().map(|x| x * x).sum();
        if v_norm_sq < 1e-30 {
            continue;
        }
        let beta = 2.0 / v_norm_sq;
        for col in r_cols.iter_mut().skip(k) {
            let mut dot = 0.0;
            for (i, &vi) in v.iter().enumerate() {
                dot += vi * col[k + i];
            }
            for (i, &vi) in v.iter().enumerate() {
                col[k + i] -= beta * dot * vi;
            }
        }
        let mut dot_y = 0.0;
        for (i, &vi) in v.iter().enumerate() {
            dot_y += vi * qtb[k + i];
        }
        for (i, &vi) in v.iter().enumerate() {
            qtb[k + i] -= beta * dot_y * vi;
        }
    }

    let mut x = vec![0.0; p];
    for k in (0..p).rev() {
        let diag = r_cols[k][k];
        if !diag.is_finite() || diag.abs() < 1e-14 {
            x[k] = 0.0;
            continue;
        }
        let mut sum = qtb[k];
        for j in (k + 1)..p {
            sum -= r_cols[j][k] * x[j];
        }
        x[k] = sum / diag;
    }
    for (xi, &s) in x.iter_mut().zip(&scales) {
        *xi /= s;
        if !xi.is_finite() {
            return None;
        }
    }
    Some(x)
}

fn polyfit_desc(x: &[f64], y: &[f64], deg: usize) -> Option<Vec<f64>> {
    // Center & normalize x to [-1, 1] for stability, then transform back or solve directly
    let cols: Vec<Vec<f64>> = (0..=deg)
        .rev()
        .map(|pow| x.iter().map(|&v| v.powi(pow as i32)).collect())
        .collect();
    lstsq(&cols, y)
}

fn polyval_desc(coeffs: &[f64], x: f64) -> f64 {
    coeffs.iter().fold(0.0, |acc, &c| acc * x + c)
}

fn sse(y: &[f64], yhat: &[f64]) -> f64 {
    y.iter()
        .zip(yhat)
        .map(|(&a, &b)| {
            let d = a - b;
            d * d
        })
        .sum()
}

/// Bounded Levenberg-Marquardt nonlinear least squares with central-difference Jacobian.
fn bounded_lm<F>(
    x: &[f64],
    y: &[f64],
    p0: &[f64],
    lo: &[f64],
    hi: &[f64],
    max_iter: usize,
    eval: F,
) -> (Vec<f64>, f64)
where
    F: Fn(&[f64], &[f64], &mut [f64]),
{
    let m = p0.len();
    let n = x.len();
    let mut p: Vec<f64> = p0
        .iter()
        .enumerate()
        .map(|(i, &v)| v.clamp(lo[i], hi[i]))
        .collect();
    let mut yhat = vec![0.0; n];
    eval(&p, x, &mut yhat);
    let mut best_sse = sse(y, &yhat);
    let mut best_p = p.clone();
    if !best_sse.is_finite() {
        return (best_p, f64::INFINITY);
    }

    let mut lambda = 1e-3;
    let mut jac = vec![vec![0.0; n]; m];
    let mut y_plus = vec![0.0; n];
    let mut y_minus = vec![0.0; n];
    let mut cand = vec![0.0; m];
    let mut y_cand = vec![0.0; n];

    for _ in 0..max_iter {
        // Residuals r = y - yhat
        for j in 0..m {
            let h = (p[j].abs() * 1e-6).max(1e-7);
            let mut pj = p.clone();
            let p_hi = (p[j] + h).min(hi[j]);
            let p_lo = (p[j] - h).max(lo[j]);
            let step = p_hi - p_lo;
            if step <= 1e-15 {
                jac[j].fill(0.0);
                continue;
            }
            pj[j] = p_hi;
            eval(&pj, x, &mut y_plus);
            pj[j] = p_lo;
            eval(&pj, x, &mut y_minus);
            for i in 0..n {
                let d = (y_plus[i] - y_minus[i]) / step;
                jac[j][i] = if d.is_finite() { d } else { 0.0 };
            }
        }

        let mut jtj = vec![vec![0.0; m]; m];
        let mut jtr = vec![0.0; m];
        for j in 0..m {
            let mut sum_r = 0.0;
            for i in 0..n {
                sum_r += jac[j][i] * (y[i] - yhat[i]);
            }
            jtr[j] = sum_r;
            for k in j..m {
                let mut sum_jk = 0.0;
                for i in 0..n {
                    sum_jk += jac[j][i] * jac[k][i];
                }
                jtj[j][k] = sum_jk;
                jtj[k][j] = sum_jk;
            }
        }

        let mut accepted = false;
        for _ in 0..8 {
            let mut lhs = jtj.clone();
            for (j, row) in lhs.iter_mut().enumerate() {
                let diag = row[j].abs().max(1e-8);
                row[j] += lambda * diag;
            }
            let Some(delta) = solve_linear(lhs, jtr.clone()) else {
                lambda = (lambda * 10.0).min(1e12);
                continue;
            };
            let mut max_step = 0.0_f64;
            for j in 0..m {
                let next = (p[j] + delta[j]).clamp(lo[j], hi[j]);
                max_step = max_step.max((next - p[j]).abs() / (p[j].abs().max(1.0)));
                cand[j] = next;
            }
            eval(&cand, x, &mut y_cand);
            let cand_sse = sse(y, &y_cand);
            if cand_sse.is_finite() && cand_sse < best_sse {
                let rel_improv = (best_sse - cand_sse) / best_sse.max(1e-30);
                p.copy_from_slice(&cand);
                yhat.copy_from_slice(&y_cand);
                best_sse = cand_sse;
                best_p.copy_from_slice(&cand);
                lambda = (lambda * 0.35).max(1e-12);
                accepted = true;
                if rel_improv < 1e-12 && max_step < 1e-9 {
                    return (best_p, best_sse);
                }
                break;
            }
            lambda = (lambda * 5.0).min(1e12);
        }
        if !accepted && lambda >= 1e11 {
            break;
        }
    }
    (best_p, best_sse)
}

fn estimate_dominant_freq(u: &[f64], y: &[f64], span: f64, center: f64) -> f64 {
    let n_pts = u.len();
    let m_grid = (n_pts * 2).clamp(64, 2048);
    let dt = span / (m_grid - 1).max(1) as f64;
    let mut n_fft = 1024usize;
    while n_fft < m_grid * 4 {
        n_fft *= 2;
    }
    let mut buf = vec![Complex::new(0.0, 0.0); n_fft];
    let mut cursor = 0usize;
    for (k, cell) in buf.iter_mut().enumerate().take(m_grid) {
        let tk = k as f64 * dt;
        while cursor + 1 < n_pts && u[cursor + 1] < tk {
            cursor += 1;
        }
        let val = if cursor + 1 >= n_pts {
            y[n_pts - 1]
        } else {
            let d = u[cursor + 1] - u[cursor];
            if d > 1e-12 {
                let a = ((tk - u[cursor]) / d).clamp(0.0, 1.0);
                y[cursor] + (y[cursor + 1] - y[cursor]) * a
            } else {
                y[cursor]
            }
        };
        let win = 0.5 * (1.0 - (2.0 * PI * k as f64 / (m_grid - 1).max(1) as f64).cos());
        cell.re = (val - center) * win;
    }
    FftPlanner::<f64>::new().plan_fft_forward(n_fft).process(&mut buf);
    let half = n_fft / 2;
    let mut best_k = 1usize;
    let mut best_mag = -1.0_f64;
    for (k, c) in buf.iter().enumerate().take(half).skip(1) {
        let mag = c.norm();
        if mag > best_mag {
            best_mag = mag;
            best_k = k;
        }
    }
    let df = 1.0 / (n_fft as f64 * dt);
    let delta_k = if best_k >= 1 && best_k + 1 < half {
        let s_l = buf[best_k - 1].norm();
        let s_c = buf[best_k].norm();
        let s_r = buf[best_k + 1].norm();
        let denom = s_l - 2.0 * s_c + s_r;
        if denom.abs() > 1e-12 {
            (0.5 * (s_l - s_r) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    } else {
        0.0
    };
    ((best_k as f64 + delta_k) * df).max(0.05 / span)
}

fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut s = values.to_vec();
    s.sort_by(f64::total_cmp);
    let mid = s.len() / 2;
    if s.len() % 2 == 1 {
        s[mid]
    } else {
        0.5 * (s[mid - 1] + s[mid])
    }
}

fn percentile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut s = values.to_vec();
    s.sort_by(f64::total_cmp);
    let idx = ((p / 100.0) * (s.len() - 1) as f64).clamp(0.0, (s.len() - 1) as f64);
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    s[lo] + (s[hi] - s[lo]) * (idx - lo as f64)
}

fn var_tokens(eff_ref: f64) -> (String, String) {
    if eff_ref.abs() <= 1e-12 {
        ("t".into(), "t".into())
    } else {
        let sign = if eff_ref >= 0.0 { "-" } else { "+" };
        (
            format!("(t {sign} {:.4})", eff_ref.abs()),
            format!("(t {sign} {})", fmt_c(eff_ref.abs())),
        )
    }
}

fn lin_sine_at_freq(u: &[f64], y: &[f64], freq_hz: f64) -> (f64, f64, f64, f64) {
    let w = 2.0 * PI * freq_hz;
    let s_col: Vec<f64> = u.iter().map(|&t| (w * t).sin()).collect();
    let c_col: Vec<f64> = u.iter().map(|&t| (w * t).cos()).collect();
    let ones = vec![1.0; u.len()];
    let Some(beta) = lstsq(&[s_col, c_col, ones], y) else {
        return (1.0, 0.0, median(y), f64::INFINITY);
    };
    let amp = beta[0].hypot(beta[1]);
    let phi = beta[1].atan2(beta[0]);
    let dc = beta[2];
    let err: f64 = u
        .iter()
        .zip(y)
        .map(|(&t, &yv)| {
            let d = yv - (amp * (w * t + phi).sin() + dc);
            d * d
        })
        .sum();
    (amp, phi, dc, err)
}

fn lin_dsine(u: &[f64], y: &[f64], b_val: f64, f_val: f64) -> (f64, f64, f64, f64) {
    let w = 2.0 * PI * f_val;
    let s_col: Vec<f64> = u
        .iter()
        .map(|&t| (b_val * t).clamp(-40.0, 40.0).exp() * (w * t).sin())
        .collect();
    let c_col: Vec<f64> = u
        .iter()
        .map(|&t| (b_val * t).clamp(-40.0, 40.0).exp() * (w * t).cos())
        .collect();
    let ones = vec![1.0; u.len()];
    let Some(beta) = lstsq(&[s_col, c_col, ones], y) else {
        return (1.0, 0.0, median(y), f64::INFINITY);
    };
    let amp = beta[0].hypot(beta[1]);
    let phi = beta[1].atan2(beta[0]);
    let dc = beta[2];
    let err: f64 = u
        .iter()
        .zip(y)
        .map(|(&t, &yv)| {
            let yh = amp * (b_val * t).clamp(-40.0, 40.0).exp() * (w * t + phi).sin() + dc;
            let d = yv - yh;
            d * d
        })
        .sum();
    (amp, phi, dc, err)
}

pub fn fit_xy(ts: &[f64], ys: &[f64], req: &Value) -> Value {
    let method = req["method"].as_str().unwrap_or("linear");
    let mut pairs: Vec<(f64, f64)> = ts
        .iter()
        .zip(ys)
        .filter(|(t, y)| t.is_finite() && y.is_finite())
        .map(|(&t, &y)| (t, y))
        .collect();
    if pairs.len() < 2 {
        return json!({"ok": false, "error": "区间内有效采样点不足（至少需要 2 个点）"});
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let t_arr: Vec<f64> = pairs.iter().map(|p| p.0).collect();
    let y_arr: Vec<f64> = pairs.iter().map(|p| p.1).collect();
    let mut n_pts = t_arr.len();
    let t_min = t_arr[0];
    let t_max = t_arr[n_pts - 1];
    let span = t_max - t_min;
    if span <= 1e-12 {
        return json!({"ok": false, "error": "区间时间跨度过窄（需 Δt > 0）"});
    }

    let time_base = req["time_base"].as_str().unwrap_or("relative");
    let t_ref = if time_base == "absolute" {
        0.0
    } else {
        req["t0"].as_f64().filter(|v| v.is_finite()).unwrap_or(t_min)
    };
    let method_label = match method {
        "linear" => "线性拟合",
        "poly" => "多项式拟合",
        "sine" => "正弦波拟合",
        "damped_sine" => "阻尼正弦拟合",
        "exp" => "指数拟合",
        "log" => "对数拟合",
        "power" => "幂函数拟合",
        "gaussian" => "高斯脉冲拟合",
        _ => return json!({"ok": false, "error": format!("未知拟合方式: {method}")}),
    };

    let grid_n = (n_pts * 2).clamp(160, 400);
    let t_grid: Vec<f64> = (0..grid_n)
        .map(|i| t_min + span * (i as f64) / (grid_n - 1) as f64)
        .collect();
    let mut note_parts: Vec<String> = Vec::new();
    let mut fit_params = Map::new();
    let mut eff_ref = t_ref;
    let (expr_math, expr_tau, code_expr): (String, String, String);
    let mut y_eval_actual = y_arr.clone();
    let y_pred: Vec<f64>;
    let y_grid: Vec<Option<f64>>;

    match method {
        "linear" | "poly" => {
            let deg = if method == "linear" {
                1
            } else {
                req["degree"].as_u64().unwrap_or(2).clamp(1, 10) as usize
            };
            if n_pts <= deg {
                return json!({"ok": false, "error": format!("{deg} 阶多项式拟合至少需要 {} 个点（当前 {n_pts} 个）", deg + 1)});
            }
            if time_base == "absolute"
                && (deg == 1 || (deg <= 4 && t_min.abs().max(t_max.abs()) <= 200.0))
            {
                eff_ref = 0.0;
            } else if time_base == "absolute" {
                eff_ref = t_min;
                note_parts.push(format!(
                    "高阶/大时刻全局拟合以 t₀={eff_ref:.4}s 中心化保证数值精度"
                ));
            }
            let x_fit: Vec<f64> = t_arr.iter().map(|&t| t - eff_ref).collect();
            let Some(coeffs) = polyfit_desc(&x_fit, &y_arr, deg) else {
                return json!({"ok": false, "error": "多项式求解病态，请降低阶数"});
            };
            y_pred = x_fit.iter().map(|&x| polyval_desc(&coeffs, x)).collect();
            y_grid = t_grid
                .iter()
                .map(|&t| Some(polyval_desc(&coeffs, t - eff_ref)))
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let (em, ec) = format_poly_expr(&coeffs, &vm, &vc);
            expr_tau = if eff_ref.abs() > 1e-12 {
                format_poly_expr(&coeffs, "τ", "tau").0
            } else {
                em.clone()
            };
            expr_math = em;
            code_expr = ec;
            for (i, &cv) in coeffs.iter().enumerate() {
                fit_params.insert(format!("c{}", deg - i), json!(cv));
            }
        }
        "sine" => {
            if n_pts < 4 {
                return json!({"ok": false, "error": "正弦波拟合至少需要 4 个采样点"});
            }
            let u: Vec<f64> = t_arr.iter().map(|&t| t - t_min).collect();
            let y_mean = y_arr.iter().sum::<f64>() / n_pts as f64;
            let f_user = req["freq_hz"].as_f64().unwrap_or(0.0);
            let fix_freq = req["fix_freq"].as_bool().unwrap_or(false);
            let f0 = if f_user > 0.0 {
                f_user
            } else {
                estimate_dominant_freq(&u, &y_arr, span, y_mean)
            };
            let (mut amp_v, mut phi_u, mut off_v, mut best_sse) = lin_sine_at_freq(&u, &y_arr, f0);
            let mut f_fit = f0;
            if !fix_freq {
                let dt_med = if n_pts >= 3 {
                    let diffs: Vec<f64> = u.windows(2).map(|w| w[1] - w[0]).collect();
                    median(&diffs)
                } else {
                    span / n_pts as f64
                };
                let f_nyq = 0.5 / dt_med.max(1e-6);
                let f_lo = (0.05 / span).max(1e-4);
                let f_hi = (f0 * 2.5 + 1.0).max((f_nyq * 1.15).min((f0 * 3.0).max(f0 + 25.0)));
                let cands = [
                    f0,
                    (f0 * 0.5).max(f_lo),
                    (0.65 / span).max(f_lo),
                    (1.2 / span).max(f_lo),
                ];
                for f_seed in cands {
                    if !(f_lo..=f_hi).contains(&f_seed) {
                        continue;
                    }
                    let (a_s, p_s, c_s, sse_s) = lin_sine_at_freq(&u, &y_arr, f_seed);
                    if sse_s < best_sse {
                        best_sse = sse_s;
                        amp_v = a_s;
                        f_fit = f_seed;
                        phi_u = p_s;
                        off_v = c_s;
                    }
                    let (popt, sse_cf) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s.max(1e-9), f_seed, p_s, c_s],
                        &[0.0, f_lo, -4.0 * PI, -1e12],
                        &[1e12, f_hi, 4.0 * PI, 1e12],
                        120,
                        |p, xs, out| {
                            let w = 2.0 * PI * p[1];
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (w * x + p[2]).sin() + p[3];
                            }
                        },
                    );
                    if sse_cf < best_sse {
                        best_sse = sse_cf;
                        amp_v = popt[0];
                        f_fit = popt[1];
                        phi_u = popt[2];
                        off_v = popt[3];
                    }
                }
            }
            let phi_ref = (phi_u + 2.0 * PI * f_fit * (eff_ref - t_min) + PI).rem_euclid(2.0 * PI)
                - PI;
            let omega = 2.0 * PI * f_fit;
            y_pred = t_arr
                .iter()
                .map(|&t| amp_v * (omega * (t - eff_ref) + phi_ref).sin() + off_v)
                .collect();
            y_grid = t_grid
                .iter()
                .map(|&t| Some(amp_v * (omega * (t - eff_ref) + phi_ref).sin() + off_v))
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let p_sign = if phi_ref >= 0.0 { "+" } else { "-" };
            let c_sign = if off_v >= 0.0 { "+" } else { "-" };
            expr_math = format!(
                "{}·sin(2π·{}·{vm} {p_sign} {}) {c_sign} {}",
                fmt_c(amp_v),
                fmt_c(f_fit),
                fmt_c(phi_ref.abs()),
                fmt_c(off_v.abs())
            );
            expr_tau = format!(
                "{}·sin(2π·{}·τ {p_sign} {}) {c_sign} {}",
                fmt_c(amp_v),
                fmt_c(f_fit),
                fmt_c(phi_ref.abs()),
                fmt_c(off_v.abs())
            );
            code_expr = format!(
                "{} * math.sin(2.0*math.pi*{}*{vc} {p_sign} {}) {c_sign} {}",
                fmt_c(amp_v),
                fmt_c(f_fit),
                fmt_c(phi_ref.abs()),
                fmt_c(off_v.abs())
            );
            fit_params.insert("A".into(), json!(amp_v));
            fit_params.insert("f (Hz)".into(), json!(f_fit));
            fit_params.insert("φ (rad)".into(), json!(phi_ref));
            fit_params.insert("C".into(), json!(off_v));
            if f_fit > 1e-9 {
                note_parts.push(format!("周期 T = {} s", fmt_c(1.0 / f_fit)));
            }
        }
        "damped_sine" => {
            if n_pts < 5 {
                return json!({"ok": false, "error": "阻尼正弦拟合至少需要 5 个采样点"});
            }
            let u: Vec<f64> = t_arr.iter().map(|&t| t - t_min).collect();
            let tail_n = (n_pts / 6).max(2);
            let c_tail0 = median(&y_arr[n_pts - tail_n..]);
            let f_user = req["freq_hz"].as_f64().unwrap_or(0.0);
            let fix_freq = req["fix_freq"].as_bool().unwrap_or(false);
            let b_user = req["b_init"].as_f64().unwrap_or(0.0);
            let f0 = if f_user > 0.0 {
                f_user
            } else {
                estimate_dominant_freq(&u, &y_arr, span, c_tail0).max(0.1 / span)
            };
            let b_max = (30.0 / span).min(60.0);
            let b_seeds: Vec<f64> = if b_user.abs() > 1e-9 {
                vec![b_user]
            } else {
                vec![-2.5 / span, -0.8 / span, -6.0 / span, 0.0]
            };
            let mut seeds = Vec::new();
            for bs in b_seeds {
                let bs_c = bs.clamp(-b_max, b_max);
                for fs in [f0, (f0 * 0.7).max(0.05 / span), f0 * 1.3] {
                    let (a_s, p_s, c_s, sse_s) = lin_dsine(&u, &y_arr, bs_c, fs);
                    seeds.push((sse_s, a_s, bs_c, fs, p_s, c_s));
                }
            }
            seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut best_sse, mut a_u, mut b_v, mut f_fit, mut phi_u, mut off_v) = seeds[0];
            let dt_med = if n_pts >= 3 {
                let diffs: Vec<f64> = u.windows(2).map(|w| w[1] - w[0]).collect();
                median(&diffs)
            } else {
                span / n_pts as f64
            };
            let f_nyq = 0.5 / dt_med.max(1e-6);
            let f_lo = (0.05 / span).max(1e-4);
            let f_hi = (f0 * 2.5 + 1.0).max((f_nyq * 1.15).min((f0 * 3.0).max(f0 + 25.0)));
            if !fix_freq && (!f_hi.is_finite() || f_lo > f_hi) {
                return json!({"ok":false,"error":"拟合频率与采样区间不匹配，请延长区间或调整初始频率"});
            }
            for &(_, a_s, b_s, f_s, p_s, c_s) in seeds.iter().take(3) {
                if fix_freq {
                    let (popt, sse_c) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s.max(1e-9), b_s, p_s, c_s],
                        &[0.0, -b_max, -4.0 * PI, -1e12],
                        &[1e12, b_max, 4.0 * PI, 1e12],
                        140,
                        |p, xs, out| {
                            let w = 2.0 * PI * f0;
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (p[1] * x).clamp(-40.0, 40.0).exp() * (w * x + p[2]).sin()
                                    + p[3];
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        a_u = popt[0];
                        b_v = popt[1];
                        f_fit = f0;
                        phi_u = popt[2];
                        off_v = popt[3];
                    }
                } else {
                    let (popt, sse_c) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s.max(1e-9), b_s, f_s.clamp(f_lo, f_hi), p_s, c_s],
                        &[0.0, -b_max, f_lo, -4.0 * PI, -1e12],
                        &[1e12, b_max, f_hi, 4.0 * PI, 1e12],
                        150,
                        |p, xs, out| {
                            let w = 2.0 * PI * p[2];
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (p[1] * x).clamp(-40.0, 40.0).exp() * (w * x + p[3]).sin()
                                    + p[4];
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        a_u = popt[0];
                        b_v = popt[1];
                        f_fit = popt[2];
                        phi_u = popt[3];
                        off_v = popt[4];
                    }
                }
            }
            eff_ref = if time_base == "absolute" && t_min.abs() <= 20.0 {
                0.0
            } else if time_base == "absolute" {
                t_min
            } else {
                t_ref
            };
            let shift_arg = b_v * (eff_ref - t_min);
            let (a_ref, mut phi_ref) = if shift_arg.abs() > 35.0 {
                eff_ref = t_min;
                (a_u, phi_u)
            } else {
                (a_u * shift_arg.exp(), phi_u + 2.0 * PI * f_fit * (eff_ref - t_min))
            };
            phi_ref = (phi_ref + PI).rem_euclid(2.0 * PI) - PI;
            let omega = 2.0 * PI * f_fit;
            y_pred = t_arr
                .iter()
                .map(|&t| {
                    let d = t - eff_ref;
                    a_ref * (b_v * d).clamp(-40.0, 40.0).exp() * (omega * d + phi_ref).sin() + off_v
                })
                .collect();
            y_grid = t_grid
                .iter()
                .map(|&t| {
                    let d = t - eff_ref;
                    Some(
                        a_ref * (b_v * d).clamp(-40.0, 40.0).exp() * (omega * d + phi_ref).sin()
                            + off_v,
                    )
                })
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let p_sign = if phi_ref >= 0.0 { "+" } else { "-" };
            let c_tail = signed_term(off_v, "", false);
            expr_math = format!(
                "{}·exp({}·{vm})·sin(2π·{}·{vm} {p_sign} {}){c_tail}",
                fmt_c(a_ref),
                fmt_c(b_v),
                fmt_c(f_fit),
                fmt_c(phi_ref.abs())
            );
            expr_tau = format!(
                "{}·exp({}·τ)·sin(2π·{}·τ {p_sign} {}){c_tail}",
                fmt_c(a_ref),
                fmt_c(b_v),
                fmt_c(f_fit),
                fmt_c(phi_ref.abs())
            );
            code_expr = format!(
                "{} * math.exp({}*{vc}) * math.sin(2.0*math.pi*{}*{vc} {p_sign} {}){c_tail}",
                fmt_c(a_ref),
                fmt_c(b_v),
                fmt_c(f_fit),
                fmt_c(phi_ref.abs())
            );
            fit_params.insert("A".into(), json!(a_ref));
            fit_params.insert("b".into(), json!(b_v));
            fit_params.insert("f (Hz)".into(), json!(f_fit));
            fit_params.insert("φ (rad)".into(), json!(phi_ref));
            fit_params.insert("C".into(), json!(off_v));
            if f_fit > 1e-9 {
                note_parts.push(format!("周期 T = {} s", fmt_c(1.0 / f_fit)));
            }
            if b_v < -1e-9 {
                note_parts.push(format!("衰减时间常数 τ_rc = {} s", fmt_c(-1.0 / b_v)));
            }
        }
        "exp" => {
            if n_pts < 3 {
                return json!({"ok": false, "error": "指数拟合至少需要 3 个采样点"});
            }
            let with_offset = req["with_offset"].as_bool().unwrap_or(true);
            let b_user = req["b_init"].as_f64().unwrap_or(0.0);
            eff_ref = if time_base == "absolute" && t_min.abs() <= 20.0 {
                0.0
            } else if time_base == "absolute" {
                t_min
            } else {
                t_ref
            };
            if time_base == "absolute" && eff_ref != 0.0 {
                note_parts.push(format!("指数项采用平移坐标 (t - {eff_ref:.4}) 避免数值溢出"));
            }
            let u: Vec<f64> = t_arr.iter().map(|&t| t - t_min).collect();
            let b_max = (35.0 / span).min(50.0);
            let b0 = if b_user.abs() > 1e-9 {
                b_user.clamp(-b_max, b_max)
            } else {
                (-1.0 / (span * 0.5).max(1e-4)).clamp(-b_max, b_max)
            };
            let b_cands = [b0, -5.0 / span, -2.0 / span, -0.5 / span, 0.5 / span, 2.0 / span];
            let (a_u, b_v, c_v) = if with_offset {
                let mut seeds = Vec::new();
                let ones = vec![1.0; n_pts];
                for bs in b_cands {
                    let b_cl = bs.clamp(-b_max, b_max);
                    let eb: Vec<f64> = u.iter().map(|&x| (b_cl * x).clamp(-50.0, 50.0).exp()).collect();
                    if let Some(beta) = lstsq(&[eb.clone(), ones.clone()], &y_arr) {
                        let err: f64 = eb
                            .iter()
                            .zip(&y_arr)
                            .map(|(&e, &y)| (y - (beta[0] * e + beta[1])).powi(2))
                            .sum();
                        seeds.push((err, beta[0], b_cl, beta[1]));
                    }
                }
                seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (mut best_sse, mut ba, mut bb, mut bc) = seeds
                    .first()
                    .copied()
                    .unwrap_or((f64::INFINITY, 1.0, b0, y_arr[n_pts - 1]));
                for &(_, a_s, b_s, c_s) in seeds.iter().take(4) {
                    let (popt, sse_c) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s, b_s, c_s],
                        &[-1e12, -b_max, -1e12],
                        &[1e12, b_max, 1e12],
                        140,
                        |p, xs, out| {
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (p[1] * x).clamp(-50.0, 50.0).exp() + p[2];
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        ba = popt[0];
                        bb = popt[1];
                        bc = popt[2];
                    }
                }
                (ba, bb, bc)
            } else {
                let a0 = if y_arr[0].abs() > 1e-9 { y_arr[0] } else { 1.0 };
                let mut best_sse = f64::INFINITY;
                let (mut ba, mut bb) = (a0, b0);
                for bs in b_cands {
                    let b_s = bs.clamp(-b_max, b_max);
                    let eb: Vec<f64> = u.iter().map(|&x| (b_s * x).clamp(-50.0, 50.0).exp()).collect();
                    let denom: f64 = eb.iter().map(|v| v * v).sum();
                    let a_s = if denom > 1e-24 {
                        eb.iter().zip(&y_arr).map(|(e, y)| e * y).sum::<f64>() / denom
                    } else {
                        a0
                    };
                    let (popt, sse_c) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s, b_s],
                        &[-1e12, -b_max],
                        &[1e12, b_max],
                        140,
                        |p, xs, out| {
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (p[1] * x).clamp(-50.0, 50.0).exp();
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        ba = popt[0];
                        bb = popt[1];
                    }
                }
                (ba, bb, 0.0)
            };
            let shift_arg = b_v * (eff_ref - t_min);
            let a_ref = if shift_arg.abs() > 35.0 {
                eff_ref = t_min;
                a_u
            } else {
                a_u * shift_arg.exp()
            };
            y_pred = t_arr
                .iter()
                .map(|&t| a_ref * (b_v * (t - eff_ref)).clamp(-50.0, 50.0).exp() + c_v)
                .collect();
            y_grid = t_grid
                .iter()
                .map(|&t| Some(a_ref * (b_v * (t - eff_ref)).clamp(-50.0, 50.0).exp() + c_v))
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let off_tail = if with_offset {
                signed_term(c_v, "", false)
            } else {
                String::new()
            };
            expr_math = format!("{}·exp({}·{vm}){off_tail}", fmt_c(a_ref), fmt_c(b_v));
            expr_tau = format!("{}·exp({}·τ){off_tail}", fmt_c(a_ref), fmt_c(b_v));
            code_expr = format!("{} * math.exp({}*{vc}){off_tail}", fmt_c(a_ref), fmt_c(b_v));
            fit_params.insert("a".into(), json!(a_ref));
            fit_params.insert("b".into(), json!(b_v));
            if with_offset {
                fit_params.insert("c".into(), json!(c_v));
            }
            if b_v < -1e-9 {
                note_parts.push(format!("衰减时间常数 τ_rc = {} s", fmt_c(-1.0 / b_v)));
            }
        }
        "log" => {
            let x_shift = req["x_shift"].as_f64().unwrap_or(1.0);
            let mut lx = Vec::new();
            let mut yv = Vec::new();
            for (&t, &y) in t_arr.iter().zip(&y_arr) {
                let x = t - eff_ref + x_shift;
                if x > 1e-12 {
                    lx.push(x.ln());
                    yv.push(y);
                }
            }
            if lx.len() < 2 {
                return json!({"ok": false, "error": "区间内 ln(τ + s) 自变量需大于 0，请增大正向偏移量 s"});
            }
            let Some(coeffs) = polyfit_desc(&lx, &yv, 1) else {
                return json!({"ok": false, "error": "对数拟合求解失败"});
            };
            let (a_v, b_v) = (coeffs[0], coeffs[1]);
            y_pred = lx.iter().map(|&x| a_v * x + b_v).collect();
            y_eval_actual = yv;
            n_pts = y_eval_actual.len();
            y_grid = t_grid
                .iter()
                .map(|&t| {
                    let x = t - eff_ref + x_shift;
                    (x > 1e-12).then(|| a_v * x.ln() + b_v)
                })
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let s_sign = if x_shift >= 0.0 { "+" } else { "-" };
            let b_tail = signed_term(b_v, "", false);
            expr_math = format!(
                "{}·ln({vm} {s_sign} {}){b_tail}",
                fmt_c(a_v),
                fmt_c(x_shift.abs())
            );
            expr_tau = format!(
                "{}·ln(τ {s_sign} {}){b_tail}",
                fmt_c(a_v),
                fmt_c(x_shift.abs())
            );
            code_expr = format!(
                "{} * math.log({vc} {s_sign} {}){b_tail}",
                fmt_c(a_v),
                fmt_c(x_shift.abs())
            );
            fit_params.insert("a".into(), json!(a_v));
            fit_params.insert("b".into(), json!(b_v));
            fit_params.insert("shift".into(), json!(x_shift));
        }
        "power" => {
            if n_pts < 3 {
                return json!({"ok": false, "error": "幂函数拟合至少需要 3 个点"});
            }
            let with_offset = req["with_offset"].as_bool().unwrap_or(false);
            let x_shift = req["x_shift"].as_f64().unwrap_or(0.1).max(1e-6);
            let mut xv = Vec::new();
            let mut yv = Vec::new();
            for (&t, &y) in t_arr.iter().zip(&y_arr) {
                let x = t - eff_ref + x_shift;
                if x > 1e-12 {
                    xv.push(x);
                    yv.push(y);
                }
            }
            if xv.len() < 3 {
                return json!({"ok": false, "error": "幂函数底数 (τ + s) 需大于 0，请增大正向偏移量 s"});
            }
            let (a_v, b_v, c_v) = if with_offset {
                let mut seeds = Vec::new();
                let ones = vec![1.0; xv.len()];
                for bs in [-1.5, -0.7, 0.5, 1.5, 2.5] {
                    let xp: Vec<f64> = xv.iter().map(|&x| x.powf(bs)).collect();
                    if let Some(beta) = lstsq(&[xp.clone(), ones.clone()], &yv) {
                        let err: f64 = xp
                            .iter()
                            .zip(&yv)
                            .map(|(&p, &y)| (y - (beta[0] * p + beta[1])).powi(2))
                            .sum();
                        seeds.push((err, beta[0], bs, beta[1]));
                    }
                }
                seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (mut best_sse, mut ba, mut bb, mut bc) =
                    seeds.first().copied().unwrap_or((f64::INFINITY, 1.0, 1.0, 0.0));
                for &(_, a_s, b_s, c_s) in seeds.iter().take(4) {
                    let (popt, sse_c) = bounded_lm(
                        &xv,
                        &yv,
                        &[a_s, b_s, c_s],
                        &[-1e12, -15.0, -1e12],
                        &[1e12, 15.0, 1e12],
                        140,
                        |p, xs, out| {
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * x.powf(p[1]) + p[2];
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        ba = popt[0];
                        bb = popt[1];
                        bc = popt[2];
                    }
                }
                (ba, bb, bc)
            } else {
                let mut best_sse = f64::INFINITY;
                let (mut ba, mut bb) = (1.0, 1.0);
                for bs in [-1.0, 0.5, 1.0, 1.5, 2.0] {
                    let xp: Vec<f64> = xv.iter().map(|&x| x.powf(bs)).collect();
                    let denom: f64 = xp.iter().map(|v| v * v).sum();
                    let a_s = if denom > 1e-24 {
                        xp.iter().zip(&yv).map(|(p, y)| p * y).sum::<f64>() / denom
                    } else {
                        1.0
                    };
                    let (popt, sse_c) = bounded_lm(
                        &xv,
                        &yv,
                        &[a_s, bs],
                        &[-1e12, -15.0],
                        &[1e12, 15.0],
                        140,
                        |p, xs, out| {
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * x.powf(p[1]);
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        ba = popt[0];
                        bb = popt[1];
                    }
                }
                (ba, bb, 0.0)
            };
            y_pred = xv.iter().map(|&x| a_v * x.powf(b_v) + c_v).collect();
            y_eval_actual = yv;
            n_pts = y_eval_actual.len();
            y_grid = t_grid
                .iter()
                .map(|&t| {
                    let x = t - eff_ref + x_shift;
                    (x > 1e-12).then(|| a_v * x.powf(b_v) + c_v)
                })
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let c_tail = if with_offset {
                signed_term(c_v, "", false)
            } else {
                String::new()
            };
            expr_math = format!(
                "{}·({vm} + {})^({}){c_tail}",
                fmt_c(a_v),
                fmt_c(x_shift),
                fmt_c(b_v)
            );
            expr_tau = format!(
                "{}·(τ + {})^({}){c_tail}",
                fmt_c(a_v),
                fmt_c(x_shift),
                fmt_c(b_v)
            );
            code_expr = format!(
                "{} * (({vc} + {}) ** ({})){c_tail}",
                fmt_c(a_v),
                fmt_c(x_shift),
                fmt_c(b_v)
            );
            fit_params.insert("a".into(), json!(a_v));
            fit_params.insert("b".into(), json!(b_v));
            fit_params.insert("shift".into(), json!(x_shift));
            if with_offset {
                fit_params.insert("c".into(), json!(c_v));
            }
        }
        "gaussian" => {
            if n_pts < 4 {
                return json!({"ok": false, "error": "高斯脉冲拟合至少需要 4 个点"});
            }
            let with_offset = req["with_offset"].as_bool().unwrap_or(true);
            let mu_user = req["mu_init"].as_f64().unwrap_or(-1.0);
            let u: Vec<f64> = t_arr.iter().map(|&t| t - eff_ref).collect();
            let sig_min = (span * 1e-4).max(1e-6);
            let sig_max = (span * 50.0).max(1.0);
            let mu_lo = u[0] - span * 0.5;
            let mu_hi = u[n_pts - 1] + span * 0.5;

            let (k_max, _) = y_arr
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            let (k_min, _) = y_arr
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            let c_cands = if with_offset {
                vec![
                    percentile(&y_arr, 10.0),
                    percentile(&y_arr, 90.0),
                    median(&y_arr),
                ]
            } else {
                vec![0.0]
            };
            let ones = vec![1.0; n_pts];
            let mut seeds = Vec::new();
            for cs in c_cands {
                for k_pk in [k_max, k_min] {
                    let mu_s = if mu_user < 0.0 {
                        u[k_pk]
                    } else {
                        mu_user.clamp(mu_lo, mu_hi)
                    };
                    for sig_s in [span * 0.08, span * 0.18, span * 0.35, span * 0.65] {
                        let s_cl = sig_s.clamp(sig_min, sig_max);
                        let g_fn: Vec<f64> = u
                            .iter()
                            .map(|&x| (-0.5 * ((x - mu_s) / s_cl).powi(2)).exp())
                            .collect();
                        if with_offset {
                            if let Some(beta) = lstsq(&[g_fn.clone(), ones.clone()], &y_arr) {
                                let err: f64 = g_fn
                                    .iter()
                                    .zip(&y_arr)
                                    .map(|(&g, &y)| (y - (beta[0] * g + beta[1])).powi(2))
                                    .sum();
                                seeds.push((err, beta[0], mu_s, s_cl, beta[1]));
                            }
                        } else {
                            let denom: f64 = g_fn.iter().map(|v| v * v).sum();
                            let a_l = if denom > 1e-24 {
                                g_fn.iter().zip(&y_arr).map(|(g, y)| g * y).sum::<f64>() / denom
                            } else {
                                y_arr[k_pk] - cs
                            };
                            let err: f64 = g_fn
                                .iter()
                                .zip(&y_arr)
                                .map(|(&g, &y)| (y - a_l * g).powi(2))
                                .sum();
                            seeds.push((err, a_l, mu_s, s_cl, 0.0));
                        }
                    }
                }
            }
            seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut best_sse, mut a_v, mut mu_v, mut sig_v, mut c_v) = seeds[0];
            for &(_, a_s, mu_s, sig_s, c_s) in seeds.iter().take(4) {
                if with_offset {
                    let (popt, sse_c) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s, mu_s, sig_s, c_s],
                        &[-1e12, mu_lo, sig_min, -1e12],
                        &[1e12, mu_hi, sig_max, 1e12],
                        150,
                        |p, xs, out| {
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (-0.5 * ((x - p[1]) / p[2]).powi(2)).exp() + p[3];
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        a_v = popt[0];
                        mu_v = popt[1];
                        sig_v = popt[2];
                        c_v = popt[3];
                    }
                } else {
                    let (popt, sse_c) = bounded_lm(
                        &u,
                        &y_arr,
                        &[a_s, mu_s, sig_s],
                        &[-1e12, mu_lo, sig_min],
                        &[1e12, mu_hi, sig_max],
                        150,
                        |p, xs, out| {
                            for (o, &x) in out.iter_mut().zip(xs) {
                                *o = p[0] * (-0.5 * ((x - p[1]) / p[2]).powi(2)).exp();
                            }
                        },
                    );
                    if sse_c < best_sse {
                        best_sse = sse_c;
                        a_v = popt[0];
                        mu_v = popt[1];
                        sig_v = popt[2];
                        c_v = 0.0;
                    }
                }
            }
            y_pred = u
                .iter()
                .map(|&x| a_v * (-0.5 * ((x - mu_v) / sig_v).powi(2)).exp() + c_v)
                .collect();
            y_grid = t_grid
                .iter()
                .map(|&t| {
                    let x = t - eff_ref;
                    Some(a_v * (-0.5 * ((x - mu_v) / sig_v).powi(2)).exp() + c_v)
                })
                .collect();
            let (vm, vc) = var_tokens(eff_ref);
            let mu_sign = if mu_v >= 0.0 { "-" } else { "+" };
            let c_tail = if with_offset {
                signed_term(c_v, "", false)
            } else {
                String::new()
            };
            expr_math = format!(
                "{}·exp(-({vm} {mu_sign} {})² / (2·{}²)){c_tail}",
                fmt_c(a_v),
                fmt_c(mu_v.abs()),
                fmt_c(sig_v)
            );
            expr_tau = format!(
                "{}·exp(-(τ {mu_sign} {})² / (2·{}²)){c_tail}",
                fmt_c(a_v),
                fmt_c(mu_v.abs()),
                fmt_c(sig_v)
            );
            code_expr = format!(
                "{} * math.exp(-(({vc} {mu_sign} {})**2) / (2.0*{}**2)){c_tail}",
                fmt_c(a_v),
                fmt_c(mu_v.abs()),
                fmt_c(sig_v)
            );
            fit_params.insert("A".into(), json!(a_v));
            fit_params.insert("μ".into(), json!(mu_v));
            fit_params.insert("σ".into(), json!(sig_v));
            if with_offset {
                fit_params.insert("C".into(), json!(c_v));
            }
            note_parts.push(format!("半高宽 FWHM = {} s", fmt_c(2.35482 * sig_v)));
        }
        _ => unreachable!(),
    }

    let y_mean = y_eval_actual.iter().sum::<f64>() / n_pts as f64;
    let ss_res = sse(&y_eval_actual, &y_pred);
    let ss_tot: f64 = y_eval_actual.iter().map(|&y| (y - y_mean).powi(2)).sum();
    let r2 = if ss_tot > 1e-24 {
        1.0 - ss_res / ss_tot
    } else if ss_res <= 1e-24 {
        1.0
    } else {
        0.0
    };
    let rmse = (ss_res / n_pts as f64).sqrt();
    let max_err = y_eval_actual
        .iter()
        .zip(&y_pred)
        .map(|(&a, &b)| (a - b).abs())
        .fold(0.0_f64, f64::max);

    json!({
        "ok": true,
        "method": method,
        "method_label": method_label,
        "n_points": n_pts,
        "t_min": t_min,
        "t_max": t_max,
        "t_ref": eff_ref,
        "expr_math": expr_math,
        "expr_tau": expr_tau,
        "code_expr": code_expr,
        "r2": r2,
        "rmse": rmse,
        "max_err": max_err,
        "params": fit_params,
        "note": note_parts.join("；"),
        "t_grid": t_grid,
        "y_grid": y_grid,
    })
}

impl Recording {
    pub fn fit_interval(&self, channel: usize, a: f64, b: f64, request: &str) -> String {
        let req: Value = match serde_json::from_str(request) {
            Ok(v) => v,
            Err(e) => return json!({"ok": false, "error": format!("无效请求: {e}")}).to_string(),
        };
        let Some(c) = self.channel(channel) else {
            return json!({"ok": false, "error": "通道不存在"}).to_string();
        };
        let ch_ts = c.times(&self.shared_t);
        if !a.is_finite() || !b.is_finite() || ch_ts.is_empty() {
            return json!({"ok": false, "error": "区间内无有效数据"}).to_string();
        }
        let scale = req["scale"]
            .as_f64()
            .filter(|v| v.is_finite() && *v != 0.0)
            .unwrap_or(1.0);
        let lo = a.min(b);
        let hi = a.max(b);
        let mut ts = Vec::new();
        let mut ys = Vec::new();
        let mut archived = false;
        for bin in c.archive.range(lo, hi) {
            let (t, v) = bin.last;
            if t >= lo && t <= hi && v.is_finite() {
                ts.push(t);
                ys.push(v * scale);
                archived = true;
            }
        }
        let begin = ch_ts.partition_point(|&t| t < lo);
        let end = ch_ts.partition_point(|&t| t <= hi);
        for (&t, &v) in ch_ts[begin..end].iter().zip(&c.y[begin..end]) {
            if v.is_finite() {
                ts.push(t);
                ys.push(v * scale);
            }
        }
        let mut out = fit_xy(&ts, &ys, &req);
        if out["ok"] == true {
            out["archived"] = json!(archived);
        }
        out.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_damped_fit_rejects_empty_frequency_range() {
        let result = fit_xy(
            &[0., 0.00025, 0.0005, 0.00075, 0.001],
            &[0., 1., 0., -1., 0.],
            &json!({"method":"damped_sine","freq_hz":1,"fix_freq":false}),
        );
        assert_eq!(result["ok"], false);
    }

    #[test]
    fn fits_all_eight_models_accurately() {
        let ts: Vec<f64> = (0..120).map(|i| 1.0 + i as f64 * 0.02).collect();

        // 1. linear: 2.5 * tau - 1.2
        let y_lin: Vec<f64> = ts.iter().map(|&t| 2.5 * (t - 1.0) - 1.2).collect();
        let r = fit_xy(&ts, &y_lin, &json!({"method": "linear"}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.999999);
        assert!((r["params"]["c1"].as_f64().unwrap() - 2.5).abs() < 1e-6);

        // 2. poly (degree 3)
        let y_poly: Vec<f64> = ts
            .iter()
            .map(|&t| {
                let u = t - 1.0;
                0.5 * u.powi(3) - 1.2 * u.powi(2) + 0.8 * u + 3.0
            })
            .collect();
        let r = fit_xy(&ts, &y_poly, &json!({"method": "poly", "degree": 3}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.999999);
        assert!((r["params"]["c3"].as_f64().unwrap() - 0.5).abs() < 1e-5);

        // 3. sine: 3.0 * sin(2*pi*1.5*u + 0.4) - 0.5
        let y_sin: Vec<f64> = ts
            .iter()
            .map(|&t| 3.0 * (2.0 * PI * 1.5 * (t - 1.0) + 0.4).sin() - 0.5)
            .collect();
        let r = fit_xy(&ts, &y_sin, &json!({"method": "sine"}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.9999, "sine r2={}", r["r2"]);
        assert!((r["params"]["f (Hz)"].as_f64().unwrap() - 1.5).abs() < 1e-3);

        // 4. damped_sine: 4.0 * exp(-0.8*u) * sin(2*pi*2.0*u + 0.2) + 1.0
        let y_dsin: Vec<f64> = ts
            .iter()
            .map(|&t| {
                let u = t - 1.0;
                4.0 * (-0.8 * u).exp() * (2.0 * PI * 2.0 * u + 0.2).sin() + 1.0
            })
            .collect();
        let r = fit_xy(&ts, &y_dsin, &json!({"method": "damped_sine"}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.999, "dsine r2={}", r["r2"]);
        assert!((r["params"]["b"].as_f64().unwrap() - (-0.8)).abs() < 0.05);

        // 5. exp: 5.0 * exp(-1.2*u) + 2.0
        let y_exp: Vec<f64> = ts
            .iter()
            .map(|&t| 5.0 * (-1.2 * (t - 1.0)).exp() + 2.0)
            .collect();
        let r = fit_xy(&ts, &y_exp, &json!({"method": "exp", "with_offset": true}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.9999);
        assert!((r["params"]["b"].as_f64().unwrap() - (-1.2)).abs() < 1e-3);

        // 6. log: 2.0 * ln(u + 1.0) - 0.5
        let y_log: Vec<f64> = ts
            .iter()
            .map(|&t| 2.0 * ((t - 1.0) + 1.0).ln() - 0.5)
            .collect();
        let r = fit_xy(&ts, &y_log, &json!({"method": "log", "x_shift": 1.0}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.999999);

        // 7. power: 1.5 * (u + 0.2)^1.8 + 0.3
        let y_pow: Vec<f64> = ts
            .iter()
            .map(|&t| 1.5 * ((t - 1.0) + 0.2).powf(1.8) + 0.3)
            .collect();
        let r = fit_xy(
            &ts,
            &y_pow,
            &json!({"method": "power", "x_shift": 0.2, "with_offset": true}),
        );
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.9999);

        // 8. gaussian: 6.0 * exp(-0.5 * ((u - 1.1) / 0.3)^2) + 0.5
        let y_gau: Vec<f64> = ts
            .iter()
            .map(|&t| {
                let u = t - 1.0;
                6.0 * (-0.5 * ((u - 1.1) / 0.3).powi(2)).exp() + 0.5
            })
            .collect();
        let r = fit_xy(&ts, &y_gau, &json!({"method": "gaussian", "with_offset": true}));
        assert_eq!(r["ok"], true);
        assert!(r["r2"].as_f64().unwrap() > 0.9999);
        assert!((r["params"]["μ"].as_f64().unwrap() - 1.1).abs() < 1e-3);
    }
}
