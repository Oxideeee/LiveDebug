//! Single-session, read-only SEGGER backend. The worker owns all SDK calls.
use crate::{recording::Recording, stream::Stream, watch::Plan};
use libloading::Library;
use std::ffi::c_char;

type Read = unsafe extern "C" fn(u32, u32, *mut u8, u32) -> i32;
struct Link {
    _library: Library,
    close: unsafe extern "C" fn(),
    read: Read,
}
impl Drop for Link {
    fn drop(&mut self) {
        // The library remains loaded until after the handle is closed.
        unsafe { (self.close)() }
    }
}

impl Link {
    fn open(serial: u32) -> Result<Self, String> {
        // Signatures follow the SEGGER JLinkARM API used by the existing backend.
        // Load every entry point before opening, then use Drop on all error paths.
        unsafe {
            let lib =
                Library::new("/opt/SEGGER/JLink/libjlinkarm.so").map_err(|e| e.to_string())?;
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
            let read = api!("ReadMemEx", Read);
            if select(serial) < 0 {
                return Err("J-Link serial not found".into());
            }
            let error = open();
            let link = Self {
                _library: lib,
                close,
                read,
            };
            if !error.is_null() {
                return Err("J-Link open failed".into());
            }
            if tif(1) != 0 {
                return Err("SWD unavailable".into());
            }
            let mut msg = [0 as c_char; 512];
            if command(c"Device = STM32F407IG".as_ptr(), msg.as_mut_ptr(), 512) < 0 || msg[0] != 0 {
                return Err("J-Link rejected target selection".into());
            }
            speed(4000);
            if connect() < 0 {
                return Err("J-Link attach failed".into());
            }
            let mut id = [0; 4];
            link.read_exact(0xe0042000, &mut id)?;
            if u32::from_le_bytes(id) & 0xfff != 0x413 {
                return Err("unexpected DBGMCU ID".into());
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
}

pub fn validate(plan: &Plan, serial: &str) -> Result<u32, String> {
    plan.validate_swd()?;
    serial
        .parse::<u32>()
        .ok()
        .filter(|s| *s > 0)
        .ok_or_else(|| "expected numeric J-Link serial".to_owned())
}

pub fn monitor(mut plan: Plan, serial: &str) -> Result<Recording, String> {
    let serial = validate(&plan, serial)?;
    let mut session = None;
    let names = plan.names.clone();
    let stream = Stream::unpaced(move |_| {
        if session.is_none() {
            session = Some(Link::open(serial)?);
        }
        let link = session.as_ref().unwrap();
        plan.sample_coalesced(|addr, out| link.read_exact(addr, out))
    });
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
