//! Groups are authorized locally in QML. Only resolved scalar watch descriptors
//! cross this boundary. Never wait for a probe transaction on the Qt thread.
use super::{encode_scalar_write, Recording};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};

#[derive(Default)]
pub(super) struct Session {
    last: HashMap<u32, Instant>,
    pending: Option<(u64, Arc<AtomicBool>, mpsc::Receiver<Value>)>,
}
impl Session {
    pub(super) fn cancel(&mut self) {
        if let Some((_, flag, _)) = &self.pending {
            flag.store(true, Ordering::Release)
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel()
    }
}

fn decode(dtype: &str, b: &[u8]) -> Result<f64, String> {
    macro_rules! read {
        ($t:ty) => {
            <$t>::from_le_bytes(b.try_into().map_err(|_| "读回宽度错误")?) as f64
        };
    }
    let v = match dtype {
        "u8" => read!(u8),
        "i8" => read!(i8),
        "u16" => read!(u16),
        "i16" => read!(i16),
        "u32" => read!(u32),
        "i32" => read!(i32),
        "f32" => read!(f32),
        "f64" => read!(f64),
        _ => return Err("不支持的标量类型".into()),
    };
    v.is_finite().then_some(v).ok_or("读回值无效".into())
}

struct Change {
    name: String,
    addr: u32,
    dtype: String,
    bytes: Vec<u8>,
    max_delta: f64,
    hz: f64,
}
fn prepare(r: &Value, rollback: bool) -> Result<Change, String> {
    let num = |key: &str| r[key].as_f64().ok_or_else(|| format!("无效数值 {key}"));
    let name = r["name"].as_str().ok_or("缺少名称")?.to_owned();
    let addr = r["addr"]
        .as_u64()
        .and_then(|a| u32::try_from(a).ok())
        .ok_or("无效地址")?;
    let dtype = r["dtype"].as_str().ok_or("类型缺失")?.to_owned();
    let (v, lo, hi, step, max_delta, hz) = (
        num("value")?,
        num("min")?,
        num("max")?,
        num("step")?,
        num("delta")?,
        num("hz")?,
    );
    let k = (v - lo) / step;
    if !(lo < hi && v >= lo && v <= hi && step > 0. && max_delta > 0. && hz > 0. && hz <= 1000.)
        || (!rollback && (!k.is_finite() || (k - k.round()).abs() > 1e-6))
    {
        return Err(format!("{name} 超出范围、步进或频率限制"));
    }
    let bytes = encode_scalar_write(&dtype, &v.to_string())?;
    let actual = decode(&dtype, &bytes)?;
    if actual < lo
        || actual > hi
        || r["size"].as_u64() != Some(bytes.len() as u64)
        || !matches!(addr,0x1000_0000..=0x1003_ffff|0x2000_0000..=0x240f_ffff|0x3000_0000..=0x3803_ffff)
        || !addr.is_multiple_of(bytes.len() as u32)
    {
        return Err(format!("{name} 非对齐 RAM 标量、宽度或精度越界"));
    }
    Ok(Change {
        name,
        addr,
        dtype,
        bytes,
        max_delta,
        hz,
    })
}
fn execute(
    changes: Vec<Change>,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
    mut write: impl FnMut(u32, Vec<u8>) -> Result<(), String>,
) -> Value {
    let mut items = vec![];
    for c in changes {
        let mut item = json!({"name":c.name,"confirmed":false});
        let mut run = || -> Result<(), String> {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            let old = decode(&c.dtype, &read(c.addr, c.bytes.len())?)?;
            let new = decode(&c.dtype, &c.bytes)?;
            item["requested"] = json!(new);
            item["addr"] = json!(c.addr);
            if (new - old).abs() > c.max_delta {
                return Err("超过单次变化限制".into());
            }
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            write(c.addr, c.bytes.clone())?;
            // A rejected request must not replace the last rollback point.
            item["previous"] = json!(old);
            item["written"] = json!(true);
            let back = read(c.addr, c.bytes.len())?;
            item["actual"] = json!(decode(&c.dtype, &back)?);
            if back != c.bytes {
                return Err("读回不一致".into());
            }
            item["confirmed"] = json!(true);
            Ok(())
        };
        if let Err(e) = run() {
            item["error"] = json!(e)
        }
        items.push(item)
    }
    json!({"ok":items.iter().all(|x|x["confirmed"]==true),"items":items})
}

impl Recording {
    pub(crate) fn cancel_tuning(&mut self) {
        self.tuning.cancel();
    }
    pub fn tune(&mut self, request: &str) -> String {
        let reply = self
            .tuning_request(request)
            .unwrap_or_else(|e| json!({"ok":false,"error":e}));
        if reply["ok"] == false || request.contains("\"action\":\"cancel\"") {
            let q: Value = serde_json::from_str(request).unwrap_or_default();
            crate::audit::record(
                q["actor"].as_str().unwrap_or("桌面"),
                "调参请求",
                json!({"request":q,"ok":reply["ok"],"error":reply["error"]}),
            );
        }
        reply.to_string()
    }
    fn tuning_request(&mut self, request: &str) -> Result<Value, String> {
        let q: Value = serde_json::from_str(request).map_err(|_| "请求无效")?;
        let group = q["group"].as_u64().ok_or("需要胶囊编号")?;
        if q["action"] == "cancel" {
            if self.tuning.pending.as_ref().is_some_and(|p| p.0 == group) {
                self.tuning.cancel()
            }
            return Ok(json!({"ok":true}));
        }
        if let Some((owner, _, rx)) = &self.tuning.pending {
            if q["action"] != "poll" || group != *owner {
                return Err("等待上一笔读回".into());
            }
            let result = match rx.try_recv() {
                Ok(v) => Ok(v),
                Err(mpsc::TryRecvError::Empty) => return Ok(json!({"ok":true,"pending":true})),
                Err(_) => Err("读回中断".into()),
            };
            self.tuning.pending = None;
            return result;
        }
        let port = self.ai_port().ok_or("需要连接硬件")?;
        let rows = q["rows"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 64)
            .ok_or("需要 1 至 64 个参数")?;
        let mut changes: Vec<Change> = vec![];
        for row in rows {
            let c = prepare(row, q["rollback"] == true)?;
            if self.probe_index(&c.name).is_none()
                || changes.iter().any(|v| {
                    v.addr < c.addr + c.bytes.len() as u32 && c.addr < v.addr + v.bytes.len() as u32
                })
            {
                return Err("参数未采样或地址重叠".into());
            }
            if self
                .tuning
                .last
                .get(&c.addr)
                .is_some_and(|t| t.elapsed().as_secs_f64() < 1. / c.hz)
            {
                return Err("写入过快".into());
            }
            changes.push(c)
        }
        for c in &changes {
            self.tuning.last.insert(c.addr, Instant::now());
        }
        let (tx, rx) = mpsc::channel();
        let flag = Arc::new(AtomicBool::new(false));
        let cancel = flag.clone();
        std::thread::Builder::new()
            .name("tuning".into())
            .spawn(move || {
                let result = execute(
                    changes,
                    &cancel,
                    |a, n| port.read_mem(a, n),
                    |a, v| port.write_mem(a, v),
                );
                crate::audit::record(q["actor"].as_str().unwrap_or("桌面"), if q["rollback"] == true {"回滚"} else {"调参"}, json!({"group":group,"scope":q["rows"],"ok":result["ok"],"items":result["items"]}));
                let _ = tx.send(result);
            })
            .map_err(|e| e.to_string())?;
        self.tuning.pending = Some((group, flag, rx));
        Ok(json!({"ok":true,"pending":true}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> Value {
        json!({"name":"kp","dtype":"f32","size":4,"addr":536870912,"min":0,"max":10,"step":0.5,"delta":2,"hz":5,"value":2})
    }
    #[test]
    fn bounds_and_width() {
        let mut allowed = row();
        allowed["hz"] = json!(1000);
        assert_eq!(prepare(&allowed, false).unwrap().hz, 1000.);
        for (key, v) in [
            ("addr", 1.),
            ("size", 2.),
            ("value", 2.25),
            ("hz", 1001.),
            ("hz", 0.),
            ("value", 11.),
        ] {
            let mut r = row();
            r[key] = json!(v);
            assert!(prepare(&r, false).is_err())
        }
    }
    #[test]
    fn mismatch_delta_and_cancel_are_unconfirmed() {
        let flag = AtomicBool::new(false);
        let writes = std::cell::Cell::new(0);
        let run = |v: f32| {
            execute(
                vec![prepare(&row(), false).unwrap()],
                &flag,
                |_, _| Ok(v.to_le_bytes().to_vec()),
                |_, _| {
                    writes.set(writes.get() + 1);
                    Ok(())
                },
            )
        };
        assert_eq!(run(1.)["items"][0]["error"], "读回不一致");
        let denied = run(6.);
        assert_eq!(denied["items"][0]["error"], "超过单次变化限制");
        assert!(denied["items"][0]["previous"].is_null());
        flag.store(true, Ordering::Release);
        assert_eq!(run(1.)["items"][0]["error"], "已取消");
        assert_eq!(writes.get(), 1);
    }

    #[test]
    fn partial_and_rollback() {
        let memory = std::cell::Cell::new(1f32);
        let run = |rows| {
            execute(
                rows,
                &AtomicBool::new(false),
                |_, _| Ok(memory.get().to_le_bytes().to_vec()),
                |a, b| {
                    if a != 536870912 {
                        return Err("failed".into());
                    }
                    memory.set(f32::from_le_bytes(b.try_into().unwrap()));
                    Ok(())
                },
            )
        };
        let mut bad = prepare(&row(), false).unwrap();
        bad.addr += 4;
        let a = run(vec![prepare(&row(), false).unwrap(), bad]);
        assert_eq!(a["ok"], false);
        assert_eq!(a["items"][0]["confirmed"], true);
        let mut r = row();
        r["value"] = a["items"][0]["previous"].clone();
        assert_eq!(run(vec![prepare(&r, true).unwrap()])["ok"], true);
        assert_eq!(memory.get(), 1.);
    }
}
