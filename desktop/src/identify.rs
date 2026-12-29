//! Shared, read-only identification jobs. The holdout never enters the optimizer.
mod dynamic;
mod script;
mod static_fit;
use serde_json::{json, Value};

fn names(q: &Value, key: &str) -> Result<Vec<String>, String> {
    if q[key].is_null() {
        return Ok(vec![]);
    }
    q[key]
        .as_array()
        .ok_or("角色必须是数组")?
        .iter()
        .map(|v| {
            v.as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| "请选择变量".into())
        })
        .collect()
}

pub fn datasets(q: &Value) -> Result<Value, String> {
    let sets = q["datasets"].as_array().ok_or("实验列表无效")?;
    if sets.len() > 1
        && !matches!(
            q["model"].as_str(),
            Some("linear" | "custom" | "trig" | "polynomial")
        )
    {
        return Err("动态模型需要单段连续实验，不能拼接状态".into());
    }
    if sets.len() > 1
        && (q["expr"].as_str().is_some_and(|s| {
            s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|v| v == "t")
        }) || q["condition"].as_str().is_some_and(|s| {
            s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|v| v == "t")
        }))
    {
        return Err("跨实验没有共同时间轴，请将时间作为单独输入".into());
    }
    let mut rows = vec![];
    let mut split = None;
    for set in sets {
        if set["validation"] == true {
            split.get_or_insert(rows.len());
        } else if split.is_some() {
            return Err("验证实验应排在所有训练实验之后".into());
        }
        let mut last = f64::NEG_INFINITY;
        for raw in set["rows"].as_array().ok_or("需要 rows")? {
            let mut row = raw
                .as_array()
                .ok_or("样本须为数组")?
                .iter()
                .map(|v| v.as_f64().ok_or("样本须为数字"))
                .collect::<Result<Vec<_>, _>>()?;
            if row.is_empty() || row[0] <= last {
                return Err("实验内时间必须严格递增".into());
            }
            last = row[0];
            if sets.len() > 1 {
                row[0] = rows.len() as f64;
            }
            rows.push(row);
        }
    }
    fit(q, rows, split)
}

fn metrics(points: &[[f64; 4]]) -> Value {
    let n = points.len() as f64;
    let mean = points.iter().map(|r| r[1]).sum::<f64>() / n;
    let total = points.iter().map(|r| (r[1] - mean).powi(2)).sum::<f64>();
    let rss = points.iter().map(|r| r[3] * r[3]).sum::<f64>();
    let varying = points.windows(2).any(|p| p[0][1] != p[1][1]);
    let ratio = (varying && total > 0.).then(|| rss / total);
    json!({"count":points.len(),"rmse":(rss/n).sqrt(),"mae":points.iter().map(|r|r[3].abs()).sum::<f64>()/n,
        "bias":points.iter().map(|r|r[3]).sum::<f64>()/n,"peak":points.iter().map(|r|r[3].abs()).fold(0.,f64::max),
        "r2":ratio.map(|v|1.-v),"fit":ratio.map(|v|100.*(1.-v.sqrt()))})
}

