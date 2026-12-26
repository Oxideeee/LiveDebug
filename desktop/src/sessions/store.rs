//! Append-only sessions. Each synced block is an independent deflate archive
//! with a CRC. An interrupted last write cannot invalidate earlier blocks.
use super::*;
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

const MAGIC: &[u8; 8] = b"LD65v01\n";
const MAX_BLOCK: usize = 4 * 1024 * 1024;
const HEADER: usize = 32;

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn guard(dir: &Path) -> Result<File> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(dir)?;
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".lock"))?;
    f.lock()?;
    Ok(f)
}
fn valid(id: &str) -> bool {
    !id.is_empty() && id.len() < 64 && id.bytes().all(|b| b.is_ascii_digit() || b == b'-')
}
fn file_path(dir: &Path, id: &str) -> Result<PathBuf> {
    if !valid(id) {
        return Err("无效会话编号".into());
    }
    let p = dir.join(format!("{id}.ld65"));
    if !p.symlink_metadata()?.is_file() {
        return Err("无效会话文件".into());
    }
    Ok(p)
}
fn metadata(f: &mut File) -> Result<Value> {
    let mut head = [0; 12];
    f.read_exact(&mut head)?;
    let len = u32::from_le_bytes(head[8..].try_into()?) as usize;
    if &head[..8] != MAGIC || len > MAX_BLOCK {
        return Err("不支持的会话格式".into());
    }
    let mut raw = vec![0; len];
    f.read_exact(&mut raw)?;
    let m: Value = serde_json::from_slice(&raw)?;
    if !m["names"]
        .as_array()
        .is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_string))
        || !m["created"].is_u64()
    {
        return Err("无效会话头".into());
    }
    Ok(m)
}

struct Entry {
    id: String,
    bytes: u64,
    created: u64,
    favorite: bool,
}
fn entries(dir: &Path) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        if !item.file_type()?.is_file() {
            continue;
        }
        let name = item.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_suffix(".ld65"))
            .filter(|id| valid(id))
        else {
            continue;
        };
        let mut f = File::open(item.path())?;
        let Ok(m) = metadata(&mut f) else { continue };
        entries.push(Entry {
            id: id.into(),
            bytes: f.metadata()?.len(),
            created: m["created"].as_u64().unwrap(),
            favorite: dir.join(format!("{id}.pin")).exists(),
        });
    }
    entries.sort_by_key(|e| (e.created, e.id.clone()));
    Ok(entries)
}
// Caller owns the directory lock. Only evict recognized sessions, oldest first.
// Files under active recording or pinned by the user must survive all cleanup.
fn reserve(dir: &Path, policy: &Policy, additional: u64) -> Result<()> {
    let files = entries(dir)?;
    let mut used = files.iter().map(|e| e.bytes).sum::<u64>() + additional;
    for e in files {
        let expired = policy.days > 0 && now().saturating_sub(e.created) >= policy.days * 86400;
        if e.favorite || (!expired && used <= policy.limit) {
            continue;
        }
        let path = file_path(dir, &e.id)?;
        let f = File::open(&path)?;
        if f.try_lock().is_err() {
            continue;
        }
        fs::remove_file(path)?;
        used -= e.bytes;
    }
    if used > policy.limit {
        return Err("缓存额度不足，请提高上限或取消部分收藏".into());
    }
    Ok(())
}
pub(super) fn cleanup(dir: &Path, p: &Policy) -> Result<()> {
    let _lock = guard(dir)?;
    reserve(dir, p, 0)
}

pub(super) struct Writer {
    file: File,
    bytes: u64,
}
impl Writer {
    fn create(dir: &Path, b: &Block) -> Result<Self> {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let name = format!("{ns}-{}.ld65", std::process::id());
        let header = serde_json::to_vec(
            &json!({"created":now(),"label":b.label,"names":b.names,"analysis":b.analysis}),
        )?;
        if header.len() > MAX_BLOCK {
            return Err("会话变量表过大".into());
        }
        let mut file = File::create_new(dir.join(name))?;
        file.lock()?;
        file.write_all(MAGIC)?;
        file.write_all(&(header.len() as u32).to_le_bytes())?;
        file.write_all(&header)?;
        Ok(Self {
            bytes: 12 + header.len() as u64,
            file,
        })
    }
    pub(super) fn finish(mut self) -> Result<()> {
        self.file.write_all(&[0; HEADER])?;
        self.file.sync_data()?;
        Ok(())
    }
}

