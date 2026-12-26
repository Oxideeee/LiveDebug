//! Live backends share one worker per Stream. Multi syntax:
//! multi:gdb:a:3333|openocd:b:6666 (ordered fallback), or
//! multi:0x20000000-0x2000ffff@gdb:a:3333;*@openocd:b:6666.
//! Ranges are inclusive. Core operations use the default or first probe.
#[cfg(target_os = "linux")]
mod cmsis_dap;
mod discovery;
mod gdb;
mod launch;
#[cfg(feature = "probe-rs")]
mod native;
#[cfg(target_os = "linux")]
mod stlink;
mod tcl;
#[cfg(test)]
mod tests;
use crate::{
    jlink::PlanSlot,
    stream::{ProbeOp, Sampler, Samples, Stream},
    watch::{Plan, ReadBlock},
    Recording,
};
pub use discovery::discover_all_probes as discover_probes;
use discovery::{normalize_probe_id, parse_host_port};
use std::{
    net::{TcpStream, ToSocketAddrs},
    sync::Arc,
    time::Duration,
};
type R<T> = Result<T, String>;
pub(crate) type Startup = Arc<std::sync::OnceLock<R<()>>>;
fn check_startup(startup: &Startup) -> R<()> {
    // The Stream owns the other reference until it is dropped.
    if Arc::strong_count(startup) < 2 {
        Err("连接已取消".into())
    } else {
        Ok(())
    }
}
type Regs = Vec<(String, u32)>;
pub(crate) type Driver = Box<dyn Backend>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
const DHCSR: u32 = 0xe000edf0;
const REG_NAMES: [&str; 19] = [
    "R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R10", "R11", "R12", "SP", "LR",
    "PC", "xPSR", "MSP", "PSP",
];
pub(crate) trait Backend {
    fn read(&mut self, a: u32, b: &mut [u8]) -> R<()>;
    fn write(&mut self, a: u32, b: &[u8]) -> R<()>;
    fn halt(&mut self) -> R<()>;
    fn resume(&mut self) -> R<()>;
    fn reset(&mut self, halt: bool) -> R<()>;
    fn word(&mut self, a: u32) -> R<u32> {
        let mut b = [0; 4];
        self.read(a, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    fn put(&mut self, a: u32, x: u32) -> R<()> {
        self.write(a, &x.to_le_bytes())
    }
    fn core_reg(&mut self, i: u32) -> R<u32> {
        self.put(DHCSR + 4, i)?;
        for _ in 0..16 {
            if self.word(DHCSR)? & (1 << 16) != 0 {
                return self.word(DHCSR + 8);
            }
        }
        Err("内核寄存器读取超时".into())
    }
    fn registers(&mut self) -> R<Regs> {
        let mut out = vec![];
        for (i, n) in REG_NAMES.iter().enumerate() {
            out.push((n.to_string(), self.core_reg(i as u32)?))
        }
        if let Ok(v) = self.core_reg(20) {
            for (i, n) in ["PRIMASK", "BASEPRI", "FAULTMASK", "CONTROL"]
                .iter()
                .enumerate()
            {
                out.push((n.to_string(), (v >> (8 * i)) & 255))
            }
        }
        Ok(out)
    }
    fn coalesce_limits(&self) -> (u32, usize) {
        (64, 256)
    }
    fn batch(&mut self, _: &[ReadBlock]) -> R<Option<Vec<Vec<u8>>>> {
        Ok(None)
    }
    fn bytes(&mut self, a: u32, n: usize) -> R<Vec<u8>> {
        let mut b = vec![0; n];
        self.read(a, &mut b)?;
        Ok(b)
    }
}
struct LiveSampler {
    driver: Driver,
    plan: Plan,
    slot: Arc<PlanSlot>,
}
impl Sampler for LiveSampler {
    fn poll(&mut self, _: f64, _: f64, _: f64) -> R<Samples> {
        self.slot.poll_into(&mut self.plan);
        let limits = self.driver.coalesce_limits();
        if self.plan.coalesce_limits() != limits {
            self.plan.set_coalesce_limits(limits.0, limits.1);
        }
        let batch = self.driver.batch(self.plan.hss_blocks())?;
        let mut pending = batch.into_iter().flatten();
        self.plan
            .sample_coalesced(|a, b| {
                if let Some(data) = pending.next() {
                    b.copy_from_slice(&data);
                    Ok(())
                } else {
                    self.driver.read(a, b)
                }
            })
            .map(Samples::Single)
    }
    fn op(&mut self, op: ProbeOp) {
        let d = &mut self.driver;
        match op {
            ProbeOp::ReadMem { addr, len, reply } => {
                let _ = reply.send(d.bytes(addr, len));
            }
            ProbeOp::ReadMemAsync { addr, len, done } => done(d.bytes(addr, len)),
            ProbeOp::WriteMem { addr, data, reply } => {
                let _ = reply.send(d.write(addr, &data));
            }
            ProbeOp::Halt { reply } => {
                let _ = reply.send(d.halt());
            }
            ProbeOp::Resume { reply } => {
                let _ = reply.send(d.resume());
            }
            ProbeOp::Reset { halt, reply } => {
                let _ = reply.send(d.reset(halt));
            }
            ProbeOp::ReadCoreRegs { reply } => {
                let _ = reply.send(d.registers());
            }
        }
    }
}
fn socket(host: &str, port: u16) -> R<TcpStream> {
    let mut last = "地址无效".to_string();
    for addr in (host, port).to_socket_addrs().map_err(err)? {
        let timeout = Duration::from_millis(1500);
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                s.set_nodelay(true).map_err(err)?;
                s.set_read_timeout(Some(timeout)).map_err(err)?;
                s.set_write_timeout(Some(timeout)).map_err(err)?;
                return Ok(s);
            }
            Err(e) => last = err(e),
        }
    }
    Err(format!("连接 {host}:{port} 失败 · {last}"))
}
struct Route<'a> {
    range: Option<(u32, u32)>,
    options: Vec<(&'static str, &'a str)>,
}
fn parse(mode: &str) -> R<Vec<Route<'_>>> {
    let multi = mode.strip_prefix("multi:");
    let mut routes = Vec::<Route>::new();
    for item in multi.unwrap_or(mode).split(';') {
        let (range, choices) = match item.split_once('@').filter(|_| multi.is_some()) {
            Some(("*", s)) => (None, s),
            Some((range, s)) => {
                let (lo, hi) = range.split_once('-').ok_or("地址范围应为 start-end")?;
                let number = |v: &str| {
                    u32::from_str_radix(v.trim().trim_start_matches("0x"), 16).map_err(err)
                };
                let (lo, hi) = (number(lo)?, number(hi)?);
                if lo > hi {
                    return Err("地址范围无效".into());
                }
                (Some((lo, hi)), s)
            }
            None => (None, item),
        };
        if routes.iter().any(|r| match (r.range, range) {
            (Some((a, b)), Some((x, y))) => a <= y && x <= b,
            (None, None) => true,
            _ => false,
        }) {
            return Err("路由地址重叠或重复默认路由".into());
        }
        let mut options = vec![];
        for option in choices.split(['|', ',']) {
            let (kind, target) = option.trim().split_once(':').ok_or("需要 探针类型:目标")?;
            let kind =
                normalize_probe_id(kind).ok_or_else(|| format!("不支持的探针类型 {kind}"))?;
            let target = target.trim();
            if (kind == "gdb" && !target.is_empty()
                || kind == "openocd" && target.contains(':') && !target.ends_with(".cfg"))
                && parse_host_port(target).is_none()
            {
                return Err(format!("{kind} 地址应为 host:port"));
            }
            if kind == "mock" || kind == "multi" {
                return Err("路由需要物理探针或 TCP 服务".into());
            }
            options.push((kind, target))
        }
        if multi.is_none() && (!routes.is_empty() || options.len() != 1) {
            return Err("多探针需使用 multi:".into());
        }
        routes.push(Route { range, options })
    }
    Ok(routes)
}
pub fn validate(mode: &str) -> R<()> {
    parse(mode).map(drop)
}
struct MultiProbeRouter {
    ranges: Vec<Option<(u32, u32)>>,
    drivers: Vec<Driver>,
}
impl MultiProbeRouter {
    fn open(mode: &str, device: &str, speed: u32, startup: &Startup) -> R<Driver> {
        let mut router = Self {
            ranges: vec![],
            drivers: vec![],
        };
        for route in parse(mode)? {
            let mut errors = vec![];
            let driver = route
                .options
                .into_iter()
                .find_map(|(kind, target)| {
                    if let Err(e) = check_startup(startup) {
                        errors.push(e);
                        return None;
                    }
                    let target = if target == "auto" { "" } else { target };
                    let result = match kind {
                        "gdb" | "openocd" if kind == "gdb" || parse_host_port(target).is_some() => {
                            let (host, port) =
                                parse_host_port(target).unwrap_or(("127.0.0.1", 3333));
                            socket(host, port).and_then(|s| {
                                if kind == "gdb" {
                                    gdb::connect(s, None)
                                } else {
                                    tcl::connect(s, None)
                                }
                            })
                        }
                        "jlink" => crate::jlink::routed(target, device, speed),
                        _ => launch::open(kind, target, device, speed, startup),
                    };
                    result
                        .map_err(|e| errors.push(format!("{kind} · {e}")))
                        .ok()
                })
                .ok_or_else(|| errors.join("\n"))?;
            router.ranges.push(route.range);
            router.drivers.push(driver);
        }
        if router.ranges == [None] {
            return Ok(router.drivers.pop().unwrap());
        }
        Ok(Box::new(router))
    }
    fn core(&mut self) -> &mut dyn Backend {
        let i = self.ranges.iter().position(Option::is_none).unwrap_or(0);
        self.drivers[i].as_mut()
    }
    fn spans(&self, a: u32, n: usize) -> R<Vec<(usize, u32, usize)>> {
        let end = a as u64 + n as u64;
        if end > 1 << 32 {
            return Err("地址越界".into());
        }
        let mut start = a as u64;
        let mut spans = vec![];
        while start < end {
            let mut next = end;
            let mut selected = None;
            for (i, r) in self.ranges.iter().enumerate() {
                match *r {
                    Some((lo, hi)) if (lo..=hi).contains(&(start as u32)) => {
                        selected = Some(i);
                        next = next.min(hi as u64 + 1)
                    }
                    Some((lo, _)) if lo as u64 > start => next = next.min(lo as u64),
                    None if selected.is_none() => selected = Some(i),
                    _ => (),
                }
            }
            spans.push((
                selected.ok_or_else(|| format!("无探针路由 0x{start:x}"))?,
                start as u32,
                (next - start) as usize,
            ));
            start = next
        }
        Ok(spans)
    }
}
impl Backend for MultiProbeRouter {
    fn read(&mut self, a: u32, mut b: &mut [u8]) -> R<()> {
        for (i, x, n) in self.spans(a, b.len())? {
            self.drivers[i].read(x, &mut b[..n])?;
            b = &mut b[n..]
        }
        Ok(())
    }
    fn write(&mut self, a: u32, mut b: &[u8]) -> R<()> {
        for (i, x, n) in self.spans(a, b.len())? {
            self.drivers[i].write(x, &b[..n])?;
            b = &b[n..]
        }
        Ok(())
    }
    fn halt(&mut self) -> R<()> {
        self.core().halt()
    }
    fn resume(&mut self) -> R<()> {
        self.core().resume()
    }
    fn reset(&mut self, h: bool) -> R<()> {
        self.core().reset(h)
    }
    fn registers(&mut self) -> R<Regs> {
        self.core().registers()
    }
}
pub fn connect(
    mode: &str,
    plan: Plan,
    slot: Arc<PlanSlot>,
    speed: u32,
    poll: f64,
    running: bool,
) -> R<Stream> {
    validate(mode)?;
    let mode = mode.to_string();
    let startup = Startup::default();
    let worker = startup.clone();
    let mut stream = Stream::with_sampler(
        move |_| {
            let driver =
                MultiProbeRouter::open(&mode, &plan.device, speed.clamp(100, 50000), &worker);
            let _ = worker.set(driver.as_ref().map(|_| ()).map_err(Clone::clone));
            Ok(LiveSampler {
                driver: driver?,
                plan,
                slot,
            })
        },
        true,
        true,
        poll.clamp(0.1, 5000.),
        running,
    );
    stream.startup = Some(startup);
    Ok(stream)
}
pub fn monitor(mode: &str, plan: Plan) -> R<Recording> {
    match mode {
        "mock" | "demo" => Ok(plan.demo()),
        s if s.starts_with("jlink:") => crate::jlink::monitor(plan, &s[6..]),
        _ => Ok(Recording::streaming(
            plan.names.clone(),
            connect(mode, plan, PlanSlot::new(), 4000, 0.5, true)?,
        )),
    }
}