pub fn fit(q: &Value, data: Vec<Vec<f64>>, split: Option<usize>) -> Result<Value, String> {
    let mut inputs = names(q, "inputs")?;
    inputs.extend(names(q, "states")?);
    inputs.extend(names(q, "disturbances")?);
    let outputs = names(q, "outputs")?;
    let n = inputs.len();
    let m = outputs.len();
    let has = |k: &str| q[k].as_str().is_some_and(|v| !v.is_empty());
    let width = 1 + n + m + usize::from(has("weight")) + usize::from(has("mask"));
    if !(1..=16).contains(&n)
        || !(1..=6).contains(&m)
        || data.len() > 524288
        || data
            .iter()
            .any(|r| r.len() != width || r.iter().any(|x| !x.is_finite()))
    {
        return Err("需要 1–16 路输入、1–6 路输出及列数一致的有限样本".into());
    }
    if inputs.iter().any(|x| outputs.contains(x)) {
        return Err("输出不能同时作为同帧输入，请检查变量角色".into());
    }
    let fraction = q["trainRatio"].as_f64().unwrap_or(0.8);
    if !(0.1..=0.95).contains(&fraction) {
        return Err("训练比例范围为 0.1–0.95".into());
    }
    let split = split.unwrap_or((data.len() as f64 * fraction) as usize);
    let model = q["model"].as_str().ok_or("请选择模型")?;
    let dynamic = matches!(model, "arx" | "grey" | "cpp" | "python");
    let stride = if q["stride"].is_null() {
        1
    } else {
        q["stride"].as_u64().ok_or("抽取步长应为整数")?
    };
    if !(1..=10000).contains(&stride) {
        return Err("抽取步长应为 1–10000".into());
    }
    let mut aliases: Vec<_> = (1..=n).map(|i| format!("x{i}")).collect();
    aliases.push("y".into());
    let condition = q["condition"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| crate::ai_engine::expr::parse_signal(s, &aliases))
        .transpose()?;
    let mut results = vec![];
    for (j, output) in outputs.iter().enumerate() {
        let mut rows = vec![];
        let mut train = 0;
        for (i, r) in data.iter().enumerate().step_by(stride as usize) {
            let weight = if has("weight") { r[n + m + 1] } else { 1. };
            if weight < 0. {
                return Err("样本权重不能为负".into());
            }
            if weight == 0. || (has("mask") && r[width - 1] <= 0.) {
                if dynamic {
                    return Err("动态模型需要连续数据，请选择完整区间".into());
                }
                continue;
            }
            let mut row = r[..=n].to_vec();
            row.extend([r[n + 1 + j], weight]);
            if let Some(expr) = &condition {
                if expr.eval(row[0], &row[1..=n + 1])? <= 0. {
                    if dynamic {
                        return Err("动态模型筛选后不连续，请缩短时间区间".into());
                    }
                    continue;
                }
            }
            rows.push(row);
            train += usize::from(i < split);
        }
        if train < 12 || rows.len() - train < 3 {
            return Err("筛选后至少需要 12 个训练点和 3 个验证点".into());
        }
        let mut res = match model {
            "arx" | "grey" => dynamic::fit(q, &rows, train)?,
            "cpp" | "python" => script::fit(q, &rows, train)?,
            "linear" | "polynomial" | "trig" | "custom" => static_fit::fit(q, &rows, train)?,
            _ => return Err("不支持的辨识模型".into()),
        };
        let p = res["predicted"].take();
        let pred = p
            .as_array()
            .filter(|v| v.len() == rows.len())
            .ok_or("预测长度异常")?;
        let points = rows
            .iter()
            .zip(pred)
            .map(|(r, v)| {
                let y = r[n + 1];
                let a = v.as_f64().ok_or("预测发散，请调整初值或模型")?;
                Ok([r[0], y, a, y - a])
            })
            .collect::<Result<Vec<_>, String>>()?;
        res.as_object_mut().unwrap().remove("predicted");
        res["output"] = json!(output);
        res["training"] = metrics(&points[..train]);
        res["validation"] = metrics(&points[train..]);
        res["validationStart"] = json!(points[train][0]);
        if res["validation"]["r2"].as_f64().is_none_or(|r| r < 0.) {
            res["warnings"]
                .as_array_mut()
                .unwrap()
                .push(json!("验证目标恒定或预测差于均值，请更换数据或模型"));
        }
        let mut settings = q.clone();
        for k in ["datasets", "indices", "display", "kind"] {
            settings.as_object_mut().unwrap().remove(k);
        }
        let mut manifest = res.clone();
        manifest.as_object_mut().unwrap().remove("files");
        manifest["settings"] = settings;
        res["files"]["model.json"] = json!(manifest.to_string());
        res["files"]["load_model.m"] =
            json!("model = jsondecode(fileread('model.json'));\ndisp(model.parameters);\n");
        if !dynamic && n == 1 {
            let mut lut: Vec<_> = rows
                .iter()
                .zip(&points)
                .map(|(r, p)| (r[1], p[2]))
                .collect();
            lut.sort_by(|a, b| a.0.total_cmp(&b.0));
            lut.dedup_by(|a, b| a.0 == b.0);
            let mut csv = String::from("x,predicted\n");
            for (x, y) in lut.iter().step_by(lut.len().div_ceil(4096)) {
                csv += &format!("{x},{y}\n");
            }
            res["files"]["samples.csv"] = json!(csv);
        }
        let step = points.len().div_ceil(3000);
        res["points"] = json!(points
            .iter()
            .enumerate()
            .filter(|(i, _)| i % step == 0 || *i == train || *i == points.len() - 1)
            .map(|(_, v)| v)
            .collect::<Vec<_>>());
        results.push(res)
    }
    Ok(json!({"ok":true,"inputs":inputs,"outputs":outputs,"models":results,"model":model}))
}

