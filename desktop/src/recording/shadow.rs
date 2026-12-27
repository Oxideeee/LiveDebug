use super::lab::Trace;
use serde_json::{json, Value};

pub(super) fn compare(a: &Trace, b: &Trace, timing: &Value) -> Result<Value, String> {
    if a.len() != b.len() || a.len() < 2 {
        return Err("影子输出与板端样本数不一致".into());
    }
    let mut points = Vec::new();
    let (mut abs, mut sq, mut bias, mut peak) = (0., 0., 0., 0_f64);
    let mut worst = 0;
    let stride = a.len().div_ceil(3000);
    let mut block = 0;
    for (i, (&(t, x), &(u, y))) in a.iter().zip(b).enumerate() {
        if t != u || !x.is_finite() || !y.is_finite() {
            return Err("需要同帧且有效的输出".into());
        }
        let e = y - x;
        abs += e.abs();
        sq += e * e;
        bias += e;
        if e.abs() > peak {
            peak = e.abs();
            worst = i;
        }
        if (b[block].1 - a[block].1).abs() < e.abs() {
            block = i;
        }
        if (i + 1) % stride == 0 || i + 1 == a.len() {
            points.push([
                a[block].0 - a[0].0,
                a[block].1,
                b[block].1,
                b[block].1 - a[block].1,
            ]);
            block = i + 1;
        }
    }
    if !sq.is_finite() {
        return Err("影子误差溢出".into());
    }
    let n = a.len() as f64;
    Ok(
        json!({"ok":true,"samples":a.len(),"start":a[0].0,"end":a[a.len()-1].0,"points":points,
 "metrics":{"mae":abs/n,"rmse":(sq/n).sqrt(),"bias":bias/n,"peak":peak,"worstTime":a[worst].0},"timing":timing}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_frames() {
        let a = vec![(1., 0.), (2., 3.)];
        let mut b = vec![(1., 1.), (2., 2.)];
        let r = compare(&a, &b, &Value::Null).unwrap();
        assert_eq!(r["metrics"]["rmse"], 1.);
        assert_eq!(r["metrics"]["bias"], 0.);
        b[1].0 += 0.01;
        assert!(compare(&a, &b, &Value::Null).is_err());
    }
}
