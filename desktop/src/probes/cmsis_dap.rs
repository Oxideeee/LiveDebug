//! Native Linux CMSIS-DAP v2 Bulk backend over usbdevfs (zero external crates).
//! Uses DAP_Transfer packing with 1 KiB AP.TAR boundary protection and async URB pipelining.

use super::{discovery, Backend, Driver, R, DHCSR};
use crate::watch::ReadBlock;
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    os::{
        fd::{AsRawFd, OwnedFd},
        raw::{c_int, c_short, c_ulong},
    },
    path::Path,
    thread,
    time::{Duration, Instant},
};

const CMD_DAP_INFO: u8 = 0x00;
const CMD_DAP_CONNECT: u8 = 0x02;
const CMD_DAP_DISCONNECT: u8 = 0x03;
const CMD_DAP_TRANSFER_CONFIGURE: u8 = 0x04;
const CMD_DAP_TRANSFER: u8 = 0x05;
const CMD_DAP_TRANSFER_BLOCK: u8 = 0x06;
const CMD_DAP_SWJ_CLOCK: u8 = 0x11;
const CMD_DAP_SWJ_SEQUENCE: u8 = 0x12;
const CMD_DAP_SWD_CONFIGURE: u8 = 0x13;

const DAP_INFO_CAPS: u8 = 0xF0;
const DAP_INFO_PACKET_COUNT: u8 = 0xFE;
const DAP_INFO_PACKET_SIZE: u8 = 0xFF;

const DAP_PORT_SWD: u8 = 0x01;
const DAP_OK: u8 = 0x00;
const DAP_TRANSFER_OK: u8 = 0x01;

// DAP_Transfer request byte: bit0=APnDP, bit1=RnW, bits[3:2]=A[3:2]
const DP_WRITE_ABORT: u8 = 0x00;
const DP_READ_IDCODE: u8 = 0x02;
const DP_WRITE_CTRL_STAT: u8 = 0x04;
const DP_READ_CTRL_STAT: u8 = 0x06;
const DP_WRITE_SELECT: u8 = 0x08;
const AP_WRITE_CSW: u8 = 0x01;
const AP_READ_CSW: u8 = 0x03;
const AP_WRITE_TAR: u8 = 0x05;
const AP_WRITE_DRW: u8 = 0x0D;
const AP_READ_DRW: u8 = 0x0F;

const DP_ABORT_CLEAR_ALL: u32 = 0x0000_001E;
const DP_PWRUP_REQ: u32 = 0x5000_0000;
const DP_PWRUP_ACK: u32 = 0xA000_0000;
const DEFAULT_CSW_BASE: u32 = 0x2300_0050; // Single auto-inc, prot/dbgswen set

const DEMCR: u32 = 0xE000_EDFC;
const AIRCR: u32 = 0xE000_ED0C;
const DHCSR_DBGKEY: u32 = 0xA05F_0000;
const DHCSR_C_DEBUGEN: u32 = 1 << 0;
const DHCSR_C_HALT: u32 = 1 << 1;
const DHCSR_S_HALT: u32 = 1 << 17;
const DEMCR_VC_CORERESET: u32 = 1 << 0;
const AIRCR_SYSRESETREQ: u32 = 0x05FA_0004;

// Linux usbdevfs constants (x86_64/x86/aarch64/arm/riscv64 ABI)
const IOC_WRITE: u64 = 1;
const IOC_READ: u64 = 2;
const fn ioc(dir: u64, ty: u8, nr: u8, size: usize) -> c_ulong {
    ((dir << 30) | ((ty as u64) << 8) | (nr as u64) | ((size as u64) << 16)) as c_ulong
}
const USBDEVFS_URB_TYPE_BULK: u8 = 3;
const USBDEVFS_CLAIMINTERFACE: c_ulong = ioc(IOC_READ, b'U', 15, std::mem::size_of::<u32>());
const USBDEVFS_RELEASEINTERFACE: c_ulong = ioc(IOC_READ, b'U', 16, std::mem::size_of::<u32>());
const USBDEVFS_BULK: c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'U',
    2,
    std::mem::size_of::<UsbBulkTransfer>(),
);
const USBDEVFS_SUBMITURB: c_ulong = ioc(IOC_READ, b'U', 10, std::mem::size_of::<UsbUrb>());
const USBDEVFS_DISCARDURB: c_ulong = ioc(0, b'U', 11, 0);
const USBDEVFS_REAPURBNDELAY: c_ulong = ioc(IOC_WRITE, b'U', 13, std::mem::size_of::<*mut UsbUrb>());

const POLLOUT: c_short = 0x0004;
const ERRNO_ENODEV: i32 = 19;
const MAX_PIPELINE_DEPTH: usize = 8;
const IO_TIMEOUT_MS: u32 = 500;

#[repr(C)]
struct UsbBulkTransfer {
    ep: u32,
    len: u32,
    timeout: u32,
    data: *mut c_void,
}

#[repr(C)]
struct UsbUrb {
    urb_type: u8,
    endpoint: u8,
    status: i32,
    flags: u32,
    buffer: *mut c_void,
    buffer_length: i32,
    actual_length: i32,
    start_frame: i32,
    stream_id: u32,
    error_count: i32,
    signr: u32,
    usercontext: usize,
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
}

const _: () = {
    #[cfg(target_pointer_width = "64")]
    {
        assert!(std::mem::size_of::<UsbUrb>() == 56);
        assert!(std::mem::offset_of!(UsbUrb, buffer) == 16);
        assert!(std::mem::offset_of!(UsbUrb, buffer_length) == 24);
        assert!(std::mem::offset_of!(UsbUrb, actual_length) == 28);
        assert!(std::mem::offset_of!(UsbUrb, usercontext) == 48);
        assert!(std::mem::size_of::<UsbBulkTransfer>() == 24);
    }
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct BulkIface {
    iface_num: u8,
    ep_out: u8,
    ep_in: u8,
    max_packet: u16,
}

#[derive(Clone, Debug)]
struct UsbCandidate {
    bus: u8,
    dev: u8,
    vid: String,
    pid: String,
    serial: String,
    product: String,
    iface: BulkIface,
    has_dap_iface_name: bool,
}

/// Parse raw Linux sysfs USB descriptors and collect vendor-specific (0xFF) bulk interfaces.
fn parse_v2_interfaces(raw: &[u8]) -> Vec<BulkIface> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut cur: Option<(u8, Option<u8>, Option<u8>, u16)> = None;
    let flush = |cur: &mut Option<(u8, Option<u8>, Option<u8>, u16)>, out: &mut Vec<BulkIface>| {
        if let Some((num, Some(ep_out), Some(ep_in), max_pkt)) = cur.take() {
            out.push(BulkIface {
                iface_num: num,
                ep_out,
                ep_in,
                max_packet: max_pkt.max(64),
            });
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
                flush(&mut cur, &mut out);
                let iface_num = desc[2];
                let alt = desc[3];
                let cls = desc[5];
                if alt == 0 && cls == 0xFF {
                    cur = Some((iface_num, None, None, 0));
                }
            }
            0x05 if len >= 7 => {
                if let Some((_, ep_out, ep_in, max_pkt)) = cur.as_mut() {
                    let addr = desc[2];
                    let attrs = desc[3];
                    let wmax = u16::from_le_bytes([desc[4], desc[5]]) & 0x07FF;
                    if (attrs & 0x03) == 0x02 {
                        if (addr & 0x80) == 0 && ep_out.is_none() {
                            *ep_out = Some(addr);
                            *max_pkt = (*max_pkt).max(wmax);
                        } else if (addr & 0x80) != 0 && ep_in.is_none() {
                            *ep_in = Some(addr);
                            *max_pkt = (*max_pkt).max(wmax);
                        }
                    }
                }
            }
            _ => {}
        }
        pos += len;
    }
    flush(&mut cur, &mut out);
    out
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
        return ts.is_none_or(|s| s.is_empty() || s == serial);
    }
    serial == t
}

