//! Safe shadow-only signal generator, LQR matrix controller, and MLP policy evaluator (#23).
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
            let s = (TAU * freq * t + phase).sin();
            offset + if s >= 0.0 { amp } else { -amp }
        }
        "triangle" => {
            let cyc = (freq * t + phase / TAU).rem_euclid(1.0);
            let tri = 4.0 * (cyc - 0.5).abs() - 1.0;
            offset + amp * tri
        }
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
            let u = t.clamp(0.0, dur);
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
    let k_mat = spec["K"]
        .as_array()
        .ok_or("LQR requires 2D matrix K")?;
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

fn eval_mlp(spec: &Value, input: &[f64]) -> Result<Vec<f64>, String> {
    let layers = spec["layers"]
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or("MLP requires non-empty layers array")?;
    let mut cur = input.to_vec();
    for (li, layer) in layers.iter().enumerate() {
        let weights = layer["w"].as_array().ok_or("MLP layer missing w")?;
        let biases = layer["b"].as_array().ok_or("MLP layer missing b")?;
        if weights.len() != biases.len() {
            return Err(format!("MLP layer {li} w/b length mismatch"));
        }
        let act = layer["act"].as_str().unwrap_or("linear");
        let mut next = Vec::with_capacity(weights.len());
        for (r, (w_row_v, b_v)) in weights.iter().zip(biases).enumerate() {
            let w_row = w_row_v.as_array().ok_or("MLP invalid weight row")?;
            if w_row.len() != cur.len() {
                return Err(format!(
                    "MLP layer {li} row {r} expected {} inputs, got {}",
                    w_row.len(),
                    cur.len()
                ));
            }
            let mut z = b_v.as_f64().ok_or("MLP non-numeric bias")?;
            for (wv, &xv) in w_row.iter().zip(&cur) {
                z += wv.as_f64().ok_or("MLP non-numeric weight")? * xv;
            }
            let y = match act {
                "relu" => z.max(0.0),
                "tanh" => z.tanh(),
                "sigmoid" => 1.0 / (1.0 + (-z).exp()),
                "linear" | "" => z,
                other => return Err(format!("unsupported activation: {other}")),
            };
            if !y.is_finite() {
                return Err("non-finite MLP output".into());
            }
            next.push(y);
        }
        cur = next;
    }
    let lo = spec["min"].as_f64();
    let hi = spec["max"].as_f64();
    for v in &mut cur {
        *v = clamp_opt(*v, lo, hi);
    }
    Ok(cur)
}

/// Evaluate a shadow-only signal generator, LQR gain, or MLP policy.
pub fn eval_shadow(args: &Value) -> Value {
    let mode = args["mode"].as_str().unwrap_or("signal");
    match mode {
        "signal" => {
            let t = args["t"].as_f64().unwrap_or(0.0);
            match eval_signal(args, t) {
                Ok(v) => json!({"ok": true, "shadow": true, "mode": "signal", "t": t, "output": [v]}),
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
        "mlp" => {
            let Some(input) = args["state"]
                .as_array()
                .and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>())
            else {
                return json!({"ok": false, "error": "MLP requires numeric state array"});
            };
            match eval_mlp(args, &input) {
                Ok(u) => json!({"ok": true, "shadow": true, "mode": "mlp", "output": u}),
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        _ => json!({"ok": false, "error": format!("unsupported shadow mode: {mode}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_signals_lqr_and_mlp_with_hard_clamps() {
        let s = eval_shadow(&json!({"mode": "signal", "kind": "sine", "amp": 10.0, "freq_hz": 1.0, "t": 0.25, "min": -5.0, "max": 5.0}));
        assert_eq!(s["ok"], true);
        assert_eq!(s["output"][0], 5.0);

        let st = eval_shadow(&json!({"mode": "signal", "kind": "step", "t_step": 1.0, "low": 0.0, "high": 3.0, "t": 1.5}));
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
