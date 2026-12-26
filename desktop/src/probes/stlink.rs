//! Native Linux ST-Link V2/V2-1/V3 USB Bulk backend over usbdevfs (zero external crates).
//! Supports SWD clock tuning, status-checked control/IO, V2/V3 adaptive chunking, and
//! measured (24, 256) coalescing limits that avoid slow dead-gap reads on ST-Link V2.

use super::{Backend, Driver, R, DHCSR};
use crate::watch::ReadBlock;
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    os::{
        fd::{AsRawFd, OwnedFd},
        raw::{c_int, c_ulong},
    },
    path::Path,
    thread,
    time::{Duration, Instant},
};

const CMD_GET_VERSION: u8 = 0xF1;
const CMD_DEBUG: u8 = 0xF2;
const CMD_DFU_EXIT: u8 = 0xF3;
const CMD_SWIM_EXIT: u8 = 0xF4;
const CMD_GET_CURRENT_MODE: u8 = 0xF5;

const MODE_DFU: u8 = 0x00;
const MODE_DEBUG: u8 = 0x02;
const MODE_SWIM: u8 = 0x03;

const DBG_READMEM_32BIT: u8 = 0x07;
const DBG_WRITEMEM_32BIT: u8 = 0x08;
const DBG_READMEM_8BIT: u8 = 0x0C;
const DBG_WRITEMEM_8BIT: u8 = 0x0D;
const DBG_EXIT: u8 = 0x21;
const DBG_ENTER_SWD: u8 = 0x30;
const DBG_ENTER_MODE_SWD: u8 = 0xA3;
const DBG_READ_IDCODES: u8 = 0x31;
const DBG_GET_LAST_RW_STATUS: u8 = 0x3B;
const DBG_GET_LAST_RW_STATUS2: u8 = 0x3E;
const DBG_APIV2_SET_SWDCLK: u8 = 0x43;
const DBG_APIV2_READMEM_16BIT: u8 = 0x47;
const DBG_APIV2_SET_COM_FREQ: u8 = 0x61;
const DBG_APIV2_GET_COM_FREQ: u8 = 0x62;

const STLINK_DEBUG_ERR_OK: u8 = 0x80;

const DEMCR: u32 = 0xE000_EDFC;
const AIRCR: u32 = 0xE000_ED0C;
const DHCSR_DBGKEY: u32 = 0xA05F_0000;
const DHCSR_C_DEBUGEN: u32 = 1 << 0;
const DHCSR_C_HALT: u32 = 1 << 1;
const DHCSR_S_HALT: u32 = 1 << 17;
const DEMCR_VC_CORERESET: u32 = 1 << 0;
const AIRCR_SYSRESETREQ: u32 = 0x05FA_0004;

const IOC_WRITE: u64 = 1;
const IOC_READ: u64 = 2;
const fn ioc(dir: u64, ty: u8, nr: u8, size: usize) -> c_ulong {
    ((dir << 30) | ((ty as u64) << 8) | (nr as u64) | ((size as u64) << 16)) as c_ulong
}
const USBDEVFS_CLAIMINTERFACE: c_ulong = ioc(IOC_READ, b'U', 15, std::mem::size_of::<u32>());
const USBDEVFS_RELEASEINTERFACE: c_ulong = ioc(IOC_READ, b'U', 16, std::mem::size_of::<u32>());
const USBDEVFS_BULK: c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'U',
    2,
    std::mem::size_of::<UsbBulkTransfer>(),
);

const IO_TIMEOUT_MS: u32 = 500;
const STATUS_POLL_MASK: u32 = 0x0F; // Check GET_LAST_RW_STATUS2 every 16 batches + after IO/errors.

#[repr(C)]
struct UsbBulkTransfer {
    ep: u32,
    len: u32,
    timeout: u32,
    data: *mut c_void,
}

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

