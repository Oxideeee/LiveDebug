//! Narrow local-only entry point. Construct a fresh validated signal instead of
//! forwarding arbitrary injector fields from the view.
use super::*;
pub(super) fn plan(q: &Value) -> Result<Value, String> {
    let num = |key: &str| q[key].as_f64().ok_or_else(|| format!("请填写 {key}"));
    let kind = q["kind"]
        .as_str()
        .filter(|k| matches!(*k, "chirp" | "sine" | "triangle" | "square" | "step"))
        .ok_or("请选择信号")?;
    let (amp, offset, rate, duration) = (
        num("amp")?,
        num("offset")?,
        num("rate_hz")?,
        num("duration_s")?,
    );
    let (lo, hi, safe) = (num("min")?, num("max")?, num("safe_value")?);
    let (f0, f1) = (num("f0_hz")?, num("f1_hz")?);
    if !(1.0..=1000.).contains(&rate)
        || !(0.1..=60.).contains(&duration)
        || duration * rate < 16.
        || amp <= 0.
        || lo >= hi
        || offset - amp < lo
        || offset + amp > hi
        || !(lo..=hi).contains(&safe)
    {
        return Err(
            "检查幅值、偏置、安全值、上下限、时长 0.1–60 秒与速率 1–1000 Hz，至少 16 点".into(),
        );
    }
    if kind != "step"
        && (f0 <= 0. || f0 >= rate / 2. || kind == "chirp" && (f1 <= 0. || f1 >= rate / 2.))
    {
        return Err("频率必须大于零并小于输出速率的一半".into());
    }
    let write = q["write"] == true;
    let target = q["target"].as_str().unwrap_or("");
    if write && (target.is_empty() || q["confirm"] != target || runtime::virtual_name(target)) {
        return Err("真机实验需手动输入目标名称确认".into());
    }
    Ok(
        json!({"id":"identify_excitation","kind":kind,"mode":if write{"write"}else{"shadow"},
        "target":if write{target}else{""},"virtual_name":"ai.identify.ref","rate_hz":rate,
        "min":lo,"max":hi,"safe_value":safe,"amp":amp,"offset":offset,"duration_s":duration,
        "freq_hz":f0,"f0_hz":f0,"f1_hz":f1,"t_step":duration/2.,"auto_plot":false}),
    )
}

#[test]
fn guards() {
    let mut q = json!({"amp":1,"offset":0,"min":-1,"max":1,"safe_value":0,"kind":"chirp","f0_hz":1,"f1_hz":100,"rate_hz":1000,"duration_s":3,"target":"u","outputs":["ignored"]});
    let p = plan(&q).unwrap();
    assert!(p["outputs"].is_null());
    assert_eq!(p["mode"], "shadow");
    q["write"] = json!(true);
    assert!(plan(&q).is_err());
    q["confirm"] = json!("u");
    assert_eq!(plan(&q).unwrap()["mode"], "write");
    for (k, v) in [
        ("min", 0),
        ("safe_value", 2),
        ("rate_hz", 200),
        ("duration_s", 100),
    ] {
        let mut bad = q.clone();
        bad[k] = json!(v);
        assert!(plan(&bad).is_err())
    }
}
