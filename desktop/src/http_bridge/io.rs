// One-shot and external policy operations use this FIFO. Periodic writes run on the sampler;
// a weak MemoryPort prevents jobs from crossing a reconnect.
use super::*;
use crate::{
    recording::{dtype_width, encode_bitfield_write, encode_scalar_write},
    stream::MemoryPort,
};
use std::sync::{mpsc, OnceLock};
use std::time::Instant;

type Job = Box<dyn FnOnce() + Send>;
pub(super) fn submit(job: impl FnOnce() + Send + 'static) {
    static WORK: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let tx = WORK.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for f in rx {
                f()
            }
        });
        tx
    });
    let _ = tx.send(Box::new(job));
}

pub(crate) trait Memory {
    fn read_mem(&mut self, addr: u32, len: usize) -> Result<Vec<u8>, String>;
    fn write_mem(&mut self, addr: u32, data: Vec<u8>) -> Result<(), String>;
}
impl Memory for &MemoryPort {
    fn read_mem(&mut self, addr: u32, len: usize) -> Result<Vec<u8>, String> {
        MemoryPort::read_mem(self, addr, len)
    }
    fn write_mem(&mut self, addr: u32, data: Vec<u8>) -> Result<(), String> {
        MemoryPort::write_mem(self, addr, data)
    }
}

#[derive(Clone)]
pub(crate) struct Target {
    addr: u32,
    dtype: String,
    offset: u8,
    bits: u8,
    count: usize,
}
impl Target {
    pub fn resolve(ctx: &Value, name: &str) -> Result<Self, String> {
        let mut rows = ctx["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|w| w["name"] == name || w["watch_name"] == name);
        let w = rows
            .next()
            .ok_or_else(|| format!("unknown target: {name}"))?;
        if rows.next().is_some()
            || w["ambiguous"] == true
            || w["missingDecl"] == true
            || w["is_dynamic_ptr"] == true
            || w["is_struct"] == true
        {
            return Err(format!("ambiguous or dynamic target: {name}"));
        }
        let addr = w["addr"]
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .or_else(|| u32::from_str_radix(w["addr"].as_str()?.trim_start_matches("0x"), 16).ok())
            .filter(|a| *a != 0)
            .ok_or("invalid address")?;
        let dtype = w["dtype"].as_str().ok_or("missing type")?.to_owned();
        let width = dtype_width(&dtype)?;
        let count = w["count"].as_u64().unwrap_or(1) as usize;
        let offset = w["bit_offset"].as_u64().unwrap_or(0) as u8;
        let bits = w["bit_size"].as_u64().unwrap_or(0) as u8;
        if (bits != 0 && count != 1)
            || !(1..=4096).contains(&count)
            || bits as usize + offset as usize > 8 * width
            || addr.checked_add((width * count - 1) as u32).is_none()
        {
            return Err("invalid layout".into());
        }
        Ok(Self {
            addr,
            dtype,
            offset,
            bits,
            count,
        })
    }
    pub fn encode(&self, v: &Value) -> Result<Vec<u8>, String> {
        let a = v
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(v));
        if a.len() != self.count {
            return Err("write width mismatch".into());
        }
        let mut bytes = vec![];
        for x in a {
            let s = if let Some(s) = x.as_str() {
                s.to_owned()
            } else if x.is_f64() {
                x.as_f64().unwrap().to_string()
            } else {
                x.to_string()
            };
            if self.bits != 0 {
                let val = crate::recording::parse_int_literal(&s)?;
                let signed = self.dtype.starts_with('i');
                let limit = 1_i128 << (self.bits - u8::from(signed));
                if val < (if signed { -limit } else { 0 }) || val >= limit {
                    return Err("bitfield out of range".into());
                }
                encode_bitfield_write(
                    &vec![0; dtype_width(&self.dtype)?],
                    self.offset,
                    self.bits,
                    &s,
                )?;
                return Ok(s.into_bytes());
            }
            bytes.extend(encode_scalar_write(&self.dtype, &s)?);
        }
        Ok(bytes)
    }
    pub fn write(
        &self,
        port: &mut impl Memory,
        mut bytes: Vec<u8>,
        valid: &AtomicBool,
    ) -> Result<(), String> {
        if self.bits != 0 {
            let raw = port.read_mem(self.addr, dtype_width(&self.dtype)?)?;
            bytes = encode_bitfield_write(
                &raw,
                self.offset,
                self.bits,
                std::str::from_utf8(&bytes).map_err(|_| "invalid value")?,
            )?;
        }
        if !valid.load(Ordering::Acquire) {
            return Err("write cancelled".into());
        }
        port.write_mem(self.addr, bytes)
    }
    pub fn read(&self, port: &mut impl Memory) -> Result<Vec<f64>, String> {
        let w = dtype_width(&self.dtype)?;
        let raw = port.read_mem(self.addr, w * self.count)?;
        if raw.len() != w * self.count {
            return Err("short read".into());
        }
        Ok(raw
            .chunks_exact(w)
            .map(|b| {
                let mut bytes = [0u8; 8];
                bytes[..w].copy_from_slice(b);
                let x = u64::from_le_bytes(bytes);
                let bits = if self.bits == 0 {
                    w * 8
                } else {
                    self.bits as usize
                };
                let v = (x >> self.offset) << (64 - bits);
                match self.dtype.as_str() {
                    "f32" => f32::from_bits(x as u32) as f64,
                    "f64" => f64::from_bits(x),
                    s if s.starts_with('i') => ((v as i64) >> (64 - bits)) as f64,
                    _ => (v >> (64 - bits)) as f64,
                }
            })
            .collect())
    }
}

