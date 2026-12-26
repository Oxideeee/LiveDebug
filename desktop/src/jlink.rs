//! Single-session SEGGER J-Link backend with USB probe discovery, coalesced SWD polling,
//! and side-channel memory/core operations (SVD, Memory Hex, HardFault, Write, Halt/Resume/Reset).
use crate::{
    recording::Recording,
    stream::{ProbeOp, Sampler, Samples, Stream},
    watch::Plan,
};
use libloading::Library;
use serde_json::json;
use std::ffi::{c_char, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Lock-free single-slot plan swapper so the high-rate J-Link worker thread owns its
/// active `Plan` locally without holding any mutex during SWD USB reads.
pub struct PlanSlot {
    dirty: AtomicBool,
    pending: Mutex<Option<Plan>>,
}

impl PlanSlot {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            dirty: AtomicBool::new(false),
            pending: Mutex::new(None),
        })
    }
    pub fn replace(&self, plan: Plan) {
        *self.pending.lock().unwrap() = Some(plan);
        self.dirty.store(true, Ordering::Release);
    }
    #[inline]
    pub fn poll_into(&self, active: &mut Plan) {
        if self.dirty.swap(false, Ordering::Acquire) {
            if let Some(next) = self.pending.lock().unwrap().take() {
                *active = next;
            }
        }
    }
}

static ACTIVE_JLINK_SERIAL: AtomicU32 = AtomicU32::new(0);

type ReadFn = unsafe extern "C" fn(u32, u32, *mut u8, u32) -> i32;
type WriteFn = unsafe extern "C" fn(u32, u32, *const u8) -> i32;
type ReadRegFn = unsafe extern "C" fn(u32) -> u32;

#[repr(C)]
#[derive(Clone, Copy)]
struct JLinkConnectInfo {
    serial_number: u32,
    connection: u8,
    usb_addr: u32,
    ip_addr: [u8; 16],
    time: i32,
    time_us: u64,
    hw_version: u32,
    mac_addr: [u8; 6],
    product: [u8; 32],
    nickname: [u8; 32],
    fw_string: [u8; 112],
    is_dhcp: u8,
    is_dhcp_valid: u8,
    num_ip: u8,
    num_ip_valid: u8,
    padding: [u8; 34],
}

impl Default for JLinkConnectInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