pub fn captures(q: &Value, dir: std::path::PathBuf) -> Result<Value, String> {
    let ids = names(q, "captureIds")?;
    if ids.is_empty() || ids.len() > 8 {
        return Err("请选择 1–8 个黑匣子实验".into());
    }
    let mut keys = vec![];
    for k in ["inputs", "states", "disturbances", "outputs"] {
        keys.extend(names(q, k)?);
    }
    for k in ["weight", "mask"] {
        if let Some(v) = q[k].as_str().filter(|s| !s.is_empty()) {
            keys.push(v.to_owned())
        }
    }
    let mut sets = vec![];
    let mut size = 0;
    for (j, id) in ids.iter().enumerate() {
        if id.is_empty()
            || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            || ids[..j].contains(id)
        {
            return Err("无效或重复的捕获编号".into());
        }
        let path = dir.join(format!("{id}.json"));
        let info = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        size += info.len();
        if size > 32 * 1024 * 1024 || !info.is_file() {
            return Err("捕获文件无效或总计超过 32 MiB".into());
        }
        let cap: Value = serde_json::from_reader(std::io::BufReader::new(
            std::fs::File::open(path).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
        if cap["gaps"].as_array().is_some_and(|v| !v.is_empty()) {
            return Err("记录包含采样缺口，请换一段连续实验".into());
        }
        let times = cap["times"].as_array().ok_or("缺少时间轴")?;
        let channels = cap["channels"].as_array().ok_or("缺少黑匣子变量")?;
        let mut cols = vec![times];
        for key in &keys {
            let c = channels
                .iter()
                .find(|c| c["name"] == *key)
                .ok_or_else(|| format!("黑匣子中没有 {key}"))?;
            if c["times"] != cap["times"] {
                return Err("黑匣子时间轴不一致".into());
            }
            cols.push(
                c["values"]
                    .as_array()
                    .filter(|v| v.len() == times.len())
                    .ok_or("变量长度不匹配")?,
            );
        }
        let rows: Vec<_> = (0..times.len())
            .map(|i| Value::Array(cols.iter().map(|c| c[i].clone()).collect()))
            .collect();
        sets.push(json!({"validation":j>0 && j+1==ids.len(),"rows":rows}));
    }
    let mut req = q.clone();
    req["datasets"] = Value::Array(sets);
    datasets(&req)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn constant_target_has_no_relative_score() {
        for residual in [0., 0.1] {
            let scores = metrics(&[[0., 0.1, 0., residual]; 3]);
            assert!(scores["r2"].is_null() && scores["fit"].is_null());
        }
    }

    #[test]
    fn holdout_and_roles() {
        let rows: Vec<_> = (0..100)
            .map(|i| {
                let x = i as f64;
                vec![
                    x,
                    x,
                    2. * x + 1. + if i >= 80 { 5. } else { 0. },
                    -x,
                    1.,
                    if i == 0 { 0. } else { 1. },
                ]
            })
            .collect();
        let q =
            json!({"inputs":["u"],"outputs":["a","b"],"model":"linear","mask":"ok","weight":"w"});
        let out = fit(&q, rows, None).unwrap();
        let a = &out["models"][0];
        assert_eq!(a["training"]["count"], 79);
        assert!((a["validation"]["rmse"].as_f64().unwrap() - 5.).abs() < 1e-5);
        assert!(out["models"][1]["validation"]["r2"].as_f64().unwrap() > 0.999);
    }
    #[test]
    fn blackbox_and_mask() {
        let dir = std::env::temp_dir().join(format!("ld-ident-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t: Vec<_> = (0..100).collect();
        let data = json!({"times":t,"channels":[{"times":t,"values":t,"name":"u"},{"times":t,"values":t,"name":"v"}]});
        std::fs::write(dir.join("123.json"), data.to_string()).unwrap();
        let mut q = json!({"inputs":["u"],"outputs":["v"],"model":"linear","captureIds":["123"],"condition":"abs(x1)>10 and y < 95"});
        let r = captures(&q, dir.clone()).unwrap();
        assert_eq!(r["models"][0]["training"]["count"], 69);
        assert_eq!(r["models"][0]["validation"]["count"], 15);
        q["captureIds"] = json!(["../123"]);
        assert!(captures(&q, dir.clone()).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn experiment_split() {
        let points: Vec<_> = (0..20).map(|i| [i, i, 2 * i]).collect();
        let mut q = json!({"inputs":["u"],"outputs":["y"],"model":"linear","datasets":[{"rows":points},{"rows":points,"validation":true}]});
        assert_eq!(
            datasets(&q).unwrap()["models"][0]["validation"]["count"],
            20
        );
        q["model"] = json!("arx");
        assert!(datasets(&q).is_err());
    }
}