pub(super) fn append(dir: &Path, out: &mut Option<Writer>, b: Block) -> Result<()> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "frames",
        zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1)),
    )?;
    zip.write_all(&b.data)?;
    let data = zip.finish()?.into_inner();
    if data.len() > MAX_BLOCK {
        return Err("数据段过大".into());
    }
    let _lock = guard(dir)?;
    let size = (HEADER + data.len()) as u64;
    if out
        .as_ref()
        .is_some_and(|w| w.bytes + size > (b.policy.limit / 4).min(256_000_000))
    {
        out.take().unwrap().finish()?;
    }
    let extra = if out.is_none() {
        serde_json::to_vec(
            &json!({"created":now(),"label":b.label,"names":b.names,"analysis":b.analysis}),
        )?
        .len() as u64
            + 12
            + HEADER as u64
    } else {
        0
    };
    reserve(dir, &b.policy, size + extra)?;
    if out.is_none() {
        *out = Some(Writer::create(dir, &b)?);
    }
    let w = out.as_mut().unwrap();
    for v in [
        data.len() as u64,
        b.rows,
        b.start.to_bits(),
        b.end.to_bits(),
    ] {
        w.file.write_all(&v.to_le_bytes())?;
    }
    w.file.write_all(&data)?;
    w.file.sync_data()?;
    w.bytes += size;
    Ok(())
}