const _: () = {
    #[cfg(target_pointer_width = "64")]
    assert!(std::mem::size_of::<UsbBulkTransfer>() == 24);
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct StlinkIface {
    iface_num: u8,
    ep_in: u8,
    ep_out: u8,
}

#[derive(Clone, Debug)]
struct StlinkCandidate {
    bus: u8,
    dev: u8,
    vid: String,
    pid: String,
    product: String,
    iface: StlinkIface,
}

fn is_stlink_debug_pid(pid: &str) -> bool {
    matches!(
        pid,
        "3748" | "374b" | "374e" | "374f" | "3752" | "3753" | "3754" | "3755" | "3757"
    )
}

/// Parse USB configuration descriptors for ST-Link debug interface (class 0xFF).
/// Picks the first Bulk IN (0x81) and first Bulk OUT (0x02 on V2, 0x01 on V2-1/V3),
/// leaving trace IN (0x83), CDC, and MSC interfaces untouched.
fn parse_stlink_interface(raw: &[u8]) -> Option<StlinkIface> {
    let mut pos = 0usize;
    let mut cur: Option<(u8, Option<u8>, Option<u8>)> = None;
    let finish = |cur: Option<(u8, Option<u8>, Option<u8>)>| {
        if let Some((num, Some(ep_in), Some(ep_out))) = cur {
            Some(StlinkIface {
                iface_num: num,
                ep_in,
                ep_out,
            })
        } else {
            None
        }
    };
    while pos + 2 <= raw.len() {
        let len = raw[pos] as usize;
        if len < 2 || pos + len > raw.len() {
            break;
        }
        let dtype = raw[pos + 1];
        let desc = &raw[pos..pos + len];
        match dtype {
            0x04 if len >= 9 => {
                if let Some(found) = finish(cur.take()) {
                    return Some(found);
                }
                if desc[3] == 0 && desc[5] == 0xFF {
                    cur = Some((desc[2], None, None));
                }
            }
            0x05 if len >= 7 => {
                if let Some((_, ep_in, ep_out)) = cur.as_mut() {
                    let addr = desc[2];
                    let attrs = desc[3];
                    if (attrs & 0x03) == 0x02 {
                        if (addr & 0x80) != 0 && ep_in.is_none() {
                            *ep_in = Some(addr);
                        } else if (addr & 0x80) == 0 && ep_out.is_none() {
                            *ep_out = Some(addr);
                        }
                    }
                }
            }
            _ => {}
        }
        pos += len;
    }
    finish(cur)
}

fn target_matches(target: &str, vid: &str, pid: &str, serial: &str) -> bool {
    let t = target.trim();
    if t.is_empty() || t == "auto" {
        return true;
    }
    if t.contains(':') {
        let mut parts = t.splitn(3, ':');
        let tv = parts.next().unwrap_or_default().to_ascii_lowercase();
        let tp = parts.next().unwrap_or_default().to_ascii_lowercase();
        let ts = parts.next();
        if tv != vid || tp != pid {
            return false;
        }
        return ts.is_none_or(|s| s.is_empty() || s.eq_ignore_ascii_case(serial));
    }
    // ST-Link V2 clones often report 1-byte truncated serials (e.g. "w"); discovery strips those to "".
    serial.len() >= 4 && serial.eq_ignore_ascii_case(t)
}

fn scan_candidates(sys_root: &Path, target: &str) -> Vec<StlinkCandidate> {
    let mut dirs: Vec<_> = fs::read_dir(sys_root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let read_s = |k: &str| {
            fs::read_to_string(dir.join(k))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let vid = read_s("idVendor").to_ascii_lowercase();
        let pid = read_s("idProduct").to_ascii_lowercase();
        if vid != "0483" || !is_stlink_debug_pid(&pid) {
            continue;
        }
        let serial = read_s("serial");
        if !target_matches(target, &vid, &pid, &serial) {
            continue;
        }
        let (Ok(bus), Ok(dev)) = (
            read_s("busnum").parse::<u8>(),
            read_s("devnum").parse::<u8>(),
        ) else {
            continue;
        };
        let Ok(raw) = fs::read(dir.join("descriptors")) else {
            continue;
        };
        let Some(iface) = parse_stlink_interface(&raw) else {
            continue;
        };
        out.push(StlinkCandidate {
            bus,
            dev,
            vid,
            pid,
            product: read_s("product"),
            iface,
        });
    }
    out
}

/// Map requested SWD frequency (kHz) to ST-Link V2/V2-1 SWDCLK divisor code.
fn swdclk_divisor_v2(speed_khz: u32) -> u16 {
    match speed_khz {
        4000.. => 0,     // 4000 kHz
        1800..4000 => 1, // 1800 kHz
        1200..1800 => 2, // 1200 kHz
        950..1200 => 3,  // 950 kHz
        480..950 => 7,   // 480 kHz
        240..480 => 15,  // 240 kHz
        125..240 => 31,  // 125 kHz
        100..125 => 40,  // 100 kHz
        _ => 79,         // 50 kHz
    }
}

/// Parse ST-Link GET_VERSION (0xF1) 6-byte reply into (stlink_ver, jtag_ver, swim_ver).
fn parse_version(raw: &[u8]) -> R<(u8, u8, u8)> {
    if raw.len() < 6 {
        return Err("ST-Link GET_VERSION 响应过短".into());
    }
    let stlink_v = (raw[0] >> 4) & 0x0F;
    let jtag_v = ((raw[0] & 0x0F) << 2) | ((raw[1] >> 6) & 0x03);
    let swim_v = raw[1] & 0x3F;
    Ok((stlink_v, jtag_v, swim_v))
}

struct UsbTransport {
    file: File,
    iface_num: u8,
    ep_in: u8,
    ep_out: u8,
    released: bool,
}

impl UsbTransport {
    fn open(cand: &StlinkCandidate) -> R<Self> {
        let dev_path = format!("/dev/bus/usb/{:03}/{:03}", cand.bus, cand.dev);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&dev_path)
            .map_err(|e| {
                format!(
                    "打开 ST-Link 设备 {dev_path} ({}:{}) 失败 · {e}",
                    cand.vid, cand.pid
                )
            })?;
        let fd: OwnedFd = file.into();
        let iface: u32 = cand.iface.iface_num as u32;
        // SAFETY: USBDEVFS_CLAIMINTERFACE takes a pointer to a u32 interface number.
        if unsafe { ioctl(fd.as_raw_fd(), USBDEVFS_CLAIMINTERFACE, &iface) } < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!(
                "占用 ST-Link 调试接口 {} ({dev_path}) 失败 · {e}",
                cand.iface.iface_num
            ));
        }
        Ok(Self {
            file: File::from(fd),
            iface_num: cand.iface.iface_num,
            ep_in: cand.iface.ep_in,
            ep_out: cand.iface.ep_out,
            released: false,
        })
    }

    fn bulk(&self, ep: u8, buf: &mut [u8], timeout_ms: u32) -> Result<usize, std::io::Error> {
        let mut xfer = UsbBulkTransfer {
            ep: ep as u32,
            len: buf.len() as u32,
            timeout: timeout_ms,
            data: buf.as_mut_ptr() as *mut c_void,
        };
        // SAFETY: `buf` remains valid for the duration of the synchronous ioctl.
        let rc = unsafe { ioctl(self.file.as_raw_fd(), USBDEVFS_BULK, &mut xfer) };
        if rc < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(rc as usize)
        }
    }

    fn drain_stale_in(&self) {
        let mut junk = [0u8; 64];
        for _ in 0..4 {
            match self.bulk(self.ep_in, &mut junk, 20) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }

    fn cmd16(&self, payload: &[u8], out: &mut [u8]) -> R<usize> {
        let mut cdb = [0u8; 16];
        let n = payload.len().min(16);
        cdb[..n].copy_from_slice(&payload[..n]);
        self.bulk(self.ep_out, &mut cdb, IO_TIMEOUT_MS)
            .map_err(|e| format!("ST-Link Bulk 命令写入失败 · {e}"))?;
        if out.is_empty() {
            return Ok(0);
        }
        self.bulk(self.ep_in, out, IO_TIMEOUT_MS)
            .map_err(|e| format!("ST-Link Bulk 响应读取失败 · {e}"))
    }

    fn cmd16_with_data(&self, payload: &[u8], data: &[u8]) -> R<()> {
        let mut cdb = [0u8; 16];
        let n = payload.len().min(16);
        cdb[..n].copy_from_slice(&payload[..n]);
        self.bulk(self.ep_out, &mut cdb, IO_TIMEOUT_MS)
            .map_err(|e| format!("ST-Link Bulk 写命令头失败 · {e}"))?;
        let mut tx = data.to_vec();
        self.bulk(self.ep_out, &mut tx, IO_TIMEOUT_MS)
            .map_err(|e| format!("ST-Link Bulk 写数据失败 · {e}"))?;
        Ok(())
    }

    fn release(&mut self) {
        if !self.released {
            let iface: u32 = self.iface_num as u32;
            // SAFETY: Releases the interface claimed in `open`.
            unsafe {
                ioctl(self.file.as_raw_fd(), USBDEVFS_RELEASEINTERFACE, &iface);
            }
            self.released = true;
        }
    }
}