pub(super) struct Writes {
    pub items: Vec<(Target, Vec<u8>)>,
    pub valid: Arc<AtomicBool>,
    pub deadline: Instant,
}
impl Writes {
    pub fn run(self, port: &MemoryPort) -> Result<(), String> {
        let mut failure = None;
        for (target, bytes) in self.items {
            if Instant::now() > self.deadline || !self.valid.load(Ordering::Acquire) {
                return Err("write expired".into());
            }
            if let Err(e) = target.write(&mut &*port, bytes, &self.valid) {
                // A failed target must not prevent the other safety outputs being applied.
                failure = Some(e);
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

pub(super) fn fresh(ctx: &Value, port: &MemoryPort, names: &[String], mut out: Value) -> Value {
    for name in names {
        if ctx["targets"].as_array().is_none_or(|a| {
            !a.iter()
                .any(|v| v["name"] == *name || v["watch_name"] == *name)
        }) {
            continue;
        }
        match Target::resolve(ctx, name).and_then(|t| t.read(&mut &*port)) {
            Ok(v) => {
                let row = ctx["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|w| w["name"] == *name || w["watch_name"] == *name)
                    .unwrap_or(&Value::Null);
                out["values"][name] = json!({"values":v,"source":"probe","value":v.first(),"dtype":row["dtype"],"addr":row["addr"],"formatted":mcp::live::display::format(row,&v)});
                out["errors"].as_object_mut().unwrap().remove(name);
            }
            Err(e) => out["errors"][name] = json!(e),
        }
    }
    out
}

fn load_code(ctx: &Value) -> mcp::Code {
    let mut code = mcp::Code::default();
    let base = std::path::Path::new(ctx["source"].as_str().unwrap_or(""))
        .parent()
        .unwrap_or(std::path::Path::new("."));
    if let Some(path) = ctx["profile"]["target"]["elf"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        if let Ok(bytes) = std::fs::read(crate::project::resolve(base, path)) {
            if let Ok(file) = object::File::parse(bytes.as_slice()) {
                code.load(&file)
            }
        }
    }
    code
}

pub(super) fn inspect(cmd: &str, ctx: &Value, a: &Value, port: Option<MemoryPort>) -> Value {
    match cmd {
        "ld_search_symbols" => mcp::search(ctx, a).unwrap_or_else(error),
        "ld_get_code_location" => load_code(ctx).query(ctx, a).unwrap_or_else(error),
        "ld_read_svd" => {
            let mut args = a.clone();
            args["include_registers"] = json!(true);
            if a["include_side_effect"] == true {
                args["include_side_effects"] = json!(true)
            }
            if a["peripheral"].as_str().unwrap_or("").is_empty() {
                return mcp::svd_list(ctx, &args);
            }
            let list = mcp::svd_device(ctx, &args);
            if list["ok"] != true {
                return list;
            }
            if port.is_some() && list["mock"] == true {
                return error("load a device SVD first");
            }
            let Some(p) = list["peripherals"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["name"] == a["peripheral"])
            else {
                return error("unknown peripheral");
            };
            let mut regs = a["registers"].as_array().cloned().unwrap_or_default();
            if a["register"].is_string() {
                regs.push(a["register"].clone())
            }
            if regs.is_empty() {
                regs = p["registers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| r["name"].clone())
                    .collect()
            }
            let rows: Vec<_> = regs
                .into_iter()
                .take(128)
                .map(|name| {
                    args["register"] = name;
                    mcp::svd_register(&list, &args, port.as_ref())
                })
                .collect();
            json!({"ok":rows.iter().any(|r|r["ok"]==true),"peripheral":a["peripheral"],"registers":rows})
        }
        "ld_diagnose_fault" => {
            let device = ctx["profile"]["target"]["device"]
                .as_str()
                .unwrap_or_default();
            let Some(port) = port else {
                return crate::fault::decode_context(
                    &crate::fault::mock_context(
                        a["scenario"]
                            .as_str()
                            .or(a["mock_scenario"].as_str())
                            .unwrap_or("bfsr_preciserr"),
                        device,
                    ),
                    Some(&load_code(ctx)),
                );
            };
            let mut scb = serde_json::Map::new();
            for (key, addr) in [
                ("ICSR", 0xe000ed04),
                ("SHCSR", 0xe000ed24),
                ("CFSR", 0xe000ed28),
                ("HFSR", 0xe000ed2c),
                ("DFSR", 0xe000ed30),
                ("MMFAR", 0xe000ed34),
                ("BFAR", 0xe000ed38),
                ("AFSR", 0xe000ed3c),
            ] {
                let Ok(b) = port.read_mem(addr, 4) else {
                    return error("SCB read failed");
                };
                let Ok(bytes) = b.try_into() else {
                    return error("short SCB read");
                };
                scb.insert(key.into(), json!(u32::from_le_bytes(bytes)));
            }
            let mut core = serde_json::Map::new();
            core.insert("xPSR".into(), json!(scb["ICSR"].as_u64().unwrap() & 511));
            crate::fault::decode_context(
                &crate::fault::RawFaultContext {
                    device: device.into(),
                    target_mode: "SWD".into(),
                    core_regs: core,
                    scb_regs: scb,
                    stacked_frame: Default::default(),
                    stack_source: "non-invasive".into(),
                    stack_addr: None,
                    fpu_extended: false,
                },
                Some(&load_code(ctx)),
            )
        }
        _ => error("unknown command"),
    }
}