fn jlink_library_candidates() -> &'static [&'static str] {
    #[cfg(windows)]
    return &[
        "JLink_x64.dll",
        "C:/Program Files/SEGGER/JLink*/JLink_x64.dll",
        "C:/Program Files (x86)/SEGGER/JLink*/JLinkARM.dll",
        "JLinkARM.dll",
    ];
    #[cfg(target_os = "macos")]
    return &[
        "/Applications/SEGGER/JLink/libjlinkarm.dylib",
        "libjlinkarm.dylib",
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    &[
        "/opt/SEGGER/JLink/libjlinkarm.so",
        "/usr/lib/libjlinkarm.so",
        "libjlinkarm.so",
    ]
}

#[test]
fn jlink_library_search_order() {
    let paths = jlink_library_candidates();
    #[cfg(target_os = "linux")]
    assert_eq!(paths[0], "/opt/SEGGER/JLink/libjlinkarm.so");
    #[cfg(windows)]
    assert_eq!(paths[0], "JLink_x64.dll");
    #[cfg(target_os = "macos")]
    assert_eq!(paths[0], "/Applications/SEGGER/JLink/libjlinkarm.dylib");
    assert!(!paths.last().unwrap().contains('/'));
}

fn load_jlink_library() -> Result<Library, String> {
    let candidates = jlink_library_candidates();
    #[cfg(windows)]
    let candidates = candidates.iter().flat_map(|&pattern| {
        let Some((root, dll)) = pattern.split_once("/JLink*/") else {
            return vec![std::path::PathBuf::from(pattern)];
        };
        let mut paths: Vec<_> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("JLink"))
            .map(|entry| entry.path().join(dll))
            .filter(|path| path.is_file())
            .collect();
        paths.sort_unstable_by(|a, b| b.cmp(a));
        paths
    });
    let mut last_err = String::new();
    for path in candidates {
        match unsafe { Library::new(path) } {
            Ok(lib) => return Ok(lib),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("无法加载 SEGGER J-Link 动态库: {last_err}"))
}

/// Discover connected USB SEGGER J-Link probes without opening an exclusive debug session.
pub fn discover_probes() -> String {
    let mut probes = Vec::new();
    let active = ACTIVE_JLINK_SERIAL.load(Ordering::Relaxed);
    if active != 0 {
        probes.push(json!({
            "driver": "jlink",
            "serial": active.to_string(),
            "mode": format!("jlink:{active}"),
            "label": format!("J-Link #{active} (当前会话已连接)"),
            "active": true,
        }));
        return json!(probes).to_string();
    }
    if let Ok(lib) = load_jlink_library() {
        unsafe {
            if let Ok(get_list) = lib
                .get::<unsafe extern "C" fn(i32, *mut JLinkConnectInfo, i32) -> i32>(
                    b"JLINKARM_EMU_GetList",
                )
            {
                let mut infos = [JLinkConnectInfo::default(); 16];
                let count = get_list(1, infos.as_mut_ptr(), infos.len() as i32);
                if count > 0 {
                    for info in infos.iter().take((count as usize).min(infos.len())) {
                        if info.serial_number == 0 {
                            continue;
                        }
                        let prod_end = info
                            .product
                            .iter()
                            .position(|&b| b == 0)
                            .unwrap_or(info.product.len());
                        let product = String::from_utf8_lossy(&info.product[..prod_end])
                            .trim()
                            .to_owned();
                        let label = if product.is_empty() {
                            format!("J-Link #{}", info.serial_number)
                        } else {
                            format!("{product} (#{})", info.serial_number)
                        };
                        probes.push(json!({
                            "driver": "jlink",
                            "serial": info.serial_number.to_string(),
                            "mode": format!("jlink:{}", info.serial_number),
                            "label": label,
                        }));
                    }
                }
            }
        }
    }
    json!(probes).to_string()
}

struct Link {
    _library: Library,
    hss: OnceLock<Option<HssApi>>,
    serial: u32,
    close: unsafe extern "C" fn(),
    read: ReadFn,
    write: WriteFn,
    halt: unsafe extern "C" fn() -> i8,
    go: unsafe extern "C" fn(),
    reset: unsafe extern "C" fn() -> i32,
    reset_no_halt: Option<unsafe extern "C" fn()>,
    read_reg: Option<ReadRegFn>,
}
impl Drop for Link {
    fn drop(&mut self) {
        // The library remains loaded until after the handle is closed.
        unsafe { (self.close)() }
        let _ = ACTIVE_JLINK_SERIAL.compare_exchange(
            self.serial,
            0,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }
}

fn sanitize_device(device: &str) -> String {
    let clean: String = device
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    if clean.is_empty() {
        "STM32F407IG".into()
    } else {
        clean
    }
}

impl Link {
    fn open(serial: u32, device: &str, speed_khz: u32) -> Result<Self, String> {
        // Signatures follow the SEGGER JLinkARM API used by the existing backend.
        // Load every entry point before opening, then use Drop on all error paths.
        unsafe {
            let lib = load_jlink_library()?;
            macro_rules! api {
                ($name:literal,$ty:ty) => {
                    *lib.get::<$ty>(concat!("JLINKARM_", $name).as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            let select = api!("EMU_SelectByUSBSN", unsafe extern "C" fn(u32) -> i32);
            let open = api!("Open", unsafe extern "C" fn() -> *const c_char);
            let close = api!("Close", unsafe extern "C" fn());
            let tif = api!("TIF_Select", unsafe extern "C" fn(i32) -> i32);
            let speed = api!("SetSpeed", unsafe extern "C" fn(u32));
            let command = api!(
                "ExecCommand",
                unsafe extern "C" fn(*const c_char, *mut c_char, i32) -> i32
            );
            let connect = api!("Connect", unsafe extern "C" fn() -> i32);
            let read = api!("ReadMemEx", ReadFn);
            let write = api!("WriteMem", WriteFn);
            let halt = api!("Halt", unsafe extern "C" fn() -> i8);
            let go = api!("Go", unsafe extern "C" fn());
            let reset = api!("Reset", unsafe extern "C" fn() -> i32);
            let reset_no_halt = lib
                .get::<unsafe extern "C" fn()>(b"JLINKARM_ResetNoHalt")
                .ok()
                .map(|s| *s);
            let read_reg = lib.get::<ReadRegFn>(b"JLINKARM_ReadReg").ok().map(|s| *s);

            if select(serial) < 0 {
                return Err("J-Link serial not found".into());
            }
            let error = open();
            let link = Self {
                _library: lib,
                hss: OnceLock::new(),
                serial,
                close,
                read,
                write,
                halt,
                go,
                reset,
                reset_no_halt,
                read_reg,
            };
            ACTIVE_JLINK_SERIAL.store(serial, Ordering::Relaxed);
            if !error.is_null() {
                return Err("J-Link open failed".into());
            }
            if tif(1) != 0 {
                return Err("SWD unavailable".into());
            }
            let dev = sanitize_device(device);
            let cmd = CString::new(format!("Device = {dev}")).map_err(|e| e.to_string())?;
            let mut msg = [0 as c_char; 512];
            if command(cmd.as_ptr(), msg.as_mut_ptr(), 512) < 0 || msg[0] != 0 {
                return Err(format!("J-Link rejected target selection ({dev})"));
            }
            let khz = speed_khz.clamp(100, 12000);
            speed(khz);
            if connect() < 0 {
                return Err("J-Link attach failed".into());
            }
            // Re-apply SWD speed after Connect (matching HANDOVER §3 #6 fix).
            speed(khz);
            if dev.eq_ignore_ascii_case("STM32F407IG") {
                let mut id = [0; 4];
                link.read_exact(0xe0042000, &mut id)?;
                if u32::from_le_bytes(id) & 0xfff != 0x413 {
                    return Err("unexpected DBGMCU ID".into());
                }
            }
            Ok(link)
        }
    }
    fn read_exact(&self, address: u32, out: &mut [u8]) -> Result<(), String> {
        let len = u32::try_from(out.len()).map_err(|e| e.to_string())?;
        let access = if address.is_multiple_of(4) && len.is_multiple_of(4) {
            4
        } else {
            0
        };
        // ReadMemEx takes a byte count, including for 32-bit accesses.
        let n = unsafe { (self.read)(address, len, out.as_mut_ptr(), access) };
        if n as usize != out.len() {
            return Err(format!("J-Link read at {address:#x}: {n}/{len}"));
        }
        Ok(())
    }
    fn write_exact(&self, address: u32, data: &[u8]) -> Result<(), String> {
        let len = u32::try_from(data.len()).map_err(|e| e.to_string())?;
        let n = unsafe { (self.write)(address, len, data.as_ptr()) };
        if n < 0 {
            return Err(format!("J-Link write at {address:#x} failed ({n})"));
        }
        Ok(())
    }
    fn handle_op(&self, op: ProbeOp) {
        match op {
            ProbeOp::ReadMem { addr, len, reply } => {
                let mut buf = vec![0u8; len.clamp(1, 4096)];
                let res = self.read_exact(addr, &mut buf).map(|_| buf);
                let _ = reply.send(res);
            }
            ProbeOp::ReadMemAsync { addr, len, done } => {
                let mut buf = vec![0u8; len.clamp(1, 4096)];
                let res = self.read_exact(addr, &mut buf).map(|_| buf);
                done(res);
            }
            ProbeOp::WriteMem { addr, data, reply } => {
                let _ = reply.send(self.write_exact(addr, &data));
            }
            ProbeOp::Halt { reply } => {
                let rc = unsafe { (self.halt)() };
                let _ = reply.send(if rc >= 0 {
                    Ok(())
                } else {
                    Err(format!("J-Link halt failed ({rc})"))
                });
            }
            ProbeOp::Resume { reply } => {
                unsafe { (self.go)() };
                let _ = reply.send(Ok(()));
            }
            ProbeOp::Reset { halt, reply } => {
                let res = if !halt {
                    if let Some(rnh) = self.reset_no_halt {
                        unsafe { rnh() };
                        Ok(())
                    } else {
                        let rc = unsafe { (self.reset)() };
                        if rc >= 0 {
                            unsafe { (self.go)() };
                            Ok(())
                        } else {
                            Err(format!("J-Link reset failed ({rc})"))
                        }
                    }
                } else {
                    let rc = unsafe { (self.reset)() };
                    if rc >= 0 {
                        Ok(())
                    } else {
                        Err(format!("J-Link reset-halt failed ({rc})"))
                    }
                };
                let _ = reply.send(res);
            }
            ProbeOp::ReadCoreRegs { reply } => {
                let Some(read_reg) = self.read_reg else {
                    let _ = reply.send(Err("JLINKARM_ReadReg unavailable".into()));
                    return;
                };
                // ARM Cortex-M J-Link register indices: 0..12=R0..R12, 13=SP, 14=LR, 15=PC, 16=xPSR, 17=MSP, 18=PSP
                let mapping = [
                    (0u32, "R0"),
                    (1, "R1"),
                    (2, "R2"),
                    (3, "R3"),
                    (12, "R12"),
                    (13, "SP"),
                    (14, "LR"),
                    (15, "PC"),
                    (16, "xPSR"),
                    (17, "MSP"),
                    (18, "PSP"),
                ];
                let regs: Vec<(String, u32)> = mapping
                    .iter()
                    .map(|&(idx, name)| (name.to_owned(), unsafe { read_reg(idx) }))
                    .collect();
                let _ = reply.send(Ok(regs));
            }
        }
    }
}

fn resolve_serial(serial: &str) -> Result<u32, String> {
    let trimmed = serial.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        let probes: serde_json::Value =
            serde_json::from_str(&discover_probes()).unwrap_or_default();
        if let Some(sn) = probes
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|p| p["serial"].as_str()?.trim().parse::<u32>().ok())
            .filter(|&s| s > 0)
        {
            return Ok(sn);
        }
        return Err("未检测到 USB J-Link，请在目标配置中切换模拟模式或输入序列号".into());
    }
    trimmed
        .parse::<u32>()
        .ok()
        .filter(|&s| s > 0)
        .ok_or_else(|| "需要有效的 J-Link USB 序列号".to_owned())
}

pub(crate) fn routed(
    serial: &str,
    device: &str,
    speed: u32,
) -> Result<crate::probes::Driver, String> {
    let sn = resolve_serial(serial)?;
    if ACTIVE_JLINK_SERIAL.load(Ordering::Relaxed) != 0 {
        return Err("J-Link 已被占用".into());
    }
    Ok(Box::new(Link::open(sn, &sanitize_device(device), speed)?))
}
impl Link {
    fn routed_op<T>(
        &self,
        op: impl FnOnce(std::sync::mpsc::Sender<Result<T, String>>) -> ProbeOp,
    ) -> Result<T, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.handle_op(op(tx));
        rx.recv().map_err(|e| e.to_string())?
    }
}
impl crate::probes::Backend for Link {
    fn read(&mut self, a: u32, b: &mut [u8]) -> Result<(), String> {
        self.read_exact(a, b)
    }
    fn write(&mut self, a: u32, b: &[u8]) -> Result<(), String> {
        self.write_exact(a, b)
    }
    fn halt(&mut self) -> Result<(), String> {
        self.routed_op(|reply| ProbeOp::Halt { reply })
    }
    fn resume(&mut self) -> Result<(), String> {
        self.routed_op(|reply| ProbeOp::Resume { reply })
    }
    fn reset(&mut self, halt: bool) -> Result<(), String> {
        self.routed_op(|reply| ProbeOp::Reset { halt, reply })
    }
    fn registers(&mut self) -> Result<Vec<(String, u32)>, String> {
        self.routed_op(|reply| ProbeOp::ReadCoreRegs { reply })
    }
}

pub fn validate(plan: &Plan, serial: &str) -> Result<u32, String> {
    plan.validate_swd()?;
    serial
        .parse::<u32>()
        .ok()
        .filter(|s| *s > 0)
        .ok_or_else(|| "expected numeric J-Link serial".to_owned())
}

pub struct DynamicConfig<'a> {
    pub serial: &'a str,
    pub device: &'a str,
    pub speed_khz: u32,
    pub poll_ms: f64,
    pub adaptive_pace: bool,
    pub start_running: bool,
    pub prefer_hss: bool,
}

/// Connect a live single-window J-Link stream whose watch `Plan` can be hot-swapped while connected.
pub fn connect_dynamic(
    active_plan: Plan,
    plan_slot: Arc<PlanSlot>,
    cfg: DynamicConfig<'_>,
) -> Result<Stream, String> {
    let sn = resolve_serial(cfg.serial)?;
    let dev = sanitize_device(cfg.device);
    let khz = cfg.speed_khz.clamp(100, 50000);
    // Open synchronously before returning so connection errors surface immediately in the UI.
    let link = Link::open(sn, &dev, khz)?;
    let poll = cfg.poll_ms.clamp(0.1, 5000.);
    let prefer = cfg.prefer_hss;
    Ok(Stream::with_sampler(
        move |active| {
            Ok(JLinkSampler::new(
                link,
                active_plan,
                plan_slot,
                prefer,
                active,
            ))
        },
        !(cfg.adaptive_pace && poll <= 0.15),
        true,
        poll,
        cfg.start_running,
    ))
}

pub fn monitor(plan: Plan, serial: &str) -> Result<Recording, String> {
    let serial = validate(&plan, serial)?;
    let names = plan.names.clone();
    let config = serde_json::from_str::<serde_json::Value>(&crate::config::load_ui_config())
        .unwrap_or_default();
    let prefer = config["config"]["prefer_hss"].as_bool().unwrap_or(true);
    let poll = config["config"]["default_poll_ms"]
        .as_f64()
        .unwrap_or(0.5)
        .clamp(0.1, 5000.);
    let stream = Stream::with_sampler(
        move |active| {
            let link = Link::open(serial, &plan.device, 4000)?;
            Ok(JLinkSampler::new(
                link,
                plan,
                PlanSlot::new(),
                prefer,
                active,
            ))
        },
        false,
        true,
        poll,
        true,
    );
    Ok(Recording::streaming(names, stream))
}

#[test]
fn preflight_checks_serial_and_target_without_opening_usb() {
    let input = serde_json::json!({"profile":{"target":{"device":"STM32F407IG"},"watch":[{"name":"x","addr":536870912,"size":4,"dtype":"u32"}]},"symbols":[{"name":"x","addr":"0x20000000","size":4,"dtype":"u32"}]});
    let mut plan = Plan::project(&input.to_string()).unwrap();
    assert_eq!(validate(&plan, "00001234").unwrap(), 1234);
    for serial in ["", "0", "-1", "4294967296", "demo"] {
        assert!(validate(&plan, serial).is_err());
    }
    plan.device = "STM32F103".into();
    assert!(validate(&plan, "1234").is_err());
    plan.device = "STM32F407IG".into();
    plan.regions[0].address = 0x2001fffe;
    assert!(validate(&plan, "1234").is_err());
}

#[test]
#[ignore = "requires connected SEGGER J-Link + STM32F407IG HeavyEngineer_Gimbal target"]
fn real_hardware_readonly_smoke() {
    let probes: serde_json::Value = serde_json::from_str(&discover_probes()).unwrap();
    let arr = probes.as_array().expect("probes array");
    assert!(!arr.is_empty(), "expected at least one connected J-Link");
    let serial = arr[0]["serial"].as_str().unwrap().to_owned();
    eprintln!("Discovered probe: {}", arr[0]);

    let elf_path = std::env::var("LIVEDEBUG_TEST_ELF").unwrap_or_else(|_| {
        "/home/oxide/桌面/DTS2027-HeavyEngineer/HeavyEngineer_Gimbal/Debug/HeavyEngineer_Gimbal.elf"
            .into()
    });
    let loaded = crate::project::load(std::path::Path::new(&elf_path)).expect("load ELF");
    let mut doc: serde_json::Value = serde_json::from_str(&loaded).unwrap();
    let syms = doc["symbols"].as_array().unwrap().clone();
    let wanted: Vec<_> = ["uwTick", "CYCCNT_LAST", "SysTick_Cnt"]
        .into_iter()
        .filter_map(|name| {
            syms.iter().find(|s| {
                s["name"].as_str() == Some(name) && !s["member"].as_bool().unwrap_or(false)
            })
        })
        .cloned()
        .collect();
    assert!(!wanted.is_empty(), "expected uwTick or similar symbol in ELF");
    doc["profile"]["target"]["device"] = serde_json::json!("STM32F407IG");
    doc["profile"]["watch"] = serde_json::json!(wanted
        .iter()
        .map(|s| serde_json::json!({
            "name": s["name"],
            "addr": s["addr"],
            "size": s["size"],
            "dtype": s["dtype"],
            "count": 1,
        }))
        .collect::<Vec<_>>());

    let plan = Plan::project(&doc.to_string()).expect("build watch plan");
    let mut rec = monitor(plan, &serial).expect("open J-Link monitor");
    assert!(rec.is_hardware());
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(450);
    while std::time::Instant::now() < deadline {
        let err = rec.pump();
        assert!(err.is_empty(), "stream error: {err}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let hz = rec.rate();
    let mid = rec.at(0, 0.6);
    let last = rec.at(0, 1.0);
    eprintln!(
        "Hardware SWD rate={hz:.1} Hz, {} mid={mid} last={last}",
        rec.names()[0]
    );
    assert!(hz > 10.0, "expected >10 Hz sampling, got {hz}");
    assert!(
        mid.is_finite() && last.is_finite() && last >= mid,
        "expected monotonic tick: {mid} -> {last}"
    );

    // Non-invasive SVD read: RCC.CR (0x40023800), RCC.CFGR (0x40023808)
    let svd_json = rec.read_svd_registers("[1073887232,1073887240]");
    let svd_map: serde_json::Value = serde_json::from_str(&svd_json).unwrap();
    let rcc_cr = svd_map["1073887232"].as_u64().expect("RCC.CR read") as u32;
    let rcc_cfgr = svd_map["1073887240"].as_u64().expect("RCC.CFGR read") as u32;
    eprintln!("Real RCC.CR=0x{rcc_cr:08X} RCC.CFGR=0x{rcc_cfgr:08X}");
    assert_ne!(rcc_cr, 0, "RCC.CR should be non-zero on running STM32F407");

    // Real SRAM Memory Hex Dump read (0x20000000, 256 B)
    let mem: serde_json::Value =
        serde_json::from_str(&rec.read_memory_page(0x2000_0000, 256, 4, "")).unwrap();
    assert_eq!(mem["ok"], true);
    assert_eq!(mem["page_size"], 256);
    assert_eq!(mem["rows"].as_array().unwrap().len(), 16);

    // Non-invasive SCB HardFault check (allow_halt = false -> never pauses target!)
    let fault: serde_json::Value = serde_json::from_str(&rec.diagnose_live_fault(
        &elf_path,
        &elf_path,
        "STM32F407IG",
        "healthy",
        false,
    ))
    .unwrap();
    eprintln!("Real SCB Fault check: summary={}, vect={}", fault["summary"], fault["vect_name"]);
    assert_eq!(fault["ok"], true);
    assert_eq!(fault["in_fault"], false);
    drop(rec);

    // Verify 10,000 Hz (poll_ms = 0.10, adaptive_pace = true) unpaced max-rate UI latency:
    // swd_blocks() & read_raw_hex() must NEVER stall the UI thread while J-Link runs flat-out.
    let mut live_rec = Recording::default();
    live_rec.set_prefer_hss(true);
    let chs = live_rec
        .connect_in_place(
            &format!("jlink:{serial}"),
            &doc.to_string(),
            4000,
            0.10,
            true,
            true,
        )
        .expect("connect_in_place 10kHz");
    assert!(!chs.is_empty());
    let mut max_ui_frame_ms = 0.0_f64;
    let mut got_hex = String::new();
    let mut saw_hss = false;
    for tick in 0..45 {
        let t0 = std::time::Instant::now();
        let err = live_rec.pump();
        assert!(err.is_empty(), "10kHz pump error: {err}");
        saw_hss |= live_rec.hss_active();
        let blks = live_rec.swd_blocks();
        assert!(blks >= 1);
        let hex = live_rec.read_raw_hex(0x2000_0000, 8);
        if !hex.is_empty() {
            got_hex = hex;
        }
        for i in 0..chs.len() {
            let _ = live_rec.bounds(i, 1.0, 0.0, false);
            let _ = live_rec.scaled_points(i, 1440, 1.0, 0.0, &[-10.0, 10.0]);
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        if tick >= 2 {
            max_ui_frame_ms = max_ui_frame_ms.max(elapsed_ms);
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    let hz_10k = live_rec.rate();
    eprintln!(
        "10kHz hardware UI loop: rate={hz_10k:.1} Hz, hss_active={saw_hss}, max_ui_frame={max_ui_frame_ms:.3} ms, async_hex={got_hex}"
    );
    assert!(hz_10k > 500.0, "expected high-speed SWD sampling, got {hz_10k}");
    assert!(
        max_ui_frame_ms < 5.0,
        "UI frame must not stall during 10kHz sampling, got {max_ui_frame_ms:.3} ms"
    );
    assert_eq!(got_hex.len(), 16, "async HUD hex cache must populate cleanly");
    live_rec.set_live_pace(5.0, false);
    let start = std::time::Instant::now();
    live_rec.disconnect_from_ui();
    let ui = start.elapsed();
    assert!(!live_rec.live());
    while live_rec.disconnect_pending() {
        assert!(start.elapsed().as_secs() < 5, "J-Link did not close");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(live_rec.finish_disconnect(), "");
    assert_eq!(ACTIVE_JLINK_SERIAL.load(Ordering::Relaxed), 0);
    eprintln!("J-Link disconnect UI={ui:?}, released in {:?}", start.elapsed());
}

#[test]
#[ignore = "requires connected SEGGER J-Link + STM32F407IG target (pure read-only benchmark)"]
fn live_jlink_readonly_benchmark() {
    let probes: serde_json::Value = serde_json::from_str(&discover_probes()).unwrap();
    let arr = probes.as_array().expect("probes array");
    assert!(!arr.is_empty(), "expected at least one connected J-Link");
    let serial_str = arr[0]["serial"].as_str().unwrap().to_owned();
    let serial: u32 = serial_str.parse().expect("numeric serial");
    println!("Discovered probe: {}", arr[0]);

    let link = Link::open(serial, "STM32F407IG", 4000).expect("J-Link open 4000 kHz");
    let mut id_buf = [0u8; 4];
    link.read_exact(0xE004_2000, &mut id_buf).unwrap();
    println!("DBGMCU_IDCODE = 0x{:08x}", u32::from_le_bytes(id_buf));
    let mut tbuf = [0u8; 4];
    link.read_exact(0x2000_0994, &mut tbuf).unwrap();
    let tick0 = u32::from_le_bytes(tbuf);
    std::thread::sleep(std::time::Duration::from_millis(20));
    link.read_exact(0x2000_0994, &mut tbuf).unwrap();
    let tick1 = u32::from_le_bytes(tbuf);
    println!("uwTick: {tick0} -> {tick1} (delta={})", tick1.wrapping_sub(tick0));
    assert!(tick1.wrapping_sub(tick0) >= 5, "uwTick did not advance");

    let scenarios: Vec<(&str, Vec<(u32, usize)>)> = vec![
        ("1ch (4B)", vec![(0x2000_0994, 4)]),
        ("4ch contig (16B)", vec![(0x2000_0990, 16)]),
        ("16ch contig (64B)", vec![(0x2000_0980, 64)]),
        ("64ch contig (256B)", vec![(0x2000_0900, 256)]),
        ("4ch dispersed", (0..4).map(|i| (0x2000_0900 + i * 0x40, 4)).collect()),
        ("16ch dispersed", (0..16).map(|i| (0x2000_0900 + i * 0x40, 4)).collect()),
    ];
    for (label, blocks) in &scenarios {
        let mut bufs: Vec<Vec<u8>> = blocks.iter().map(|&(_, len)| vec![0u8; len]).collect();
        for (&(addr, _), buf) in blocks.iter().zip(bufs.iter_mut()) {
            link.read_exact(addr, buf).unwrap();
        }
        let n = 400usize;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            for (&(addr, _), buf) in blocks.iter().zip(bufs.iter_mut()) {
                link.read_exact(addr, buf).unwrap();
            }
        }
        let dt = t0.elapsed().as_secs_f64();
        println!(
            "{label:<20} {:9.1} Hz  ({:.3} ms/poll)",
            n as f64 / dt,
            dt * 1000.0 / n as f64
        );
    }
    drop(link);
}

const JLINK_HSS_FLAG_TIMESTAMP_US: i32 = 1;

#[repr(C)]
#[derive(Default)]
struct HssMemBlockDesc {
    addr: u32,
    num_bytes: u32,
    flags: u32,
    dummy: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct HssCaps {
    max_blocks: u32,
    max_freq: u32,
    caps: u32,
    dummy: [u32; 5],
}
const _: () = assert!(size_of::<HssMemBlockDesc>() == 16 && size_of::<HssCaps>() == 32);

struct HssApi {
    caps: unsafe extern "C" fn(*mut HssCaps) -> i32,
    start: unsafe extern "C" fn(*const HssMemBlockDesc, i32, i32, i32) -> i32,
    stop: unsafe extern "C" fn() -> i32,
    read: unsafe extern "C" fn(*mut u8, u32) -> i32,
    max_mem: Option<unsafe extern "C" fn() -> i32>,
}

impl Link {
    fn hss_api(&self) -> Option<&HssApi> {
        // All pointers are owned by the Link retaining the loaded library.
        self.hss
            .get_or_init(|| unsafe {
                let lib = &self._library;
                Some(HssApi {
                    caps: *lib.get(b"JLINK_HSS_GetCaps").ok()?,
                    start: *lib.get(b"JLINK_HSS_Start").ok()?,
                    stop: *lib.get(b"JLINK_HSS_Stop").ok()?,
                    read: *lib.get(b"JLINK_HSS_Read").ok()?,
                    max_mem: lib.get(b"JLINKARM_EMU_GetMaxMemBlock").ok().map(|s| *s),
                })
            })
            .as_ref()
    }
}

trait Probe {
    fn caps(&mut self) -> Option<HssCaps>;
    fn start(&mut self, blocks: &[HssMemBlockDesc], period: u32) -> i32;
    fn read(&mut self, buf: &mut [u8]) -> i32;
    fn stop(&mut self);
    fn swd(&mut self, addr: u32, buf: &mut [u8]) -> Result<(), String>;
    fn op(&mut self, op: ProbeOp);
}

impl Probe for Link {
    fn caps(&mut self) -> Option<HssCaps> {
        let api = self.hss_api()?;
        let mut caps = HssCaps::default();
        (unsafe { (api.caps)(&mut caps) } >= 0).then_some(caps)
    }
    fn start(&mut self, blocks: &[HssMemBlockDesc], period: u32) -> i32 {
        let api = self.hss_api().unwrap();
        unsafe {
            if api.max_mem.is_some_and(|f| (0..4096).contains(&f())) {
                return -2;
            }
            (api.start)(
                blocks.as_ptr(),
                blocks.len() as i32,
                period as i32,
                JLINK_HSS_FLAG_TIMESTAMP_US,
            )
        }
    }
    fn read(&mut self, buf: &mut [u8]) -> i32 {
        unsafe { (self.hss_api().unwrap().read)(buf.as_mut_ptr(), buf.len() as u32) }
    }
    fn stop(&mut self) {
        unsafe {
            (self.hss_api().unwrap().stop)();
        }
    }
    fn swd(&mut self, addr: u32, buf: &mut [u8]) -> Result<(), String> {
        self.read_exact(addr, buf)
    }
    fn op(&mut self, op: ProbeOp) {
        self.handle_op(op);
    }
}

struct HssSession {
    plan: Plan,
    blocks: Vec<HssMemBlockDesc>,
    period: u32,
    stride: usize,
    buf: Vec<u8>,
    remainder: usize,
    anchor: f64,
    prev: Option<u32>,
    elapsed_us: u64,
    glitches: u32,
    progress: Instant,
    last_data: Instant,
    rate_start: Instant,
    samples: usize,
}

impl HssSession {
    fn prepare(plan: &Plan, caps: HssCaps, poll_ms: f64, anchor: f64) -> Option<Self> {
        let limit = match caps.max_blocks {
            1..=128 => caps.max_blocks as usize,
            _ => 16,
        };
        let freq = caps.max_freq;
        let mut period = (poll_ms * 1000.).round().max(10.) as u32;
        if freq > 0 {
            if 1000. / poll_ms > freq as f64 * 1.05 {
                return None;
            }
            period = period.max(1_000_000u32.div_ceil(freq));
        }
        let plan = plan.hss_plan(limit);
        let layout = plan.hss_blocks();
        if layout.is_empty()
            || layout.len() > limit
            || ((1..=1000).contains(&freq) && layout.len() > 1)
        {
            return None;
        }
        let stride = 4 + layout.iter().map(|b| b.len).sum::<usize>();
        let blocks = layout
            .iter()
            .map(|b| HssMemBlockDesc {
                addr: b.start,
                num_bytes: b.len as u32,
                ..Default::default()
            })
            .collect();
        let now = Instant::now();
        Some(Self {
            plan,
            blocks,
            period,
            stride,
            buf: vec![0; 8192.max(stride * 512) + stride],
            remainder: 0,
            anchor,
            prev: None,
            elapsed_us: 0,
            glitches: 0,
            progress: now,
            last_data: now,
            rate_start: now,
            samples: 0,
        })
    }

    fn drain(&mut self, probe: &mut impl Probe) -> Result<Vec<(f64, Vec<f64>)>, ()> {
        let size = self.buf.len() - self.stride;
        let n = probe.read(&mut self.buf[self.remainder..][..size]);
        if n < 0 || n as usize > size {
            return Err(());
        }
        let now = Instant::now();
        let total = self.remainder + n as usize;
        self.remainder = total % self.stride;
        let full = total - self.remainder;
        let wall = now.duration_since(self.progress).as_micros() as u64;
        let step = self.period as u64;
        let plausible = 50_000.max(step * 8).max(wall + 40_000);
        let mut batch = Vec::with_capacity(full / self.stride);
        for record in self.buf[..full].chunks_exact(self.stride) {
            let ts = u32::from_le_bytes(record[..4].try_into().unwrap());
            if let Some(prev) = self.prev.replace(ts) {
                let delta = ts.wrapping_sub(prev) as u64;
                if delta >= 0x8000_0000
                    || delta > (wall + 5_000_000).max(60_000_000)
                    || delta > plausible
                {
                    if delta < 0x8000_0000 && delta > plausible {
                        self.glitches += 1;
                        if self.glitches >= 5 {
                            return Err(());
                        } // reject entire batch
                    }
                    self.elapsed_us += step;
                } else if delta == 0 {
                    if now.duration_since(self.progress) >= Duration::from_millis(50) {
                        self.elapsed_us += step;
                    }
                } else {
                    self.elapsed_us += delta;
                }
                if delta != 0 {
                    self.progress = now;
                }
            } else {
                self.progress = now;
            }
            let t = self.anchor + self.elapsed_us as f64 * 1e-6;
            batch.push((
                t,
                self.plan.unpack_hss_payload(&record[4..]).map_err(|_| ())?,
            ));
        }
        self.buf.copy_within(full..total, 0);
        Ok(batch)
    }
    fn too_slow(&mut self, now: Instant, count: usize) -> bool {
        self.last_data = now;
        self.samples += count;
        let elapsed = now.duration_since(self.rate_start).as_secs_f64();
        if elapsed < 0.6 {
            return false;
        }
        let hz = self.samples as f64 / elapsed;
        self.samples = 0;
        self.rate_start = now;
        let target = 1e6 / self.period as f64;
        target >= 400. && hz < (target * 0.35).max(150.)
    }
}

struct JLinkSampler<P: Probe> {
    probe: P,
    plan: Plan,
    slot: Arc<PlanSlot>,
    prefer: bool,
    active: Arc<AtomicBool>,
    caps: Option<Option<HssCaps>>,
    session: Option<HssSession>,
    disabled: bool,
    retried: bool,
}

impl<P: Probe> JLinkSampler<P> {
    fn new(
        probe: P,
        plan: Plan,
        slot: Arc<PlanSlot>,
        prefer: bool,
        active: Arc<AtomicBool>,
    ) -> Self {
        Self {
            probe,
            plan,
            slot,
            prefer,
            active,
            caps: None,
            session: None,
            disabled: false,
            retried: false,
        }
    }
    fn stop(&mut self) {
        if self.session.is_some() {
            self.probe.stop();
            self.active.store(false, Ordering::Release);
            self.session = None;
        }
    }
    fn begin(&mut self, poll_ms: f64, anchor: f64) -> bool {
        let Some(caps) = *self.caps.get_or_insert_with(|| self.probe.caps()) else {
            return false;
        };
        let Some(mut session) = HssSession::prepare(&self.plan, caps, poll_ms, anchor) else {
            return false;
        };
        if self.probe.start(&session.blocks, session.period) < 0 {
            return false;
        }
        session.last_data = Instant::now();
        session.rate_start = session.last_data;
        session.progress = session.last_data;
        self.session = Some(session);
        self.active.store(true, Ordering::Release);
        true
    }
}

impl<P: Probe> Drop for JLinkSampler<P> {
    fn drop(&mut self) {
        self.stop();
    }
}

impl<P: Probe> Sampler for JLinkSampler<P> {
    fn interrupt(&mut self, new_run: bool) {
        self.stop();
        self.retried = false;
        self.disabled = false;
        if new_run {
            self.caps = None;
        }
    }
    fn prefer_hss(&mut self, prefer: bool) {
        if self.prefer != prefer {
            self.interrupt(false);
            self.prefer = prefer;
        }
    }
    fn op(&mut self, op: ProbeOp) {
        // Like Python, plain RTT/memory transactions are serialized between reads.
        // Core control and register access must first release the sampling engine.
        if !matches!(
            op,
            ProbeOp::ReadMem { .. } | ProbeOp::ReadMemAsync { .. } | ProbeOp::WriteMem { .. }
        ) {
            self.stop();
        }
        self.probe.op(op);
    }
    fn poll(&mut self, t: f64, poll_ms: f64, last: f64) -> Result<Samples, String> {
        if self.slot.dirty.load(Ordering::Acquire) {
            self.interrupt(false);
            self.slot.poll_into(&mut self.plan);
        }
        if self.plan.regions.is_empty() {
            return Ok(Samples::Wait(Duration::from_millis(8)));
        }
        if self.prefer && !self.disabled && self.session.is_none() && !self.plan.has_dynamic() {
            self.disabled = !self.begin(poll_ms, t.max(last + 1e-6));
        }
        if let Some(session) = &mut self.session {
            let result = session.drain(&mut self.probe);
            let now = Instant::now();
            match result {
                Ok(batch) if !batch.is_empty() => {
                    self.retried = false;
                    if session.too_slow(now, batch.len()) {
                        self.stop();
                        self.disabled = true;
                    }
                    return Ok(Samples::Batch(batch));
                }
                Ok(_) => {
                    let timeout = (poll_ms * 0.004).clamp(0.12, 8.);
                    if now.duration_since(session.last_data).as_secs_f64() < timeout {
                        return Ok(Samples::Wait(Duration::from_secs_f64(
                            (poll_ms * 0.0005).clamp(0.001, 0.004),
                        )));
                    }
                    self.stop();
                    if !self.retried {
                        self.retried = true;
                        return Ok(Samples::Wait(Duration::ZERO));
                    }
                }
                Err(()) => self.stop(),
            }
            self.disabled = true;
        }
        self.plan
            .sample_coalesced(|a, b| self.probe.swd(a, b))
            .map(Samples::Single)
    }
}

#[cfg(test)]
mod hss_tests {
    use super::*;
    use std::collections::VecDeque;

    fn plan() -> Plan {
        let vars = json!([
            {"name":"float","addr":0x20000100,"size":4,"dtype":"f32"},
            {"name":"bits","addr":0x20000000,"size":4,"dtype":"i32","bit_size":4,"bit_offset":4}
        ]);
        let mut symbols = vars.clone();
        symbols[0]["addr"] = json!("0x20000100");
        symbols[1]["addr"] = json!("0x20000000");
        Plan::project(
            &json!({"profile":{"target":{"device":"STM32F407IG"},"watch":vars},"symbols":symbols})
                .to_string(),
        )
        .unwrap()
    }

    fn record(ts: u32) -> Vec<u8> {
        [
            ts.to_le_bytes(),
            0xd0u32.to_le_bytes(),
            1.5f32.to_le_bytes(),
        ]
        .concat()
    }

    #[derive(Default)]
    struct Fake {
        events: Arc<Mutex<Vec<&'static str>>>,
        chunks: VecDeque<Vec<u8>>,
        error: i32,
        read_error: bool,
        unsupported: bool,
        running: bool,
    }
    impl Fake {
        fn log(&self, event: &'static str) {
            self.events.lock().unwrap().push(event);
        }
    }
    impl Probe for Fake {
        fn caps(&mut self) -> Option<HssCaps> {
            self.log("caps");
            (!self.unsupported).then(HssCaps::default)
        }
        fn start(&mut self, blocks: &[HssMemBlockDesc], period: u32) -> i32 {
            assert!(!self.running);
            assert!(period >= 10);
            assert_eq!(blocks.len(), 2);
            assert_eq!((blocks[0].addr, blocks[1].addr), (0x20000000, 0x20000100));
            assert!(blocks
                .iter()
                .all(|b| b.num_bytes == 4 && b.flags == 0 && b.dummy == 0));
            self.log("start");
            self.running = self.error >= 0;
            self.error
        }
        fn read(&mut self, buf: &mut [u8]) -> i32 {
            assert!(self.running);
            if self.read_error {
                return -1;
            }
            let chunk = self.chunks.pop_front().unwrap_or_default();
            buf[..chunk.len()].copy_from_slice(&chunk);
            chunk.len() as i32
        }
        fn stop(&mut self) {
            assert!(self.running);
            self.running = false;
            self.log("stop");
        }
        fn swd(&mut self, addr: u32, b: &mut [u8]) -> Result<(), String> {
            assert!(!self.running);
            b.copy_from_slice(if addr == 0x20000000 {
                &[0xd0, 0, 0, 0]
            } else {
                &[0, 0, 192, 63]
            });
            Ok(())
        }
        fn op(&mut self, op: ProbeOp) {
            assert!(!self.running);
            match op {
                ProbeOp::Halt { reply }
                | ProbeOp::Reset { reply, .. }
                | ProbeOp::Resume { reply } => {
                    self.log("core");
                    reply.send(Ok(())).unwrap();
                }
                _ => panic!("unexpected operation"),
            }
        }
    }

    fn sampler() -> JLinkSampler<Fake> {
        JLinkSampler::new(
            Fake::default(),
            plan(),
            PlanSlot::new(),
            true,
            Arc::default(),
        )
    }
    #[test]
    fn layout_split_records_wrap_and_decode_like_swd() {
        assert_eq!(size_of::<HssCaps>(), 32);
        assert_eq!(size_of::<HssMemBlockDesc>(), 16);
        let mut s = sampler();
        let expected = s.plan.sample_coalesced(|a, b| s.probe.swd(a, b)).unwrap();
        assert_eq!(expected, [1.5, -3.]);
        let bytes = [record(u32::MAX - 9), record(10), record(510)].concat();
        s.probe.chunks.extend([
            bytes[..2].to_vec(),
            bytes[2..17].to_vec(),
            bytes[17..].to_vec(),
        ]);
        assert!(matches!(s.poll(1., 0.5, 3.).unwrap(), Samples::Wait(_)));
        let Samples::Batch(a) = s.poll(1., 0.5, 3.).unwrap() else {
            panic!()
        };
        let Samples::Batch(b) = s.poll(1., 0.5, 3.).unwrap() else {
            panic!()
        };
        assert_eq!((a.len(), b.len()), (1, 2));
        for ((t, v), goal) in a.iter().chain(&b).zip([3.000001, 3.000021, 3.000521]) {
            assert_eq!(v, &expected);
            assert!((t - goal).abs() < 1e-10);
        }
        assert!(s.plan.unpack_hss_payload(&[0; 7]).is_err());
        assert!(s.plan.unpack_hss_payload(&[0; 9]).is_err());
    }

    #[test]
    fn caps_frequency_and_wider_merge() {
        let mut p = plan();
        let mut caps = HssCaps {
            max_blocks: 1,
            max_freq: 1000,
            ..Default::default()
        };
        assert!(HssSession::prepare(&p, caps, 0.5, 0.).is_none());
        let mut session = HssSession::prepare(&p, caps, 0.96, 0.).unwrap();
        assert_eq!(session.period, 1000);
        assert_eq!(session.stride, 264);
        let mut data = vec![0; 260];
        data[0] = 0xd0;
        data[256..].copy_from_slice(&1.5f32.to_le_bytes());
        assert_eq!(session.plan.unpack_hss_payload(&data).unwrap(), [1.5, -3.]);
        assert_eq!(p.hss_blocks().len(), 2);
        caps.max_blocks = 2;
        assert!(HssSession::prepare(&p, caps, 1., 0.).is_none());
        p.regions[0].address += 4096;
        p.rebuild_blocks();
        caps.max_blocks = 1;
        caps.max_freq = 0;
        assert!(HssSession::prepare(&p, caps, 1., 0.).is_none());
    }

    #[test]
    fn unsupported_dynamic_disabled_or_failed_start_stay_on_swd() {
        for case in 0..5 {
            let mut s = sampler();
            match case {
                0 => s.prefer_hss(false),
                1 => {
                    s.plan.regions[0].deref_offsets.push(4);
                    s.plan.rebuild_blocks();
                }
                2 => s.probe.unsupported = true,
                3 => s.probe.error = -4,
                _ => s.probe.error = -3,
            }
            for _ in 0..2 {
                assert!(matches!(s.poll(1., 0.5, 0.).unwrap(), Samples::Single(_)));
            }
            let events = s.probe.events.lock().unwrap();
            match case {
                0 | 1 => assert!(events.is_empty()),
                2 => assert_eq!(*events, ["caps"]),
                _ => assert_eq!(*events, ["caps", "start"]),
            }
        }
    }

    #[test]
    fn repeated_stall_read_error_glitch_and_low_rate_fallback() {
        let mut s = sampler();
        for attempt in 0..2 {
            assert!(matches!(s.poll(0., 0.5, 0.).unwrap(), Samples::Wait(_)));
            s.session.as_mut().unwrap().last_data -= Duration::from_secs(1);
            let samples = s.poll(0., 0.5, 0.).unwrap();
            assert_eq!(matches!(samples, Samples::Single(_)), attempt == 1);
        }
        assert_eq!(
            *s.probe.events.lock().unwrap(),
            ["caps", "start", "stop", "start", "stop"]
        );
        for case in 0..3 {
            let mut s = sampler();
            s.poll(0., 0.5, 0.).unwrap();
            match case {
                0 => s.probe.read_error = true,
                1 => s
                    .probe
                    .chunks
                    .push_back((0..6).flat_map(|i| record(i * 100_000)).collect()),
                _ => {
                    s.session.as_mut().unwrap().rate_start -= Duration::from_secs(1);
                    s.probe.chunks.push_back(record(1));
                }
            }
            let samples = s.poll(0., 0.5, 0.).unwrap();
            assert_eq!(matches!(samples, Samples::Batch(_)), case == 2);
            assert!(matches!(s.poll(0., 0.5, 0.).unwrap(), Samples::Single(_)));
            assert!(!s.probe.running);
        }
    }

    #[test]
    fn worker_stops_before_core_commands_reconfiguration_and_drop() {
        let mut s = sampler();
        let events = s.probe.events.clone();
        let slot = s.slot.clone();
        s.probe
            .chunks
            .push_back((0..200).flat_map(|i| record(i * 500)).collect());
        let mut stream = Stream::with_sampler(
            move |active| {
                s.active = active;
                Ok(s)
            },
            true,
            true,
            0.5,
            false,
        );
        assert!(!stream.hss_active());
        stream.set_running(true);
        let mut last = 0.;
        for _ in 0..200 {
            let (_, t, v, _) = stream
                .frames
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap();
            assert!(t > last);
            assert_eq!(v, [1.5, -3.]);
            last = t;
        }
        let wait_for = |event: &str| {
            let begin = Instant::now();
            while events.lock().unwrap().last().copied() != Some(event) {
                assert!(begin.elapsed() < Duration::from_secs(1));
                std::thread::sleep(Duration::from_millis(1));
            }
            events.lock().unwrap().clear();
        };
        stream.set_paused(true).unwrap();
        assert!(!stream.hss_active());
        assert!(events.lock().unwrap().ends_with(&["stop", "core"]));
        stream.set_paused(false).unwrap();
        wait_for("start");
        stream.reset(false).unwrap();
        wait_for("start");
        stream.set_poll_ms(1., false);
        wait_for("start");
        slot.replace(plan());
        stream.swap_generation();
        wait_for("start");
        stream.set_prefer_hss(false);
        wait_for("stop");
        stream.set_prefer_hss(true);
        wait_for("start");
        stream.set_running(false);
        wait_for("stop");
        stream.set_running(true);
        wait_for("start");
        drop(stream);
        assert_eq!(*events.lock().unwrap(), ["stop"]);
    }
}