impl Drop for UsbTransport {
    fn drop(&mut self) {
        self.release();
    }
}

struct StlinkBackend {
    usb: UsbTransport,
    stlink_v: u8,
    jtag_v: u8,
    max_rw32: usize,
    max_rw8: usize,
    halted: bool,
    in_debug: bool,
    need_status_check: bool,
    batch_counter: u32,
}

impl StlinkBackend {
    fn check_rw_status(&mut self) -> R<()> {
        let res = if self.jtag_v >= 15 {
            let mut rx = [0u8; 12];
            let n = self.usb.cmd16(&[CMD_DEBUG, DBG_GET_LAST_RW_STATUS2], &mut rx)?;
            if n < 2 {
                return Err("ST-Link GET_LAST_RW_STATUS2 响应过短".into());
            }
            if rx[0] != STLINK_DEBUG_ERR_OK {
                let addr = if n >= 8 {
                    u32::from_le_bytes(rx[4..8].try_into().unwrap())
                } else {
                    0
                };
                Err(format!(
                    "ST-Link SWD 读写失败 (status=0x{:02x}, addr=0x{addr:08x})",
                    rx[0]
                ))
            } else {
                Ok(())
            }
        } else {
            let mut rx = [0u8; 2];
            let n = self.usb.cmd16(&[CMD_DEBUG, DBG_GET_LAST_RW_STATUS], &mut rx)?;
            if n < 1 || rx[0] != STLINK_DEBUG_ERR_OK {
                Err(format!("ST-Link SWD 读写失败 (status=0x{:02x})", rx[0]))
            } else {
                Ok(())
            }
        };
        self.need_status_check = res.is_err();
        res
    }

