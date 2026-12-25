//! Single-session SEGGER J-Link backend with USB probe discovery, coalesced SWD polling,
//! and side-channel memory/core operations (SVD, Memory Hex, HardFault, Write, Halt/Resume/Reset).
use crate::{
    recording::Recording,
    stream::{ProbeOp, Stream},
    watch::Plan,
};
use libloading::Library;
use serde_json::json;
use std::ffi::{c_char, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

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

fn load_jlink_library() -> Result<Library, String> {
    let candidates = [
        "/opt/SEGGER/JLink/libjlinkarm.so",
        "/usr/lib/libjlinkarm.so",
        "libjlinkarm.so",
    ];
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
            if let Ok(get_list) = lib.get::<unsafe extern "C" fn(i32, *mut JLinkConnectInfo, i32) -> i32>(
                b"JLINKARM_EMU_GetList",
            ) {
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
    #[cfg(feature = "probe-rs")]
    {
        for p in probe_rs::probe::list::Lister::new().list_all() {
            let serial = p.serial_number.unwrap_or_default();
            let id = format!("{:04x}:{:04x}:{}", p.vendor_id, p.product_id, serial);
            probes.push(json!({
                "driver": "probe-rs",
                "serial": serial,
                "mode": id,
                "label": format!("{} ({:04X}:{:04X})", p.identifier, p.vendor_id, p.product_id),
            }));
        }
    }
    json!(probes).to_string()
}

struct Link {
    _library: Library,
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
}

/// Connect a live single-window J-Link stream whose watch `Plan` can be hot-swapped while connected.
pub fn connect_dynamic(
    mut active_plan: Plan,
    plan_slot: Arc<PlanSlot>,
    cfg: DynamicConfig<'_>,
) -> Result<Stream, String> {
    let sn = cfg
        .serial
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|s| *s > 0)
        .ok_or_else(|| "需要有效的 J-Link USB 序列号".to_owned())?;
    let dev = sanitize_device(cfg.device);
    let khz = cfg.speed_khz.clamp(100, 50000);
    // Open synchronously before returning so connection errors surface immediately in the UI.
    let link = Link::open(sn, &dev, khz)?;
    let session = Arc::new(Mutex::new(link));
    let sample_sess = session.clone();
    let op_sess = session;
    let effective_poll_ms = if cfg.adaptive_pace && cfg.poll_ms <= 0.15 {
        0.0
    } else {
        cfg.poll_ms.clamp(0.1, 5000.0)
    };
    Ok(Stream::hardware_paced_with_start(
        move |_| {
            plan_slot.poll_into(&mut active_plan);
            if active_plan.regions.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(8));
                return Ok(vec![]);
            }
            let link = sample_sess.lock().unwrap();
            active_plan.sample_coalesced(|addr, out| link.read_exact(addr, out))
        },
        move |op| {
            let link = op_sess.lock().unwrap();
            link.handle_op(op);
        },
        effective_poll_ms,
        cfg.start_running,
    ))
}

pub fn monitor(mut plan: Plan, serial: &str) -> Result<Recording, String> {
    let serial = validate(&plan, serial)?;
    ACTIVE_JLINK_SERIAL.store(serial, Ordering::Relaxed);
    let device = plan.device.clone();
    let names = plan.names.clone();
    let session = std::sync::Arc::new(std::sync::Mutex::new(None::<Link>));
    let sample_sess = session.clone();
    let op_sess = session;
    let op_device = device.clone();
    let stream = Stream::hardware_unpaced(
        move |_| {
            let mut guard = sample_sess.lock().unwrap();
            if guard.is_none() {
                *guard = Some(Link::open(serial, &device, 4000)?);
            }
            let link = guard.as_ref().unwrap();
            plan.sample_coalesced(|addr, out| link.read_exact(addr, out))
        },
        move |op| {
            let mut guard = op_sess.lock().unwrap();
            if guard.is_none() {
                if let Ok(link) = Link::open(serial, &op_device, 4000) {
                    *guard = Some(link);
                }
            }
            if let Some(link) = guard.as_ref() {
                link.handle_op(op);
            } else {
                match op {
                    ProbeOp::ReadMem { reply, .. } => {
                        let _ = reply.send(Err("J-Link 未连接".into()));
                    }
                    ProbeOp::ReadMemAsync { done, .. } => {
                        done(Err("J-Link 未连接".into()));
                    }
                    ProbeOp::WriteMem { reply, .. }
                    | ProbeOp::Halt { reply }
                    | ProbeOp::Resume { reply }
                    | ProbeOp::Reset { reply, .. } => {
                        let _ = reply.send(Err("J-Link 未连接".into()));
                    }
                    ProbeOp::ReadCoreRegs { reply } => {
                        let _ = reply.send(Err("J-Link 未连接".into()));
                    }
                }
            }
        },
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
    for tick in 0..45 {
        let t0 = std::time::Instant::now();
        let err = live_rec.pump();
        assert!(err.is_empty(), "10kHz pump error: {err}");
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
        "10kHz hardware UI loop: rate={hz_10k:.1} Hz, max_ui_frame={max_ui_frame_ms:.3} ms, async_hex={got_hex}"
    );
    assert!(hz_10k > 500.0, "expected high-speed SWD sampling, got {hz_10k}");
    assert!(
        max_ui_frame_ms < 5.0,
        "UI frame must not stall during 10kHz sampling, got {max_ui_frame_ms:.3} ms"
    );
    assert_eq!(got_hex.len(), 16, "async HUD hex cache must populate cleanly");
    live_rec.set_live_pace(5.0, false);
    live_rec.disconnect_in_place();
}