fn scan_v2_candidates(sys_root: &Path, target: &str) -> Vec<UsbCandidate> {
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
        if vid.len() != 4 || pid.len() != 4 {
            continue;
        }
        let product = read_s("product");
        let serial = read_s("serial");
        if discovery::classify(&vid, &pid, &product) != Some("cmsis-dap") {
            continue;
        }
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
        let dev_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let cfg_num = read_s("bConfigurationValue");
        let cfg = if cfg_num.is_empty() { "1" } else { &cfg_num };
        for iface in parse_v2_interfaces(&raw) {
            let iface_str = sys_root
                .join(format!("{dev_name}:{cfg}.{}", iface.iface_num))
                .join("interface");
            let name = fs::read_to_string(iface_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let has_dap_iface_name = name.contains("cmsis-dap") || name.contains("daplink");
            out.push(UsbCandidate {
                bus,
                dev,
                vid: vid.clone(),
                pid: pid.clone(),
                serial: serial.clone(),
                product: product.clone(),
                iface,
                has_dap_iface_name,
            });
        }
    }
    // Prefer interfaces explicitly named CMSIS-DAP v2 before unnamed vendor-specific ones.
    out.sort_by_key(|c| (!c.has_dap_iface_name, c.bus, c.dev, c.iface.iface_num));
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TransferPacket {
    req: Vec<u8>,
    op_count: u8,
    words: Vec<(usize, usize)>, // (block_idx, byte_offset_in_block)
}

/// Pack aligned 32-bit block reads into self-contained DAP_Transfer (0x05) packets.
/// Respects both request and response packet size limits and 1 KiB AP.TAR wrap boundaries.
fn pack_transfer_packets(blocks: &[ReadBlock], packet_size: usize) -> Option<Vec<TransferPacket>> {
    if blocks.is_empty() || packet_size < 16 {
        return None;
    }
    let pkt_limit = packet_size.min(1024);
    let mut packets = Vec::new();
    let mut req = Vec::with_capacity(pkt_limit);
    let mut words = Vec::new();
    let mut op_count: usize = 0;
    let mut resp_len: usize = 3;
    let mut cur_tar: Option<u32> = None;

    let flush = |packets: &mut Vec<TransferPacket>,
                 req: &mut Vec<u8>,
                 words: &mut Vec<(usize, usize)>,
                 op_count: &mut usize,
                 resp_len: &mut usize,
                 cur_tar: &mut Option<u32>| {
        if *op_count > 0 {
            req[2] = *op_count as u8;
            packets.push(TransferPacket {
                req: std::mem::take(req),
                op_count: *op_count as u8,
                words: std::mem::take(words),
            });
            *op_count = 0;
            *resp_len = 3;
            *cur_tar = None;
        }
    };

    for (bi, block) in blocks.iter().enumerate() {
        if block.len == 0
            || (block.start & 3) != 0
            || (block.len & 3) != 0
            || !crate::watch::is_valid_pointer_addr(block.start)
        {
            return None;
        }
        let n_words = block.len / 4;
        for wi in 0..n_words {
            let off = wi * 4;
            let addr = block.start.checked_add(off as u32)?;
            let need_tar = cur_tar != Some(addr);
            let add_req = if need_tar { 6 } else { 1 };
            let add_ops = if need_tar { 2 } else { 1 };
            if op_count > 0
                && (req.len() + add_req > pkt_limit
                    || resp_len + 4 > pkt_limit
                    || op_count + add_ops > 255)
            {
                flush(
                    &mut packets,
                    &mut req,
                    &mut words,
                    &mut op_count,
                    &mut resp_len,
                    &mut cur_tar,
                );
            }
            if op_count == 0 {
                req.extend_from_slice(&[CMD_DAP_TRANSFER, 0x00, 0x00]);
            }
            let emit_tar = cur_tar != Some(addr);
            if emit_tar {
                req.push(AP_WRITE_TAR);
                req.extend_from_slice(&addr.to_le_bytes());
                op_count += 1;
            }
            req.push(AP_READ_DRW);
            op_count += 1;
            resp_len += 4;
            words.push((bi, off));
            let next = addr.wrapping_add(4);
            // ARM CoreSight MEM-AP auto-increment only guarantees bits [9:0] (1 KiB boundary).
            cur_tar = if (next & 0x3FF) == 0 {
                None
            } else {
                Some(next)
            };
        }
    }
    flush(
        &mut packets,
        &mut req,
        &mut words,
        &mut op_count,
        &mut resp_len,
        &mut cur_tar,
    );
    Some(packets)
}

fn csw_for_width(csw_base: u32, width: usize) -> u32 {
    let size_bits = match width {
        1 => 0,
        2 => 1,
        _ => 2,
    };
    (csw_base & !0x3F) | 0x10 | size_bits
}

struct UrbSlot {
    out_urb: Box<UnsafeCell<UsbUrb>>,
    in_urb: Box<UnsafeCell<UsbUrb>>,
    req: Vec<u8>,
    resp: Vec<u8>,
    pkt_idx: usize,
    out_pending: bool,
    in_pending: bool,
}

impl UrbSlot {
    fn new(packet_size: usize) -> Self {
        let zero = || UsbUrb {
            urb_type: USBDEVFS_URB_TYPE_BULK,
            endpoint: 0,
            status: 0,
            flags: 0,
            buffer: std::ptr::null_mut(),
            buffer_length: 0,
            actual_length: 0,
            start_frame: 0,
            stream_id: 0,
            error_count: 0,
            signr: 0,
            usercontext: 0,
        };
        Self {
            out_urb: Box::new(UnsafeCell::new(zero())),
            in_urb: Box::new(UnsafeCell::new(zero())),
            req: Vec::with_capacity(packet_size),
            resp: vec![0u8; packet_size],
            pkt_idx: 0,
            out_pending: false,
            in_pending: false,
        }
    }
}

struct UsbTransport {
    file: File,
    iface_num: u8,
    ep_out: u8,
    ep_in: u8,
    packet_size: usize,
    max_in_flight: usize,
    released: bool,
}

impl UsbTransport {
    fn open(cand: &UsbCandidate) -> R<Self> {
        let dev_path = format!("/dev/bus/usb/{:03}/{:03}", cand.bus, cand.dev);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&dev_path)
            .map_err(|e| {
                format!(
                    "打开 CMSIS-DAP 设备 {dev_path} ({}:{}) 失败 · {e}",
                    cand.vid, cand.pid
                )
            })?;
        let fd: OwnedFd = file.into();
        let raw_fd = fd.as_raw_fd();
        let iface: u32 = cand.iface.iface_num as u32;
        // SAFETY: USBDEVFS_CLAIMINTERFACE takes a pointer to a u32 interface number.
        let rc = unsafe { ioctl(raw_fd, USBDEVFS_CLAIMINTERFACE, &iface) };
        if rc < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!(
                "占用 CMSIS-DAP v2 接口 {} ({dev_path}) 失败 · {e}",
                cand.iface.iface_num
            ));
        }
        Ok(Self {
            file: File::from(fd),
            iface_num: cand.iface.iface_num,
            ep_out: cand.iface.ep_out,
            ep_in: cand.iface.ep_in,
            packet_size: cand.iface.max_packet as usize,
            max_in_flight: 1,
            released: false,
        })
    }

    fn bulk_transfer(&self, ep: u8, buf: &mut [u8], timeout_ms: u32) -> Result<usize, std::io::Error> {
        let mut xfer = UsbBulkTransfer {
            ep: ep as u32,
            len: buf.len() as u32,
            timeout: timeout_ms,
            data: buf.as_mut_ptr() as *mut c_void,
        };
        // SAFETY: `buf` stays alive for the duration of this synchronous ioctl.
        let rc = unsafe { ioctl(self.file.as_raw_fd(), USBDEVFS_BULK, &mut xfer) };
        if rc < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(rc as usize)
        }
    }

    fn drain_stale_in(&self) {
        let mut junk = vec![0u8; self.packet_size.max(64)];
        for _ in 0..4 {
            match self.bulk_transfer(self.ep_in, &mut junk, 20) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }

    fn xfer(&self, req: &[u8]) -> R<Vec<u8>> {
        let mut tx = req.to_vec();
        self.bulk_transfer(self.ep_out, &mut tx, IO_TIMEOUT_MS)
            .map_err(|e| format!("CMSIS-DAP Bulk 写入失败 · {e}"))?;
        let mut rx = vec![0u8; self.packet_size.max(64)];
        let n = self
            .bulk_transfer(self.ep_in, &mut rx, IO_TIMEOUT_MS)
            .map_err(|e| format!("CMSIS-DAP Bulk 读取失败 · {e}"))?;
        rx.truncate(n);
        if rx.is_empty() {
            return Err("CMSIS-DAP 返回空包".into());
        }
        Ok(rx)
    }

    fn submit_slot(&self, slot: &mut UrbSlot, slot_idx: usize, pkt_idx: usize, req: &[u8]) -> R<()> {
        slot.pkt_idx = pkt_idx;
        slot.req.clear();
        slot.req.extend_from_slice(req);
        slot.resp.resize(self.packet_size, 0);

        let out_ptr = slot.out_urb.get();
        // SAFETY: `!slot.out_pending` is enforced by the caller before writing.
        unsafe {
            *out_ptr = UsbUrb {
                urb_type: USBDEVFS_URB_TYPE_BULK,
                endpoint: self.ep_out,
                status: 0,
                flags: 0,
                buffer: slot.req.as_mut_ptr() as *mut c_void,
                buffer_length: slot.req.len() as i32,
                actual_length: 0,
                start_frame: 0,
                stream_id: 0,
                error_count: 0,
                signr: 0,
                usercontext: slot_idx * 2,
            };
        }
        let fd = self.file.as_raw_fd();
        // SAFETY: `out_ptr` and `slot.req` stay pinned in `slots` until reaped.
        if unsafe { ioctl(fd, USBDEVFS_SUBMITURB, out_ptr) } < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!("CMSIS-DAP SUBMITURB OUT 失败 · {e}"));
        }
        slot.out_pending = true;

        let in_ptr = slot.in_urb.get();
        // SAFETY: `!slot.in_pending` is enforced by the caller before writing.
        unsafe {
            *in_ptr = UsbUrb {
                urb_type: USBDEVFS_URB_TYPE_BULK,
                endpoint: self.ep_in,
                status: 0,
                flags: 0,
                buffer: slot.resp.as_mut_ptr() as *mut c_void,
                buffer_length: slot.resp.len() as i32,
                actual_length: 0,
                start_frame: 0,
                stream_id: 0,
                error_count: 0,
                signr: 0,
                usercontext: slot_idx * 2 + 1,
            };
        }
        // SAFETY: `in_ptr` and `slot.resp` stay pinned in `slots` until reaped.
        if unsafe { ioctl(fd, USBDEVFS_SUBMITURB, in_ptr) } < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!("CMSIS-DAP SUBMITURB IN 失败 · {e}"));
        }
        slot.in_pending = true;
        Ok(())
    }

    fn reap_one(&self, deadline: Instant) -> Result<(usize, bool, i32, i32), std::io::Error> {
        let fd = self.file.as_raw_fd();
        loop {
            let mut urb_ptr: *mut UsbUrb = std::ptr::null_mut();
            // SAFETY: USBDEVFS_REAPURBNDELAY writes a completed URB pointer into `urb_ptr`.
            let rc = unsafe { ioctl(fd, USBDEVFS_REAPURBNDELAY, &mut urb_ptr) };
            if rc == 0 {
                if urb_ptr.is_null() {
                    return Err(std::io::Error::other("REAPURB 返回空指针"));
                }
                // SAFETY: The kernel has finished with this URB and returned ownership to us.
                let (uc, status, actual) = unsafe {
                    (
                        (*urb_ptr).usercontext,
                        (*urb_ptr).status,
                        (*urb_ptr).actual_length,
                    )
                };
                return Ok((uc / 2, (uc & 1) == 1, status, actual));
            }
            let e = std::io::Error::last_os_error();
            if e.kind() == ErrorKind::Interrupted {
                continue;
            }
            if e.kind() != ErrorKind::WouldBlock {
                return Err(e);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(std::io::Error::from(ErrorKind::TimedOut));
            }
            let wait_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .clamp(1, 50) as c_int;
            let mut pfd = PollFd {
                fd,
                events: POLLOUT,
                revents: 0,
            };
            // SAFETY: `pfd` points to a valid single PollFd.
            let prc = unsafe { poll(&mut pfd, 1, wait_ms) };
            if prc < 0 {
                let pe = std::io::Error::last_os_error();
                if pe.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(pe);
            }
        }
    }

    fn discard_and_reap(&self, slots: &mut [UrbSlot]) {
        let fd = self.file.as_raw_fd();
        for slot in slots.iter() {
            if slot.out_pending {
                // SAFETY: URB is still owned by kernel; DISCARDURB cancels it asynchronously.
                unsafe {
                    ioctl(fd, USBDEVFS_DISCARDURB, slot.out_urb.get());
                }
            }
            if slot.in_pending {
                unsafe {
                    ioctl(fd, USBDEVFS_DISCARDURB, slot.in_urb.get());
                }
            }
        }
        let deadline = Instant::now() + Duration::from_millis(500);
        while slots.iter().any(|s| s.out_pending || s.in_pending) {
            match self.reap_one(deadline) {
                Ok((si, is_in, _, _)) => {
                    if let Some(slot) = slots.get_mut(si) {
                        if is_in {
                            slot.in_pending = false;
                        } else {
                            slot.out_pending = false;
                        }
                    }
                }
                Err(e) if e.raw_os_error() == Some(ERRNO_ENODEV) => {
                    for slot in slots.iter_mut() {
                        slot.out_pending = false;
                        slot.in_pending = false;
                    }
                    break;
                }
                Err(_) => break,
            }
        }
    }

    fn exec_transfers(
        &self,
        packets: &[TransferPacket],
        mut on_reply: impl FnMut(&TransferPacket, &[u8]) -> R<()>,
    ) -> R<()> {
        if packets.len() == 1 || self.max_in_flight <= 1 {
            for pkt in packets {
                let rx = self.xfer(&pkt.req)?;
                on_reply(pkt, &rx)?;
            }
            return Ok(());
        }
        let depth = packets.len().min(self.max_in_flight);
        let mut slots: Vec<UrbSlot> = (0..depth).map(|_| UrbSlot::new(self.packet_size)).collect();
        let mut next_pkt = 0usize;
        let mut in_flight = 0usize;
        let mut first_err: Option<String> = None;

        for (si, slot) in slots.iter_mut().enumerate() {
            if let Err(e) = self.submit_slot(slot, si, next_pkt, &packets[next_pkt].req) {
                first_err = Some(e);
                break;
            }
            next_pkt += 1;
            in_flight += usize::from(slot.out_pending) + usize::from(slot.in_pending);
        }

        if first_err.is_none() {
            let mut deadline = Instant::now() + Duration::from_millis(IO_TIMEOUT_MS as u64);
            while in_flight > 0 {
                let (si, is_in, status, actual) = match self.reap_one(deadline) {
                    Ok(v) => v,
                    Err(e) => {
                        first_err = Some(format!("CMSIS-DAP REAPURB 失败 · {e}"));
                        break;
                    }
                };
                deadline = Instant::now() + Duration::from_millis(IO_TIMEOUT_MS as u64);
                let slot = &mut slots[si];
                if is_in {
                    slot.in_pending = false;
                } else {
                    slot.out_pending = false;
                }
                in_flight -= 1;
                if status != 0 {
                    first_err = Some(format!("CMSIS-DAP URB 状态错误 {status}"));
                    break;
                }
                if is_in {
                    let n = actual.max(0) as usize;
                    let len = n.min(slot.resp.len());
                    if let Err(e) = on_reply(&packets[slot.pkt_idx], &slot.resp[..len]) {
                        first_err = Some(e);
                        break;
                    }
                }
                if !slot.out_pending && !slot.in_pending && next_pkt < packets.len() {
                    if let Err(e) = self.submit_slot(slot, si, next_pkt, &packets[next_pkt].req) {
                        first_err = Some(e);
                        break;
                    }
                    next_pkt += 1;
                    in_flight += 2;
                }
            }
        }

        if first_err.is_some() || slots.iter().any(|s| s.out_pending || s.in_pending) {
            self.discard_and_reap(&mut slots);
            // If kernel cleanup timed out with live URBs, leak the slot container to avoid UAF.
            if slots.iter().any(|s| s.out_pending || s.in_pending) {
                std::mem::forget(slots);
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn release(&mut self) {
        if !self.released {
            let iface: u32 = self.iface_num as u32;
            // SAFETY: Releases the interface previously claimed in `open`.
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

struct CmsisDapBackend {
    usb: UsbTransport,
    csw_base: u32,
    csw_width: Option<usize>,
    select_zero: bool,
    halted: bool,
}

impl CmsisDapBackend {
    fn dap_info(&self, id: u8) -> R<Vec<u8>> {
        let rx = self.usb.xfer(&[CMD_DAP_INFO, id])?;
        if rx.len() < 2 || rx[0] != CMD_DAP_INFO {
            return Err(format!("DAP_Info(0x{id:02x}) 响应无效"));
        }
        let n = rx[1] as usize;
        if rx.len() < 2 + n {
            return Err(format!("DAP_Info(0x{id:02x}) 长度不足"));
        }
        Ok(rx[2..2 + n].to_vec())
    }

    fn swj_sequence(&self, bits: u8, data: &[u8]) -> R<()> {
        let mut req = Vec::with_capacity(2 + data.len());
        req.push(CMD_DAP_SWJ_SEQUENCE);
        req.push(bits);
        req.extend_from_slice(data);
        let rx = self.usb.xfer(&req)?;
        if rx.len() < 2 || rx[0] != CMD_DAP_SWJ_SEQUENCE || rx[1] != DAP_OK {
            return Err("DAP_SWJ_Sequence 失败".into());
        }
        Ok(())
    }

    fn raw_transfer(&self, ops: &[(u8, Option<u32>)]) -> R<Vec<u32>> {
        if ops.is_empty() || ops.len() > 255 {
            return Err("DAP_Transfer 操作数越界".into());
        }
        let mut req = Vec::with_capacity(3 + ops.len() * 5);
        req.extend_from_slice(&[CMD_DAP_TRANSFER, 0x00, ops.len() as u8]);
        let mut read_count = 0usize;
        for &(op, val) in ops {
            req.push(op);
            if let Some(v) = val {
                req.extend_from_slice(&v.to_le_bytes());
            } else {
                read_count += 1;
            }
        }
        let rx = self.usb.xfer(&req)?;
        if rx.len() < 3 || rx[0] != CMD_DAP_TRANSFER {
            return Err("DAP_Transfer 响应无效".into());
        }
        let done = rx[1] as usize;
        let ack = rx[2] & 0x07;
        if done != ops.len() || ack != DAP_TRANSFER_OK {
            return Err(format!(
                "SWD 传输失败 (done={done}/{}, ack=0x{ack:x})",
                ops.len()
            ));
        }
        let need = 3 + read_count * 4;
        if rx.len() < need {
            return Err(format!("DAP_Transfer 数据不足 ({}/{need})", rx.len()));
        }
        let mut out = Vec::with_capacity(read_count);
        for i in 0..read_count {
            let s = 3 + i * 4;
            out.push(u32::from_le_bytes(rx[s..s + 4].try_into().unwrap()));
        }
        Ok(out)
    }

    fn clear_abort(&mut self) {
        self.select_zero = false;
        self.csw_width = None;
        let _ = self.raw_transfer(&[(DP_WRITE_ABORT, Some(DP_ABORT_CLEAR_ALL))]);
    }

    fn transfer_checked(&mut self, ops: &[(u8, Option<u32>)]) -> R<Vec<u32>> {
        match self.raw_transfer(ops) {
            Ok(v) => Ok(v),
            Err(e) => {
                self.clear_abort();
                Err(e)
            }
        }
    }

    fn ensure_select_zero_ops(&self, ops: &mut Vec<(u8, Option<u32>)>) {
        if !self.select_zero {
            ops.push((DP_WRITE_SELECT, Some(0)));
        }
    }

    fn ensure_csw_ops(&self, width: usize, ops: &mut Vec<(u8, Option<u32>)>) {
        if self.csw_width != Some(width) {
            ops.push((AP_WRITE_CSW, Some(csw_for_width(self.csw_base, width))));
        }
    }

    fn read_words_block(&mut self, addr: u32, count: usize) -> R<Vec<u32>> {
        let mut setup = Vec::with_capacity(3);
        self.ensure_select_zero_ops(&mut setup);
        self.ensure_csw_ops(4, &mut setup);
        setup.push((AP_WRITE_TAR, Some(addr)));
        self.transfer_checked(&setup)?;
        self.select_zero = true;
        self.csw_width = Some(4);

        let mut req = [0u8; 5];
        req[0] = CMD_DAP_TRANSFER_BLOCK;
        req[1] = 0x00;
        req[2..4].copy_from_slice(&(count as u16).to_le_bytes());
        req[4] = AP_READ_DRW;
        let rx = match self.usb.xfer(&req) {
            Ok(v) => v,
            Err(e) => {
                self.clear_abort();
                return Err(e);
            }
        };
        if rx.len() < 4 || rx[0] != CMD_DAP_TRANSFER_BLOCK {
            self.clear_abort();
            return Err("DAP_TransferBlock 读响应无效".into());
        }
        let done = u16::from_le_bytes([rx[1], rx[2]]) as usize;
        let ack = rx[3] & 0x07;
        if done != count || ack != DAP_TRANSFER_OK || rx.len() < 4 + count * 4 {
            self.clear_abort();
            return Err(format!("SWD 块读失败 (done={done}/{count}, ack=0x{ack:x})"));
        }
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let s = 4 + i * 4;
            out.push(u32::from_le_bytes(rx[s..s + 4].try_into().unwrap()));
        }
        Ok(out)
    }

    fn write_words_block(&mut self, addr: u32, words: &[u32]) -> R<()> {
        if words.len() == 1 {
            let mut ops = Vec::with_capacity(4);
            self.ensure_select_zero_ops(&mut ops);
            self.ensure_csw_ops(4, &mut ops);
            ops.push((AP_WRITE_TAR, Some(addr)));
            ops.push((AP_WRITE_DRW, Some(words[0])));
            self.transfer_checked(&ops)?;
            self.select_zero = true;
            self.csw_width = Some(4);
            return Ok(());
        }
        let mut setup = Vec::with_capacity(3);
        self.ensure_select_zero_ops(&mut setup);
        self.ensure_csw_ops(4, &mut setup);
        setup.push((AP_WRITE_TAR, Some(addr)));
        self.transfer_checked(&setup)?;
        self.select_zero = true;
        self.csw_width = Some(4);

        let mut req = Vec::with_capacity(5 + words.len() * 4);
        req.push(CMD_DAP_TRANSFER_BLOCK);
        req.push(0x00);
        req.extend_from_slice(&(words.len() as u16).to_le_bytes());
        req.push(AP_WRITE_DRW);
        for &w in words {
            req.extend_from_slice(&w.to_le_bytes());
        }
        let rx = match self.usb.xfer(&req) {
            Ok(v) => v,
            Err(e) => {
                self.clear_abort();
                return Err(e);
            }
        };
        if rx.len() < 4 || rx[0] != CMD_DAP_TRANSFER_BLOCK {
            self.clear_abort();
            return Err("DAP_TransferBlock 写响应无效".into());
        }
        let done = u16::from_le_bytes([rx[1], rx[2]]) as usize;
        let ack = rx[3] & 0x07;
        if done != words.len() || ack != DAP_TRANSFER_OK {
            self.clear_abort();
            return Err(format!(
                "SWD 块写失败 (done={done}/{}, ack=0x{ack:x})",
                words.len()
            ));
        }
        Ok(())
    }

    fn read_narrow(&mut self, addr: u32, width: usize) -> R<u32> {
        let mut ops = Vec::with_capacity(4);
        self.ensure_select_zero_ops(&mut ops);
        self.ensure_csw_ops(width, &mut ops);
        ops.push((AP_WRITE_TAR, Some(addr)));
        ops.push((AP_READ_DRW, None));
        let vals = self.transfer_checked(&ops)?;
        self.select_zero = true;
        self.csw_width = Some(width);
        let shift = 8 * (addr & 3);
        let mask = if width == 1 { 0xFF } else { 0xFFFF };
        Ok((vals[0] >> shift) & mask)
    }

    fn write_narrow(&mut self, addr: u32, width: usize, value: u32) -> R<()> {
        let shift = 8 * (addr & 3);
        let lane_val = value << shift;
        let mut ops = Vec::with_capacity(4);
        self.ensure_select_zero_ops(&mut ops);
        self.ensure_csw_ops(width, &mut ops);
        ops.push((AP_WRITE_TAR, Some(addr)));
        ops.push((AP_WRITE_DRW, Some(lane_val)));
        self.transfer_checked(&ops)?;
        self.select_zero = true;
        self.csw_width = Some(width);
        Ok(())
    }

    fn connect_swd(&mut self, speed_khz: u32) -> R<()> {
        let rx = self.usb.xfer(&[CMD_DAP_CONNECT, DAP_PORT_SWD])?;
        if rx.len() < 2 || rx[0] != CMD_DAP_CONNECT || rx[1] != DAP_PORT_SWD {
            return Err("DAP_Connect(SWD) 失败".into());
        }
        let hz = speed_khz.clamp(100, 50_000) * 1000;
        let mut clk = [0u8; 5];
        clk[0] = CMD_DAP_SWJ_CLOCK;
        clk[1..5].copy_from_slice(&hz.to_le_bytes());
        let rx = self.usb.xfer(&clk)?;
        if rx.len() < 2 || rx[0] != CMD_DAP_SWJ_CLOCK || rx[1] != DAP_OK {
            return Err("DAP_SWJ_Clock 失败".into());
        }
        let mut tcfg = [0u8; 6];
        tcfg[0] = CMD_DAP_TRANSFER_CONFIGURE;
        tcfg[1] = 0; // idle cycles
        tcfg[2..4].copy_from_slice(&100u16.to_le_bytes()); // wait retries
        tcfg[4..6].copy_from_slice(&0u16.to_le_bytes()); // match retries
        let rx = self.usb.xfer(&tcfg)?;
        if rx.len() < 2 || rx[0] != CMD_DAP_TRANSFER_CONFIGURE || rx[1] != DAP_OK {
            return Err("DAP_TransferConfigure 失败".into());
        }
        let rx = self.usb.xfer(&[CMD_DAP_SWD_CONFIGURE, 0x00])?;
        if rx.len() < 2 || rx[0] != CMD_DAP_SWD_CONFIGURE || rx[1] != DAP_OK {
            return Err("DAP_SWD_Configure 失败".into());
        }

        // JTAG-to-SWD switch sequence (56 high, 0xE79E, 56 high, 8 low)
        let mut last_err = String::new();
        for _ in 0..2 {
            self.swj_sequence(56, &[0xFF; 7])?;
            self.swj_sequence(16, &[0x9E, 0xE7])?;
            self.swj_sequence(56, &[0xFF; 7])?;
            self.swj_sequence(8, &[0x00])?;
            match self.raw_transfer(&[(DP_READ_IDCODE, None)]) {
                Ok(v) if v[0] != 0 && v[0] != 0xFFFF_FFFF => {
                    last_err.clear();
                    break;
                }
                Ok(v) => last_err = format!("DPIDR 无效: 0x{:08x}", v[0]),
                Err(e) => last_err = e,
            }
        }
        if !last_err.is_empty() {
            return Err(format!("SWD 目标无响应 · {last_err}"));
        }

        self.raw_transfer(&[
            (DP_WRITE_ABORT, Some(DP_ABORT_CLEAR_ALL)),
            (DP_WRITE_SELECT, Some(0)),
            (DP_WRITE_CTRL_STAT, Some(DP_PWRUP_REQ)),
        ])?;
        let deadline = Instant::now() + Duration::from_millis(200);
        let mut powered = false;
        while Instant::now() < deadline {
            let st = self.raw_transfer(&[(DP_READ_CTRL_STAT, None)])?[0];
            if (st & DP_PWRUP_ACK) == DP_PWRUP_ACK {
                powered = true;
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        if !powered {
            return Err("SWD 调试域上电超时".into());
        }

        let csw = self.raw_transfer(&[(AP_READ_CSW, None)])?[0];
        let upper = csw & !0x3F;
        self.csw_base = if upper == 0 {
            DEFAULT_CSW_BASE
        } else {
            upper | 0x10
        };
        self.select_zero = true;
        self.csw_width = None;
        // Read-only probe check confirming MEM-AP reaches target DHCSR without halting/writing.
        let _ = self.word(DHCSR)?;
        Ok(())
    }
}

impl Drop for CmsisDapBackend {
    fn drop(&mut self) {
        if self.halted {
            let _ = self.resume();
        }
        let _ = self.usb.xfer(&[CMD_DAP_DISCONNECT]);
        self.usb.release();
    }
}

impl Backend for CmsisDapBackend {
    fn coalesce_limits(&self) -> (u32, usize) {
        // Rewriting AP.TAR costs ~1 SWD txn (~11 us), whereas bridging a 64B dead gap wastes ~16 txns.
        (4, 256)
    }

    fn batch(&mut self, blocks: &[ReadBlock]) -> R<Option<Vec<Vec<u8>>>> {
        let Some(packets) = pack_transfer_packets(blocks, self.usb.packet_size) else {
            return Ok(None);
        };
        if !self.select_zero || self.csw_width != Some(4) {
            let mut ops = Vec::with_capacity(2);
            self.ensure_select_zero_ops(&mut ops);
            self.ensure_csw_ops(4, &mut ops);
            self.transfer_checked(&ops)?;
            self.select_zero = true;
            self.csw_width = Some(4);
        }
        let mut results: Vec<Vec<u8>> = blocks.iter().map(|b| vec![0u8; b.len]).collect();
        let res = self.usb.exec_transfers(&packets, |pkt, rx| {
            if rx.len() < 3 || rx[0] != CMD_DAP_TRANSFER {
                return Err("CMSIS-DAP 批量响应无效".into());
            }
            let done = rx[1];
            let ack = rx[2] & 0x07;
            if done != pkt.op_count || ack != DAP_TRANSFER_OK {
                return Err(format!(
                    "CMSIS-DAP 批量传输错误 (done={done}/{}, ack=0x{ack:x})",
                    pkt.op_count
                ));
            }
            let need = 3 + pkt.words.len() * 4;
            if rx.len() < need {
                return Err(format!("CMSIS-DAP 批量响应截断 ({}/{need})", rx.len()));
            }
            for (i, &(bi, off)) in pkt.words.iter().enumerate() {
                let s = 3 + i * 4;
                results[bi][off..off + 4].copy_from_slice(&rx[s..s + 4]);
            }
            Ok(())
        });
        if let Err(e) = res {
            self.clear_abort();
            return Err(e);
        }
        Ok(Some(results))
    }

    fn read(&mut self, mut a: u32, mut b: &mut [u8]) -> R<()> {
        let max_words = (self.usb.packet_size.saturating_sub(4) / 4).max(1);
        while !b.is_empty() {
            if (a & 3) != 0 || b.len() < 4 {
                let w = if (a & 1) == 0 && b.len() >= 2 { 2 } else { 1 };
                let v = self.read_narrow(a, w)?;
                b[..w].copy_from_slice(&v.to_le_bytes()[..w]);
                a = a.wrapping_add(w as u32);
                b = &mut b[w..];
                continue;
            }
            let until_1k = (0x400 - (a & 0x3FF)) as usize;
            let n_words = (b.len() / 4).min(max_words).min(until_1k / 4).max(1);
            let words = self.read_words_block(a, n_words)?;
            for (i, w) in words.into_iter().enumerate() {
                b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
            }
            let bytes = n_words * 4;
            a = a.wrapping_add(bytes as u32);
            b = &mut b[bytes..];
        }
        Ok(())
    }

    fn write(&mut self, mut a: u32, mut b: &[u8]) -> R<()> {
        let max_words = (self.usb.packet_size.saturating_sub(5) / 4).max(1);
        while !b.is_empty() {
            if (a & 3) != 0 || b.len() < 4 {
                let w = if (a & 1) == 0 && b.len() >= 2 { 2 } else { 1 };
                let mut tmp = [0u8; 4];
                tmp[..w].copy_from_slice(&b[..w]);
                self.write_narrow(a, w, u32::from_le_bytes(tmp))?;
                a = a.wrapping_add(w as u32);
                b = &b[w..];
                continue;
            }
            let until_1k = (0x400 - (a & 0x3FF)) as usize;
            let n_words = (b.len() / 4).min(max_words).min(until_1k / 4).max(1);
            let words: Vec<u32> = b[..n_words * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c))
                .collect();
            self.write_words_block(a, &words)?;
            let bytes = n_words * 4;
            a = a.wrapping_add(bytes as u32);
            b = &b[bytes..];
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
        // Transient WAIT/FAULT during reset pulse is expected.
        let _ = self.put(AIRCR, AIRCR_SYSRESETREQ);
        thread::sleep(Duration::from_millis(30));
        self.clear_abort();
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if let Ok(dhcsr) = self.word(DHCSR) {
                if !halt || (dhcsr & DHCSR_S_HALT) != 0 {
                    if !halt {
                        let _ = self.put(DEMCR, demcr & !DEMCR_VC_CORERESET);
                    }
                    self.halted = halt;
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err("目标复位超时".into())
    }
}

pub(super) fn open(target: &str, _device: &str, speed: u32) -> R<Driver> {
    let candidates = scan_v2_candidates(Path::new("/sys/bus/usb/devices"), target);
    if candidates.is_empty() {
        return Err("未找到匹配的 CMSIS-DAP v2 Bulk 接口".into());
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
        let _ = usb.xfer(&[CMD_DAP_DISCONNECT]);
        let mut backend = CmsisDapBackend {
            usb,
            csw_base: DEFAULT_CSW_BASE,
            csw_width: None,
            select_zero: false,
            halted: false,
        };
        let caps = match backend.dap_info(DAP_INFO_CAPS) {
            Ok(c) if !c.is_empty() && (c[0] & 0x01) != 0 => c,
            Ok(_) => {
                errors.push(format!("{} ({}) 不支持 SWD", cand.product, cand.serial));
                continue;
            }
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let _ = caps; // 2-byte v2 capabilities accepted (SWD bit checked above).
        if let Ok(ps) = backend.dap_info(DAP_INFO_PACKET_SIZE) {
            let pkt_size = match ps.len() {
                2.. => u16::from_le_bytes([ps[0], ps[1]]) as usize,
                1 => ps[0] as usize,
                _ => backend.usb.packet_size,
            };
            if pkt_size >= 16 {
                backend.usb.packet_size = pkt_size.min(1024);
            }
        }
        if let Ok(pc) = backend.dap_info(DAP_INFO_PACKET_COUNT) {
            if let Some(&cnt) = pc.first() {
                backend.usb.max_in_flight = (cnt as usize).clamp(1, MAX_PIPELINE_DEPTH);
            }
        }
        match backend.connect_swd(speed) {
            Ok(()) => return Ok(Box::new(backend)),
            Err(e) => errors.push(format!("{} ({}) · {e}", cand.product, cand.serial)),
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
    fn parses_vendor_v2_and_skips_hid_cdc_msc() {
        let raw: Vec<u8> = vec![
            // Configuration header (9B)
            9, 0x02, 0x40, 0x00, 3, 1, 0, 0x80, 50,
            // Interface 0: Vendor CMSIS-DAP v2, Bulk OUT 0x01, Bulk IN 0x81, 64B
            9, 0x04, 0, 0, 2, 0xFF, 0x00, 0x00, 4,
            7, 0x05, 0x01, 0x02, 64, 0, 0,
            7, 0x05, 0x81, 0x02, 64, 0, 0,
            // Interface 1: HID CMSIS-DAP v1, Interrupt endpoints (must be skipped)
            9, 0x04, 1, 0, 2, 0x03, 0x00, 0x00, 5,
            7, 0x05, 0x02, 0x03, 64, 0, 1,
            7, 0x05, 0x82, 0x03, 64, 0, 1,
            // Interface 2: CDC (must be skipped)
            9, 0x04, 2, 0, 2, 0x0A, 0x00, 0x00, 6,
            7, 0x05, 0x03, 0x02, 64, 0, 0,
            7, 0x05, 0x83, 0x02, 64, 0, 0,
        ];
        assert_eq!(
            parse_v2_interfaces(&raw),
            vec![BulkIface {
                iface_num: 0,
                ep_out: 0x01,
                ep_in: 0x81,
                max_packet: 64,
            }]
        );
    }

    #[test]
    fn packs_dispersed_contiguous_and_1k_tar_boundary() {
        // 10 dispersed words fit in exactly one 64B DAP_Transfer packet (3 + 10*6 = 63B req).
        let disp: Vec<ReadBlock> = (0..10).map(|i| block(0x2000_0000 + i * 0x40, 1)).collect();
        let pkts = pack_transfer_packets(&disp, 64).unwrap();
        assert_eq!(pkts.len(), 1);
        assert_eq!(pkts[0].req.len(), 63);
        assert_eq!(pkts[0].op_count, 20);
        assert_eq!(pkts[0].words.len(), 10);

        // 16 dispersed words split cleanly into two self-contained packets (10 + 6).
        let disp16: Vec<ReadBlock> = (0..16).map(|i| block(0x2000_0000 + i * 0x40, 1)).collect();
        let pkts16 = pack_transfer_packets(&disp16, 64).unwrap();
        assert_eq!(pkts16.len(), 2);
        assert_eq!(pkts16[0].words.len(), 10);
        assert_eq!(pkts16[1].words.len(), 6);

        // Contiguous block crossing 0x2000_0400 (1 KiB boundary) MUST re-emit AP_WRITE_TAR.
        let cross = vec![block(0x2000_03FC, 2)];
        let pc = pack_transfer_packets(&cross, 64).unwrap();
        assert_eq!(pc.len(), 1);
        // Ops: TAR(0x200003FC), DRW, TAR(0x20000400), DRW => 4 ops
        assert_eq!(pc[0].op_count, 4);
        assert_eq!(pc[0].req[3], AP_WRITE_TAR);
        assert_eq!(pc[0].req[9], AP_WRITE_TAR);
        assert_eq!(
            u32::from_le_bytes(pc[0].req[10..14].try_into().unwrap()),
            0x2000_0400
        );

        // 64 contiguous words pack at 15 words/packet on 64B (3 + 15*4 = 63B resp) => 5 packets.
        let big = vec![block(0x2000_0000, 64)];
        let pb = pack_transfer_packets(&big, 64).unwrap();
        assert_eq!(pb.len(), 5);
        assert_eq!(pb[0].words.len(), 15);
        assert_eq!(pb[4].words.len(), 4);
    }

    #[test]
    fn target_selector_accepts_empty_serial_and_vid_pid() {
        assert!(target_matches("", "faed", "4873", "d5671773"));
        assert!(target_matches("auto", "faed", "4873", "d5671773"));
        assert!(target_matches("d5671773", "faed", "4873", "d5671773"));
        assert!(!target_matches("other", "faed", "4873", "d5671773"));
        assert!(target_matches("FAED:4873", "faed", "4873", "d5671773"));
        assert!(target_matches("faed:4873:d5671773", "faed", "4873", "d5671773"));
        assert!(!target_matches("faed:4873:wrong", "faed", "4873", "d5671773"));
    }

    #[test]
    #[ignore = "需要连接真实 CMSIS-DAP v2 探针与运行中 STM32F407IG 目标板（纯只读验证）"]
    fn live_cmsis_dap_readonly_benchmark() {
        let mut d = open("", "STM32F407IG", 4000).expect("CMSIS-DAP v2 连接失败");
        let idcode = d.word(0xE004_2000).expect("读取 DBGMCU_IDCODE 失败");
        println!("DBGMCU_IDCODE = 0x{idcode:08x}");
        let tick0 = d.word(0x2000_0994).expect("读取 uwTick 失败");
        thread::sleep(Duration::from_millis(20));
        let tick1 = d.word(0x2000_0994).expect("二次读取 uwTick 失败");
        println!("uwTick: {tick0} -> {tick1} (delta={})", tick1.wrapping_sub(tick0));
        assert!(tick1.wrapping_sub(tick0) >= 5, "uwTick 未递增");

        // Verify narrow (8/16-bit), unaligned, multi-packet, and 1 KiB boundary reads on read-only Flash.
        let flash_ref = d.bytes(0x0800_0000, 72).expect("Flash 批量读失败");
        assert_eq!(d.bytes(0x0800_0001, 1).unwrap(), &flash_ref[1..2]);
        assert_eq!(d.bytes(0x0800_0002, 2).unwrap(), &flash_ref[2..4]);
        assert_eq!(d.bytes(0x0800_0001, 7).unwrap(), &flash_ref[1..8]);
        let cross_ref_a = d.word(0x0800_03FC).unwrap().to_le_bytes();
        let cross_ref_b = d.word(0x0800_0400).unwrap().to_le_bytes();
        let mut cross_expected = [0u8; 8];
        cross_expected[..4].copy_from_slice(&cross_ref_a);
        cross_expected[4..].copy_from_slice(&cross_ref_b);
        assert_eq!(d.bytes(0x0800_03FC, 8).unwrap(), cross_expected);
        let cross_batch = d
            .batch(&[block(0x0800_03FC, 2)])
            .unwrap()
            .unwrap();
        assert_eq!(cross_batch[0], cross_expected);
        println!("Flash byte/halfword/unaligned/1KiB-cross reads OK");

        let cases: Vec<(&str, Vec<ReadBlock>)> = vec![
            ("1ch (4B)", vec![block(0x2000_0994, 1)]),
            ("4ch contig (16B)", vec![block(0x2000_0990, 4)]),
            ("16ch contig (64B)", vec![block(0x2000_0980, 16)]),
            ("64ch contig (256B)", vec![block(0x2000_0900, 64)]),
            (
                "4ch dispersed",
                (0..4).map(|i| block(0x2000_0900 + i * 0x40, 1)).collect(),
            ),
            (
                "10ch dispersed",
                (0..10).map(|i| block(0x2000_0900 + i * 0x40, 1)).collect(),
            ),
            (
                "16ch dispersed",
                (0..16).map(|i| block(0x2000_0900 + i * 0x40, 1)).collect(),
            ),
            (
                "64ch dispersed",
                (0..64).map(|i| block(0x2000_0800 + i * 0x40, 1)).collect(),
            ),
        ];
        for (label, blocks) in cases {
            let n = 400usize;
            // Warm up
            let _ = d.batch(&blocks).unwrap().unwrap();
            let t0 = Instant::now();
            for _ in 0..n {
                let res = d.batch(&blocks).unwrap().unwrap();
                assert_eq!(res.len(), blocks.len());
            }
            let dt = t0.elapsed().as_secs_f64();
            let hz = n as f64 / dt;
            let ms = dt * 1000.0 / n as f64;
            println!("{label:<20} {hz:9.1} Hz  ({ms:.3} ms/poll)");
        }
        drop(d);

        let found = super::super::discover_probes();
        assert!(
            found.contains("cmsis-dap"),
            "discover_probes 未发现 CMSIS-DAP: {found}"
        );
        println!("discover_probes OK: {found}");

        // End-to-end Recording check via `cmsis-dap:` (read-only uwTick + 3 dispersed Flash words).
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
        r.connect_in_place("cmsis-dap:", &proj, 4000, 0.2, false, true)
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
            "Recording cmsis-dap: err={err:?}, rate={hz:.1} Hz, uwTick={last_tick:.0}, f0=0x{:08x}",
            f0 as u32
        );
        assert_eq!(err, "");
        assert!(last_tick >= tick1 as f64, "uwTick 未更新: {last_tick} < {tick1}");
        assert_eq!(
            f0 as u32,
            u32::from_le_bytes(flash_ref[0..4].try_into().unwrap())
        );
        assert!(hz > 3000.0, "4 路离散实时采样率低于预期: {hz:.1} Hz");
    }
}