    fn set_swd_clock(&self, speed_khz: u32) -> R<()> {
        let speed_khz = speed_khz.clamp(50, 24_000);
        if self.stlink_v >= 3 {
            let mut rx = [0u8; 52];
            let n = self.usb.cmd16(&[CMD_DEBUG, DBG_APIV2_GET_COM_FREQ, 0], &mut rx)?;
            let mut chosen = speed_khz;
            if n >= 12 && rx[0] == STLINK_DEBUG_ERR_OK {
                let count = u32::from_le_bytes(rx[8..12].try_into().unwrap()).min(10) as usize;
                let freqs: Vec<u32> = (0..count)
                    .filter_map(|i| {
                        let s = 12 + i * 4;
                        rx.get(s..s + 4)
                            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                    })
                    .filter(|&f| f > 0)
                    .collect();
                if let Some(f) = freqs
                    .iter()
                    .copied()
                    .filter(|&f| f <= speed_khz)
                    .max()
                    .or_else(|| freqs.iter().copied().min())
                {
                    chosen = f;
                }
            }
            let mut cmd = [0u8; 7];
            cmd[0] = CMD_DEBUG;
            cmd[1] = DBG_APIV2_SET_COM_FREQ;
            cmd[2] = 0; // SWD
            cmd[3..7].copy_from_slice(&chosen.to_le_bytes());
            let mut rep = [0u8; 8];
            let rn = self.usb.cmd16(&cmd, &mut rep)?;
            if rn < 2 || rep[0] != STLINK_DEBUG_ERR_OK {
                return Err(format!("ST-Link V3 设置 SWD 时钟失败 (0x{:02x})", rep[0]));
            }
            return Ok(());
        }
        let div = swdclk_divisor_v2(speed_khz);
        let mut cmd = [0u8; 4];
        cmd[0] = CMD_DEBUG;
        cmd[1] = DBG_APIV2_SET_SWDCLK;
        cmd[2..4].copy_from_slice(&div.to_le_bytes());
        let mut rep = [0u8; 2];
        let n = self.usb.cmd16(&cmd, &mut rep)?;
        if n < 1 || rep[0] != STLINK_DEBUG_ERR_OK {
            return Err(format!("ST-Link V2 设置 SWD 时钟失败 (0x{:02x})", rep[0]));
        }
        Ok(())
    }

    fn connect_swd(&mut self, speed_khz: u32) -> R<()> {
        let mut mode = [0u8; 2];
        if self.usb.cmd16(&[CMD_GET_CURRENT_MODE], &mut mode)? >= 1 {
            match mode[0] {
                MODE_DFU => {
                    let _ = self.usb.cmd16(&[CMD_DFU_EXIT, 0x07], &mut []);
                }
                MODE_DEBUG => {
                    let _ = self.usb.cmd16(&[CMD_DEBUG, DBG_EXIT], &mut []);
                }
                MODE_SWIM => {
                    let _ = self.usb.cmd16(&[CMD_SWIM_EXIT, 0x01], &mut []);
                }
                // MODE_MASS (0x01) is ST-LINK/V2's normal idle mode; sending 0xF9 hangs V2J46 USB.
                _ => {}
            }
        }
        let mut enter = [0u8; 2];
        let n = self
            .usb
            .cmd16(&[CMD_DEBUG, DBG_ENTER_SWD, DBG_ENTER_MODE_SWD], &mut enter)?;
        if n < 1 || enter[0] != STLINK_DEBUG_ERR_OK {
            return Err(format!("ST-Link 进入 SWD 模式失败 (0x{:02x})", enter[0]));
        }
        self.in_debug = true;
        // Check IDCODE (V2J28+ returns 12B, older returns 4B; 12B buffer safely accepts both).
        let mut idc = [0u8; 12];
        let in_len = self.usb.cmd16(&[CMD_DEBUG, DBG_READ_IDCODES], &mut idc)?;
        let idcode = if in_len >= 8 {
            u32::from_le_bytes(idc[4..8].try_into().unwrap())
        } else if in_len >= 4 {
            u32::from_le_bytes(idc[0..4].try_into().unwrap())
        } else {
            0
        };
        if idcode == 0 || idcode == 0xFFFF_FFFF {
            return Err(format!("ST-Link 未检测到 SWD 目标 (IDCODE=0x{idcode:08x})"));
        }
        // Clock tuning is best-effort on older clones lacking APIv2 SWDCLK command.
        let _ = self.set_swd_clock(speed_khz);
        // Confirm target MEM-AP responds without halting or modifying RAM.
        let _ = self.word(DHCSR)?;
        Ok(())
    }

