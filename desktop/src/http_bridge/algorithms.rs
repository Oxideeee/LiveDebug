//! Compilation and test vectors run on the bridge worker. Qt owns the current
//! document and accepts compiled artifacts only if the source is still current.
use super::{dispatch::Dispatcher, *};
use crate::algorithm::{compile, Machine};

pub(super) fn run(queue: &Dispatcher, command: &str, args: &Value) -> Result<Value, String> {
    let id = args["id"].as_str().ok_or("需要算法 id")?;
    let snapshot = queue.enqueue("_algorithm_source", &json!({"id":id}));
    if snapshot["ok"] != true {
        return Ok(snapshot);
    }
    let spec = &snapshot["spec"];
    if command == "ld_compile_algorithm" {
        static COMPILER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = COMPILER.try_lock().map_err(|_| "编译器忙")?;
        let wasm = compile(spec)?;
        return Ok(queue.enqueue(
            "_algorithm_compiled",
            &json!({"id":id,"spec":spec,"wasm":wasm}),
        ));
    }
    evaluate(spec, args, command == "ld_compare_algorithm")
}

fn evaluate(spec: &Value, args: &Value, compare: bool) -> Result<Value, String> {
    let samples = args["samples"]
        .as_array()
        .filter(|a| (1..=1024).contains(&a.len()))
        .ok_or("需要 1 到 1024 帧输入")?;
    let dt = args["dt"]
        .as_f64()
        .filter(|d| d.is_finite() && *d > 0.)
        .ok_or("dt 必须为正数（秒）")?;
    let width = spec["inputs"].as_array().ok_or("没有输入声明")?.len();
    let mut machine = Machine::new(spec)?;
    let mut result = Vec::new();
    let mut max_error = 0.0f64;
    let mut sum = 0.;
    let mut count = 0;
    if compare && args["reference"].as_array().map(Vec::len) != Some(samples.len()) {
        return Err("参考数据帧数不一致".into());
    }
    let start = std::time::Instant::now();
    for (i, row) in samples.iter().enumerate() {
        if start.elapsed() > Duration::from_secs(2) {
            return Err("测试超时".into());
        }
        let values = row
            .as_array()
            .filter(|a| a.len() == width)
            .ok_or("输入列数不一致")?
            .iter()
            .map(|x| x.as_f64().ok_or("输入必须是数值"))
            .collect::<Result<Vec<_>, _>>()?;
        let outputs = machine.step(i as f64 * dt, if i == 0 { 0. } else { dt }, &values)?;
        if outputs.iter().any(|v| !v.is_finite()) {
            return Err(format!("第 {} 帧有无效输出", i + 1));
        }
        if compare {
            let expected = args["reference"][i]
                .as_array()
                .filter(|v| v.len() == outputs.len())
                .ok_or("参考列数不一致")?;
            for (v, r) in outputs.iter().zip(expected) {
                let diff = v - r.as_f64().ok_or("参考值必须是数值")?;
                sum += diff * diff;
                max_error = max_error.max(diff.abs());
                count += 1;
            }
        }
        result.push(outputs);
    }
    let mut response = json!({"ok":true,"frames":samples.len(),"outputs":spec["outputs"],"values":result,"elapsed_us":start.elapsed().as_micros()});
    if compare {
        response["max_abs_error"] = json!(max_error);
        response["rmse"] = json!((sum / count as f64).sqrt());
    }
    Ok(response)
}
