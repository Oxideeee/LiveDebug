//! Consume completed scope latches only. No probe operations or trigger rearming.
use super::{spectrum::spectrum, Recording};
use rustfft::FftPlanner;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, SyncSender},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Session {
    writer: Option<SyncSender<Job>>,
    last: Option<f64>,
    error: Option<String>,
    errors: Option<mpsc::Receiver<String>>,
    directory: Option<PathBuf>,
    fault: Value,
}

struct Job {
    snapshot: Box<Recording>,
    trigger: f64,
    context: Value,
}

pub(super) fn directory() -> Result<PathBuf, String> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .map(|p| p.join("LiveDebug/blackbox"))
        .ok_or_else(|| "找不到用户数据目录".into())
}

fn save(dir: &Path, job: Job) -> io::Result<()> {
    let rec = job.snapshot;
    let mut planner = FftPlanner::new();
    let mut columns = Vec::new();
    for c in &rec.channels {
        let times = c.times(&rec.shared_t);
        // Never interpolate through a known loss, clock change or invalid value.
        let mut longest = 0..0;
        let mut start = 0;
        let mut gaps = rec.breaks.iter().peekable();
        for (i, &t) in times.iter().enumerate() {
            while gaps.next_if(|g| g.0 <= t).is_some() {
                start = i;
            }
            if !c.y[i].is_finite() {
                start = i + 1;
            }
            if i + 1 - start > longest.len() {
                longest = start..i + 1;
            }
        }
        let samples: Vec<_> = longest.map(|i| (times[i], c.y[i])).collect();
        let fft = spectrum(&samples, &Value::Null, &mut planner);
        columns.push(json!({"name":c.name,"times":times,"values":c.y,"fft":fft,
            "fft_from":fft.as_ref().map(|v| &v["from"]),"fft_to":samples.last().map(|p|p.0)}));
    }
    fs::create_dir_all(dir)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let id = format!("{stamp}-{}", std::process::id());
    let summary = json!({"id":id,"trigger":job.trigger,"frames":rec.shared_t.len(),
        "gaps":rec.breaks.len(),"created_ms":(stamp/1_000_000) as u64,
        "source":job.context["trigger"]["source"]});
    let tmp = dir.join(format!("{id}.tmp"));
    let mut out = BufWriter::new(File::create_new(&tmp)?);
    let result = (|| {
        // A single-line header lets list avoid reading the sample arrays.
        writeln!(out, "{{\"summary\":{summary},")?;
        write!(out, "\"version\":1,\"context\":{},\"gaps\":", job.context)?;
        serde_json::to_writer(&mut out, &rec.breaks)?;
        write!(out, ",\"times\":")?;
        serde_json::to_writer(&mut out, &rec.shared_t)?;
        write!(out, ",\"channels\":")?;
        serde_json::to_writer(&mut out, &columns)?;
        writeln!(out, "}}")?;
        out.flush()?;
        drop(out);
        fs::rename(&tmp, dir.join(format!("{id}.json")))
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn list(dir: &Path) -> io::Result<Vec<Value>> {
    let mut items = Vec::new();
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(items),
        other => other?,
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_file() || path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let mut line = String::new();
        BufReader::new(std::io::Read::take(File::open(path)?, 8192)).read_line(&mut line)?;
        if let Some(item) = line
            .trim_end()
            .strip_prefix("{\"summary\":")
            .and_then(|s| s.strip_suffix(','))
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
        {
            items.push(item);
        }
    }
    items.sort_by_key(|v| std::cmp::Reverse(v["created_ms"].as_u64()));
    Ok(items)
}

impl Recording {
    pub(super) fn clear_blackbox_context(&mut self) {
        self.blackbox.last = None;
        self.blackbox.fault = Value::Null;
    }

    pub(super) fn blackbox_tick(&mut self) {
        let Some(writer) = &self.blackbox.writer else {
            return;
        };
        let hit = self.scope.hits.back().copied();
        if hit == self.blackbox.last {
            return;
        }
        self.blackbox.last = hit;
        let Some(trigger) = hit else { return };
        let result = self.trigger_snapshot(trigger).and_then(|snapshot| {
            let context = json!({"trigger":self.scope.config["trigger"],
                "fault":self.blackbox.fault,"quality":self.quality_summary(),"raw_channels":self.probe_count()});
            writer
                .try_send(Job {
                    snapshot,
                    trigger,
                    context,
                })
                .map_err(|e| format!("黑匣子未保存本次触发：{e}"))
        });
        if let Err(e) = result {
            self.blackbox.error = Some(e)
        }
    }

    pub fn blackbox_command(&mut self, request: &str) -> String {
        match self.blackbox_request(request) {
            Ok(v) => v.to_string(),
            Err(e) => {
                json!({"ok":false,"enabled":self.blackbox.writer.is_some(),"error":e.to_string()})
                    .to_string()
            }
        }
    }

    fn blackbox_request(&mut self, request: &str) -> Result<Value, Box<dyn std::error::Error>> {
        let q: Value = serde_json::from_str(request)?;
        let dir = self.blackbox.directory.clone().map_or_else(directory, Ok)?;
        if q["action"] == "fault" {
            self.blackbox.fault = q["fault"].clone();
            if let (Some(writer), Some(&trigger)) = (&self.blackbox.writer, self.shared_t.last()) {
                let pre = self.scope.config["trigger"]["pre"].as_f64().unwrap_or(2.);
                let snapshot = self.interval_snapshot(trigger, pre, 0.)?;
                let context = json!({"trigger":{"source":"故障诊断","pre":pre,"post":0},
                    "fault":self.blackbox.fault,"quality":self.quality_summary(),"raw_channels":self.probe_count()});
                writer
                    .try_send(Job {
                        snapshot,
                        trigger,
                        context,
                    })
                    .map_err(|_| "黑匣子保存队列已满")?;
            }
            return Ok(json!({"ok":true}));
        }
        let s = &mut self.blackbox;
        let mut response = json!({"ok":true});
        match q["action"].as_str() {
            Some("enable") => {
                if s.writer.is_none() {
                    fs::create_dir_all(&dir)?;
                    let (tx, rx) = mpsc::sync_channel(4);
                    let (errors, results) = mpsc::sync_channel(1);
                    let dest = dir.clone();
                    std::thread::Builder::new()
                        .name("blackbox".into())
                        .spawn(move || {
                            for job in rx {
                                if let Err(e) = save(&dest, job) {
                                    let _ = errors.try_send(e.to_string());
                                }
                            }
                        })?;
                    s.errors = Some(results);
                    s.error = None;
                    s.last = self.scope.hits.back().copied();
                    s.writer = Some(tx);
                }
            }
            Some("disable") => s.writer = None,
            Some("context") => {
                s.fault = q["fault"].clone();
                return Ok(json!({"ok":true,"enabled":s.writer.is_some()}));
            }
            Some("list") => {}
            Some(action @ ("get" | "export")) => {
                let id = q["id"]
                    .as_str()
                    .filter(|id| {
                        !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-')
                    })
                    .ok_or("无效的捕获编号")?;
                let path = dir.join(format!("{id}.json"));
                if !fs::symlink_metadata(&path)?.is_file() {
                    return Err("无效的捕获文件".into());
                }
                let mut file = File::open(path)?;
                if action == "get" {
                    if file.metadata()?.len() > 16 * 1024 * 1024 {
                        return Err("捕获超过 16 MiB，请在桌面导出".into());
                    }
                    response["capture"] = serde_json::from_reader(BufReader::new(file))?;
                } else {
                    let dest = q["path"].as_str().ok_or("请选择导出路径")?;
                    let mut out = File::create_new(dest)?;
                    if let Err(e) = io::copy(&mut file, &mut out) {
                        drop(out);
                        let _ = fs::remove_file(dest);
                        return Err(e.into());
                    }
                }
            }
            _ => return Err("未知黑匣子操作".into()),
        }
        if let Some(e) = s.errors.as_ref().and_then(|rx| rx.try_recv().ok()) {
            s.error = Some(e)
        }
        response["enabled"] = json!(s.writer.is_some());
        response["items"] = json!(list(&dir)?);
        response["error"] = json!(s.error);
        Ok(response)
    }
}

#[cfg(test)]
#[path = "blackbox_tests.rs"]
mod tests;