    fn read_mem32_into(&self, addr: u32, out: &mut [u8]) -> R<()> {
        let mut cmd = [0u8; 9];
        cmd[0] = CMD_DEBUG;
        cmd[1] = DBG_READMEM_32BIT;
        cmd[2..6].copy_from_slice(&addr.to_le_bytes());
        cmd[6..8].copy_from_slice(&(out.len() as u16).to_le_bytes());
        cmd[8] = 0; // AP0
        let n = self.usb.cmd16(&cmd, out)?;
        if n != out.len() {
            return Err(format!(
                "ST-Link READMEM_32BIT 长度不符 ({n}/{}) @ 0x{addr:08x}",
                out.len()
            ));
        }
        Ok(())
    }

    fn read_mem16_into(&self, addr: u32, out: &mut [u8]) -> R<()> {
        let mut cmd = [0u8; 9];
        cmd[0] = CMD_DEBUG;
        cmd[1] = DBG_APIV2_READMEM_16BIT;
        cmd[2..6].copy_from_slice(&addr.to_le_bytes());
        cmd[6..8].copy_from_slice(&(out.len() as u16).to_le_bytes());
        cmd[8] = 0;
        let n = self.usb.cmd16(&cmd, out)?;
        if n != out.len() {
            return Err(format!(
                "ST-Link READMEM_16BIT 长度不符 ({n}/{}) @ 0x{addr:08x}",
                out.len()
            ));
        }
        Ok(())
    }

    fn read_mem8_into(&self, addr: u32, out: &mut [u8]) -> R<()> {
        let len = out.len();
        let mut cmd = [0u8; 9];
        cmd[0] = CMD_DEBUG;
        cmd[1] = DBG_READMEM_8BIT;
        cmd[2..6].copy_from_slice(&addr.to_le_bytes());
        cmd[6..8].copy_from_slice(&(len as u16).to_le_bytes());
        cmd[8] = 0;
        // ST-Link V2 firmware returns 2 bytes when len == 1 (first byte holds the value).
        let mut tmp = vec![0u8; len.max(2)];
        let n = self.usb.cmd16(&cmd, &mut tmp)?;
        if n < len {
            return Err(format!(
                "ST-Link READMEM_8BIT 长度不足 ({n}/{len}) @ 0x{addr:08x}"
            ));
        }
        out.copy_from_slice(&tmp[..len]);
        Ok(())
    }
}

impl Drop for StlinkBackend {
    fn drop(&mut self) {
        if self.halted {
            let _ = self.resume();
        }
        if self.in_debug {
            let _ = self.usb.cmd16(&[CMD_DEBUG, DBG_EXIT], &mut []);
            self.in_debug = false;
        }
        self.usb.release();
    }
}

impl Backend for StlinkBackend {
    fn coalesce_limits(&self) -> (u32, usize) {
        // Measured break-even on ST-Link V2J46 @ 4 MHz:
        // gap<=24B is faster merged (0.325 ms vs 0.333 ms); gap>=32B is faster separate (0.334 ms vs 0.354 ms).
        (24, 256)
    }