struct Segment {
    pos: u64,
    len: usize,
    rows: u64,
    start: f64,
    end: f64,
}
struct Session {
    file: File,
    meta: Value,
    segments: Vec<Segment>,
}
impl Session {
    fn open(dir: &Path, id: &str) -> Result<Self> {
        let mut file = File::open(file_path(dir, id)?)?;
        let mut meta = metadata(&mut file)?;
        let bytes = file.metadata()?.len();
        let active = file.try_lock_shared().is_err();
        let mut segments = Vec::new();
        let mut rows = 0;
        let mut complete = false;
        let mut head = [0; HEADER];
        while file.stream_position()? + HEADER as u64 <= bytes {
            file.read_exact(&mut head)?;
            if head == [0; HEADER] {
                complete = true;
                break;
            }
            let [len, count, a, b] = std::array::from_fn(|i| {
                u64::from_le_bytes(head[i * 8..i * 8 + 8].try_into().unwrap())
            });
            let pos = file.stream_position()?;
            let (start, end) = (f64::from_bits(a), f64::from_bits(b));
            if len > MAX_BLOCK as u64
                || len == 0
                || pos + len > bytes
                || count == 0
                || count > 8192
                || !start.is_finite()
                || !end.is_finite()
                || start > end
            {
                break;
            }
            segments.push(Segment {
                pos,
                len: len as usize,
                rows: count,
                start,
                end,
            });
            rows += count;
            file.seek(SeekFrom::Start(pos + len))?;
        }
        meta["id"] = json!(id);
        meta["rows"] = json!(rows);
        meta["bytes"] = json!(bytes);
        meta["start"] = json!(segments.first().map_or(0., |s| s.start));
        meta["end"] = json!(segments.last().map_or(0., |s| s.end));
        meta["active"] = json!(active);
        meta["favorite"] = json!(dir.join(format!("{id}.pin")).exists());
        meta["recovered"] = json!(!active && !complete);
        Ok(Self {
            file,
            meta,
            segments,
        })
    }
    fn read(
        &mut self,
        q: &Value,
        mut emit: impl FnMut(u64, f64, &[f64]) -> Result<()>,
    ) -> Result<u64> {
        let names = self.meta["names"].as_array().unwrap();
        let stride = (names.len() + 2) * 8;
        let indices = columns(names, q)?;
        let offset = q["offset"].as_u64().unwrap_or(0);
        let limit = if q["op"] == "page" {
            q["limit"].as_u64().unwrap_or(100).clamp(1, 200)
        } else {
            u64::MAX
        };
        let from = q["from"].as_f64().unwrap_or(f64::NEG_INFINITY);
        let to = q["to"].as_f64().unwrap_or(f64::INFINITY);
        if from > to {
            return Err("结束时间早于开始时间".into());
        }
        let mut skipped = 0;
        let mut n = 0;
        let mut values = Vec::with_capacity(indices.len());
        for seg in &self.segments {
            if skipped + seg.rows <= offset || seg.end < from || seg.start > to {
                skipped += seg.rows;
                continue;
            }
            let expected = stride * seg.rows as usize;
            if expected > MAX_BLOCK {
                return Err("无效段长度".into());
            }
            self.file.seek(SeekFrom::Start(seg.pos))?;
            let mut data = vec![0; seg.len];
            self.file.read_exact(&mut data)?;
            let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
            let mut raw = Vec::with_capacity(expected);
            zip.by_name("frames")?
                .take(expected as u64 + 1)
                .read_to_end(&mut raw)?;
            if raw.len() != expected {
                return Err("缓存段校验失败".into());
            }
            for row in raw.chunks_exact(stride) {
                skipped += 1;
                let get = |i: usize| u64::from_le_bytes(row[i * 8..i * 8 + 8].try_into().unwrap());
                let t = f64::from_bits(get(1));
                if skipped <= offset || t < from || t > to {
                    continue;
                }
                values.clear();
                values.extend(indices.iter().map(|i| f64::from_bits(get(i + 2))));
                emit(get(0), t, &values)?;
                n += 1;
                if n >= limit {
                    return Ok(n);
                }
            }
        }
        Ok(n)
    }
}
fn columns(names: &[Value], q: &Value) -> Result<Vec<usize>> {
    if let Some(a) = q["names"].as_array().filter(|a| !a.is_empty()) {
        a.iter()
            .map(|s| {
                names
                    .iter()
                    .position(|n| s == n)
                    .ok_or_else(|| "变量不存在".into())
            })
            .collect()
    } else {
        Ok((0..names.len()).collect())
    }
}
pub(super) fn request(dir: &Path, q: &Value) -> Result<Value> {
    let lock = guard(dir)?;
    let id = q["id"].as_str().unwrap_or_default();
    if q["op"] == "list" {
        let entries = entries(dir)?;
        let used: u64 = entries.iter().map(|e| e.bytes).sum();
        let mut sessions = Vec::new();
        for e in entries.iter().rev() {
            let s = Session::open(dir, &e.id)?;
            if !s.segments.is_empty() {
                sessions.push(s.meta)
            }
        }
        return Ok(json!({"ok":true,"sessions":sessions,"used":used,"root":dir}));
    }
    let mut session = Session::open(dir, id)?;
    if q["op"] == "favorite" {
        let pin = dir.join(format!("{id}.pin"));
        if q["value"].as_bool().ok_or("请选择收藏状态")? {
            if !pin.exists() {
                File::create_new(pin)?;
            }
        } else if pin.exists() {
            fs::remove_file(pin)?
        }
        return Ok(json!({"ok":true}));
    }
    drop(lock);
    match q["op"].as_str() {
        Some("page") => {
            let mut rows = Vec::new();
            session.read(q, |index, t, v| {
                rows.push(json!({"index":index,"t":t,"values":v}));
                Ok(())
            })?;
            Ok(json!({"ok":true,"rows":rows}))
        }
        Some("export" | "replay") => {
            let replay = q["op"] == "replay";
            let path = if replay {
                let ns = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_nanos();
                dir.join(format!("view-{ns}.csv"))
            } else {
                PathBuf::from(q["path"].as_str().ok_or("缺少导出路径")?)
            };
            if !path.is_absolute() {
                return Err("需要绝对路径".into());
            }
            let headers: Vec<String> = {
                let names = session.meta["names"].as_array().unwrap();
                let idx = columns(names, q)?;
                ["Index".to_string(), "Time".to_string()]
                    .into_iter()
                    .chain(idx.into_iter().map(|i| names[i].as_str().unwrap().to_string()))
                    .collect()
            };
            let mut csv = csv::Writer::from_writer(File::create_new(&path)?);
            let result = (|| -> Result<u64> {
                csv.write_record(&headers)?;
                let count = session.read(q, |i, t, v| {
                    if replay && csv.get_ref().metadata()?.len() > 128_000_000 {
                        return Err("回放过大，请缩短时间范围".into());
                    }
                    csv.write_record([i.to_string(), t.to_string()].into_iter().chain(
                        v.iter().map(|x| {
                            if x.is_finite() {
                                x.to_string()
                            } else {
                                String::new()
                            }
                        }),
                    ))?;
                    Ok(())
                })?;
                if count == 0 {
                    return Err("所选区间没有数据".into());
                }
                csv.flush()?;
                Ok(count)
            })();
            drop(csv);
            if result.is_err() {
                let _ = fs::remove_file(&path);
            }
            Ok(json!({"ok":true,"rows":result?,"path":path,"analysis":session.meta["analysis"]}))
        }
        _ => Err("未知缓存操作".into()),
    }
}