    fn batch(&mut self, blocks: &[ReadBlock]) -> R<Option<Vec<Vec<u8>>>> {
        if blocks.is_empty()
            || blocks.iter().any(|b| {
                b.len == 0
                    || (b.start & 3) != 0
                    || (b.len & 3) != 0
                    || b.len > self.max_rw32
                    || !crate::watch::is_valid_pointer_addr(b.start)
            })
        {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(blocks.len());
        for b in blocks {
            let mut buf = vec![0u8; b.len];
            if let Err(e) = self.read_mem32_into(b.start, &mut buf) {
                self.need_status_check = true;
                return Err(e);
            }
            out.push(buf);
        }
        let check_now = self.need_status_check || (self.batch_counter & STATUS_POLL_MASK) == 0;
        self.batch_counter = self.batch_counter.wrapping_add(1);
        if check_now {
            self.check_rw_status()?;
        }
        Ok(Some(out))
    }

    fn read(&mut self, mut a: u32, mut b: &mut [u8]) -> R<()> {
        while !b.is_empty() {
            if (a & 3) == 0 && b.len() >= 4 {
                let n = (b.len() & !3).min(self.max_rw32);
                self.read_mem32_into(a, &mut b[..n])?;
                self.check_rw_status()?;
                a = a.wrapping_add(n as u32);
                b = &mut b[n..];
            } else if (a & 1) == 0 && b.len() >= 2 && self.jtag_v >= 26 {
                let n = (b.len() & !1).min(self.max_rw8);
                self.read_mem16_into(a, &mut b[..n])?;
                self.check_rw_status()?;
                a = a.wrapping_add(n as u32);
                b = &mut b[n..];
            } else {
                let n = if (a & 3) != 0 {
                    (4 - (a & 3) as usize).min(b.len())
                } else {
                    b.len()
                }
                .min(self.max_rw8);
                self.read_mem8_into(a, &mut b[..n])?;
                self.check_rw_status()?;
                a = a.wrapping_add(n as u32);
                b = &mut b[n..];
            }
        }
        Ok(())
    }

    fn write(&mut self, mut a: u32, mut b: &[u8]) -> R<()> {
        while !b.is_empty() {
            if (a & 3) == 0 && b.len() >= 4 {
                let n = (b.len() & !3).min(self.max_rw32);
                let mut cmd = [0u8; 9];
                cmd[0] = CMD_DEBUG;
                cmd[1] = DBG_WRITEMEM_32BIT;
                cmd[2..6].copy_from_slice(&a.to_le_bytes());
                cmd[6..8].copy_from_slice(&(n as u16).to_le_bytes());
                cmd[8] = 0;
                self.usb.cmd16_with_data(&cmd, &b[..n])?;
                self.check_rw_status()?;
                a = a.wrapping_add(n as u32);
                b = &b[n..];
            } else {
                let n = if (a & 3) != 0 {
                    (4 - (a & 3) as usize).min(b.len())
                } else {
                    b.len()
                }
                .min(self.max_rw8);
                let mut cmd = [0u8; 9];
                cmd[0] = CMD_DEBUG;
                cmd[1] = DBG_WRITEMEM_8BIT;
                cmd[2..6].copy_from_slice(&a.to_le_bytes());
                cmd[6..8].copy_from_slice(&(n as u16).to_le_bytes());
                cmd[8] = 0;
                self.usb.cmd16_with_data(&cmd, &b[..n])?;
                self.check_rw_status()?;
                a = a.wrapping_add(n as u32);
                b = &b[n..];
            }
            self.need_status_check = true;
        }
        Ok(())
    }

    fn halt(&mut self) -> R<()> {
        self.put(DHCSR, DHCSR_DBGKEY | DHCSR_C_DEBUGEN | DHCSR_C_HALT)?;
        let deadline = Instant::now() + Duration::from_millis(200);
        while Instant::now() < deadline {
            if self.word(DHCSR)? & DHCSR_S_HALT != 0 {
                self.halted = true;
                return Ok(());
            }
            thread::sleep(Duration::from_millis(1));
        }
        Err("目标暂停超时".into())
    }

    fn resume(&mut self) -> R<()> {
        self.put(DHCSR, DHCSR_DBGKEY | DHCSR_C_DEBUGEN)?;
        self.halted = false;
        Ok(())
    }

    fn reset(&mut self, halt: bool) -> R<()> {
        let mut demcr = self.word(DEMCR).unwrap_or(0);
        if halt {
            demcr |= DEMCR_VC_CORERESET;
        } else {
            demcr &= !DEMCR_VC_CORERESET;
        }
        self.put(DEMCR, demcr)?;
        let _ = self.put(AIRCR, AIRCR_SYSRESETREQ);
        thread::sleep(Duration::from_millis(30));
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if let Ok(dhcsr) = self.word(DHCSR) {
                if !halt || (dhcsr & DHCSR_S_HALT) != 0 {
                    if !halt {
                        let _ = self.put(DEMCR, demcr & !DEMCR_VC_CORERESET);
                    }
                    self.halted = halt;
                    self.need_status_check = true;
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err("目标复位超时".into())
    }
}

pub(super) fn open(target: &str, _device: &str, speed: u32) -> R<Driver> {
    let candidates = scan_candidates(Path::new("/sys/bus/usb/devices"), target);
    if candidates.is_empty() {
        return Err("未找到匹配的 ST-Link USB 调试接口".into());
    }
    let mut errors = Vec::new();
    for cand in candidates {
        let usb = match UsbTransport::open(&cand) {
            Ok(u) => u,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        usb.drain_stale_in();
        let mut ver = [0u8; 6];
        let (stlink_v, jtag_v, _) = match usb
            .cmd16(&[CMD_GET_VERSION], &mut ver)
            .and_then(|n| parse_version(&ver[..n]))
        {
            Ok(v) => v,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let (max_rw32, max_rw8) = if stlink_v >= 3 {
            (4096, 512)
        } else {
            (1024, 64)
        };
        let mut backend = StlinkBackend {
            usb,
            stlink_v,
            jtag_v,
            max_rw32,
            max_rw8,
            halted: false,
            in_debug: false,
            need_status_check: true,
            batch_counter: 0,
        };
        match backend.connect_swd(speed) {
            Ok(()) => return Ok(Box::new(backend)),
            Err(e) => errors.push(format!("{} (V{stlink_v}J{jtag_v}) · {e}", cand.product)),
        }
    }
    Err(errors.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(start: u32, words: usize) -> ReadBlock {
        ReadBlock {
            start,
            len: words * 4,
            members: vec![],
        }
    }

    #[test]
    fn parses_stlink_v2_and_v21_descriptors() {
        // ST-Link V2: EP 0x81 IN, EP 0x02 OUT, EP 0x83 Trace IN
        let v2: Vec<u8> = vec![
            9, 0x02, 0x27, 0x00, 1, 1, 0, 0x80, 50,
            9, 0x04, 0, 0, 3, 0xFF, 0xFF, 0xFF, 4,
            7, 0x05, 0x81, 0x02, 64, 0, 0,
            7, 0x05, 0x02, 0x02, 64, 0, 0,
            7, 0x05, 0x83, 0x02, 64, 0, 0,
        ];
        assert_eq!(
            parse_stlink_interface(&v2),
            Some(StlinkIface {
                iface_num: 0,
                ep_in: 0x81,
                ep_out: 0x02,
            })
        );
        // ST-Link V2-1/V3: EP 0x81 IN, EP 0x01 OUT, plus MSC interface skipped
        let v21: Vec<u8> = vec![
            9, 0x02, 0x40, 0x00, 2, 1, 0, 0x80, 50,
            9, 0x04, 0, 0, 3, 0xFF, 0xFF, 0xFF, 4,
            7, 0x05, 0x81, 0x02, 64, 0, 0,
            7, 0x05, 0x01, 0x02, 64, 0, 0,
            7, 0x05, 0x82, 0x02, 64, 0, 0,
            9, 0x04, 1, 0, 2, 0x08, 0x06, 0x50, 5,
            7, 0x05, 0x83, 0x02, 64, 0, 0,
            7, 0x05, 0x03, 0x02, 64, 0, 0,
        ];
        assert_eq!(
            parse_stlink_interface(&v21),
            Some(StlinkIface {
                iface_num: 0,
                ep_in: 0x81,
                ep_out: 0x01,
            })
        );
    }

    #[test]
    fn decodes_version_clock_divisor_and_target_selector() {
        // Real V2J46S7 bytes captured from connected ST-LINK/V2
        assert_eq!(
            parse_version(&[0x2b, 0x87, 0x83, 0x04, 0x48, 0x37]).unwrap(),
            (2, 46, 7)
        );
        assert_eq!(swdclk_divisor_v2(4000), 0);
        assert_eq!(swdclk_divisor_v2(1800), 1);
        assert_eq!(swdclk_divisor_v2(100), 40);
        assert_eq!(swdclk_divisor_v2(50), 79);
        assert!(target_matches("", "0483", "3748", "w"));
        assert!(target_matches("auto", "0483", "3748", "w"));
        assert!(!target_matches("w", "0483", "3748", "w"));
        assert!(target_matches("0483:3748", "0483", "3748", "w"));
        assert!(target_matches("55FF6D06", "0483", "374b", "55ff6d06"));
    }

    #[test]
    #[ignore = "需要连接真实 ST-Link 探针与运行中 STM32F407IG 目标板（纯只读验证）"]
    fn live_stlink_readonly_benchmark() {
        let mut d = open("", "STM32F407IG", 4000).expect("ST-Link 连接失败");
        let idcode = d.word(0xE004_2000).expect("读取 DBGMCU_IDCODE 失败");
        println!("DBGMCU_IDCODE = 0x{idcode:08x}");
        let tick0 = d.word(0x2000_0994).expect("读取 uwTick 失败");
        thread::sleep(Duration::from_millis(20));
        let tick1 = d.word(0x2000_0994).expect("二次读取 uwTick 失败");
        println!(
            "uwTick: {tick0} -> {tick1} (delta={})",
            tick1.wrapping_sub(tick0)
        );
        assert!(tick1.wrapping_sub(tick0) >= 5, "uwTick 未递增");

        // Verify 8/16/32-bit, unaligned, and 1 KiB boundary reads on read-only Flash.
        let flash_ref = d.bytes(0x0800_0000, 72).expect("Flash 读失败");
        for off in 0..4 {
            assert_eq!(
                d.bytes(0x0800_0000 + off as u32, 1).unwrap(),
                &flash_ref[off..off + 1],
                "8-bit read mismatch at offset {off}"
            );
        }
        assert_eq!(d.bytes(0x0800_0002, 2).unwrap(), &flash_ref[2..4]);
        assert_eq!(d.bytes(0x0800_0001, 7).unwrap(), &flash_ref[1..8]);
        let cross_a = d.word(0x0800_03FC).unwrap().to_le_bytes();
        let cross_b = d.word(0x0800_0400).unwrap().to_le_bytes();
        let mut expected = [0u8; 8];
        expected[..4].copy_from_slice(&cross_a);
        expected[4..].copy_from_slice(&cross_b);
        assert_eq!(d.bytes(0x0800_03FC, 8).unwrap(), expected);
        println!("Flash 8/16/32-bit, unaligned, and 1KiB-cross reads OK");

        for (label, blocks) in [
            ("1ch (4B)", vec![block(0x2000_0994, 1)]),
            ("4ch contig (16B)", vec![block(0x2000_0990, 4)]),
            ("16ch contig (64B)", vec![block(0x2000_0980, 16)]),
            ("64ch contig (256B)", vec![block(0x2000_0900, 64)]),
            (
                "4ch dispersed",
                (0..4).map(|i| block(0x2000_0900 + i * 0x40, 1)).collect(),
            ),
            (
                "16ch dispersed",
                (0..16).map(|i| block(0x2000_0900 + i * 0x40, 1)).collect(),
            ),
        ] {
            let _ = d.batch(&blocks).unwrap().unwrap();
            let n = 400usize;
            let t0 = Instant::now();
            for _ in 0..n {
                assert_eq!(d.batch(&blocks).unwrap().unwrap().len(), blocks.len());
            }
            let dt = t0.elapsed().as_secs_f64();
            println!(
                "{label:<20} {:9.1} Hz  ({:.3} ms/poll)",
                n as f64 / dt,
                dt * 1000.0 / n as f64
            );
        }
        drop(d);

        let found = super::super::discover_probes();
        assert!(found.contains("stlink"), "discover_probes 未发现 ST-Link: {found}");
        println!("discover_probes OK: {found}");

        let proj = serde_json::json!({
            "profile": {
                "target": {"device": "STM32F407IG"},
                "watch": [
                    {"manual": true, "name": "uwTick", "addr": 0x2000_0994u32, "dtype": "u32"},
                    {"manual": true, "name": "f0", "addr": 0x0800_0000u32, "dtype": "u32"},
                    {"manual": true, "name": "f1", "addr": 0x0800_0040u32, "dtype": "u32"},
                    {"manual": true, "name": "f2", "addr": 0x0800_0080u32, "dtype": "u32"}
                ]
            },
            "symbols": []
        })
        .to_string();
        let mut r = crate::Recording::default();
        r.connect_in_place("stlink:", &proj, 4000, 0.5, false, true)
            .unwrap();
        let wait_start = Instant::now();
        while wait_start.elapsed() < Duration::from_secs(1) {
            r.pump();
            thread::sleep(Duration::from_millis(10));
        }
        r.pump();
        let hz = r.rate();
        let last_tick = r.at(0, 1.);
        let f0 = r.at(1, 1.);
        let err = r.probe_startup();
        r.disconnect_in_place();
        println!(
            "Recording stlink: err={err:?}, rate={hz:.1} Hz, uwTick={last_tick:.0}, f0=0x{:08x}",
            f0 as u32
        );
        assert_eq!(err, "");
        assert!(last_tick >= tick1 as f64);
        assert_eq!(
            f0 as u32,
            u32::from_le_bytes(flash_ref[0..4].try_into().unwrap())
        );
        assert!(hz > 1000.0, "4 路离散实时采样率低于预期: {hz:.1} Hz");
    }
}
