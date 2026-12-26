use super::*;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::Instant,
};

const RAM: u32 = 0x20000000;
fn project(two: bool) -> String {
    let mut w = vec![json!({"manual":true,"name":"x","addr":RAM,"dtype":"u32"})];
    if two {
        w.push(json!({"manual":true,"name":"y","addr":RAM+512,"dtype":"u32"}))
    }
    json!({"profile":{"target":{"device":"STM32F407IG"},"watch":w},"symbols":[]}).to_string()
}
fn wait(mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(4), "等待采样超时");
        thread::sleep(Duration::from_millis(5))
    }
}
fn json(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}
fn server(
    handle: impl FnOnce(TcpStream) -> Vec<String> + Send + 'static,
) -> (String, thread::JoinHandle<Vec<String>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let worker = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        s.set_nodelay(true).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        handle(s)
    });
    (addr, worker)
}
fn byte(s: &mut TcpStream) -> u8 {
    let mut b = [0];
    s.read_exact(&mut b).unwrap();
    b[0]
}
fn send(s: &mut TcpStream, p: &str) {
    let sum = p.bytes().fold(0u8, u8::wrapping_add);
    s.write_all(format!("${p}#{sum:02x}").as_bytes()).unwrap()
}
fn receive(s: &mut TcpStream) -> Vec<u8> {
    match byte(s) {
        3 => return vec![3],
        b'$' => (),
        x => panic!("unexpected {x}"),
    }
    let mut v = vec![];
    loop {
        let x = byte(s);
        if x == b'#' {
            break;
        }
        v.push(x)
    }
    let sum = v.iter().copied().fold(0u8, u8::wrapping_add);
    assert_eq!([byte(s), byte(s)], format!("{sum:02x}").as_bytes());
    v
}
fn rsp(mut s: TcpStream) -> Vec<String> {
    let first = receive(&mut s);
    assert!(first.starts_with(b"qSupported"));
    s.write_all(b"-").unwrap();
    assert_eq!(receive(&mut s), first);
    s.write_all(b"+$bad#00").unwrap();
    assert_eq!(byte(&mut s), b'-');
    send(&mut s, "QStartNoAckMode+;PacketSize=80");
    assert_eq!(byte(&mut s), b'+');
    assert_eq!(receive(&mut s), b"QStartNoAckMode");
    s.write_all(b"+").unwrap();
    send(&mut s, "OK");
    assert_eq!(byte(&mut s), b'+');
    let mut log = vec![];
    loop {
        let raw = receive(&mut s);
        let p = String::from_utf8_lossy(&raw);
        log.push(p.to_string());
        match raw[0] {
            b'm' => {
                let (a, n) = p[1..].split_once(',').unwrap();
                let n = usize::from_str_radix(n, 16).unwrap();
                if n == 4 && a == "20000000" {
                    send(&mut s, "2a0*\"")
                } else if a == "20000200" {
                    send(&mut s, "07000000")
                } else {
                    send(&mut s, &"00".repeat(n))
                }
            }
            b'X' => send(&mut s, if p.starts_with("X20000010") { "OK" } else { "" }),
            b'M' => send(
                &mut s,
                if p.starts_with("Me000edf0") {
                    "E01"
                } else {
                    "OK"
                },
            ),
            3 => send(&mut s, "T05"),
            b'c' => (),
            b'q' => {
                send(&mut s, "O6869");
                send(&mut s, "OK")
            }
            b'g' => send(&mut s, &"01000000".repeat(17)),
            b'p' => send(&mut s, "00000000"),
            b'D' => {
                send(&mut s, "OK");
                break;
            }
            _ => panic!("{p}"),
        }
    }
    log
}
#[test]
fn gdb_recording_watch_control_fault_and_detach() {
    let (addr, worker) = server(rsp);
    let mut r = Recording::default();
    r.connect_in_place(
        &format!("gdb:{addr}"),
        &project(false),
        4000,
        2.,
        false,
        true,
    )
    .unwrap();
    wait(|| {
        r.pump();
        r.at(0, 1.) == 42.
    });
    assert_eq!(r.update_live_watches(&project(true)).unwrap(), ["x", "y"]);
    wait(|| {
        r.pump();
        r.at(1, 1.) == 7.
    });
    assert_eq!(json(r.read_svd_registers("[536870912]"))["536870912"], 42);
    assert_eq!(json(r.read_memory_page(RAM, 256, 4, ""))["page_size"], 256);
    wait(|| r.read_raw_hex(RAM, 4) == "2A000000");
    r.write_memory_bytes(RAM + 16, "23247D2A").unwrap();
    r.write_variable(RAM, "u32", 0, 0, "99").unwrap();
    r.set_paused(true).unwrap();
    assert_eq!(
        json(r.diagnose_live_fault("", "", "STM32F407IG", "", true))["ok"],
        true
    );
    r.set_paused(false).unwrap();
    r.reset_target(true).unwrap();
    r.reset_target(false).unwrap();
    r.disconnect_in_place();
    let log = worker.join().unwrap();
    for cmd in [
        "X20000010,4:}\x03}\x04}]}\n",
        "M20000000,4:63000000",
        "g",
        "p11",
        "p12",
        "\x03",
        "c",
        "qRcmd,72657365742072756e",
        "qRcmd,72657365742068616c74",
    ] {
        assert!(log.iter().any(|s| s == cmd), "{cmd:?} {log:?}")
    }
    assert_eq!(log.last().unwrap(), "D");
}
fn tcl(s: TcpStream) -> Vec<String> {
    let mut io = BufReader::new(s);
    let mut log = vec![];
    loop {
        let mut frame = vec![];
        if io.read_until(26, &mut frame).unwrap() == 0 {
            break;
        }
        assert_eq!(frame.pop(), Some(26));
        let text = String::from_utf8(frame).unwrap();
        let cmd = if text == "_ld_p" {
            text.as_str()
        } else {
            text.strip_prefix("if {[catch {")
                .unwrap()
                .split_once("} _ld_r]")
                .unwrap()
                .0
        };
        log.push(cmd.to_string());
        let reply = if cmd.starts_with("proc _ld_p") {
            assert!(
                cmd.contains("read_memory 0x20000000 32 1")
                    && cmd.contains("read_memory 0x20000200 32 1")
            );
            "OK:"
        } else if cmd == "_ld_p" || cmd.starts_with("set _ld_batch") {
            "OK:42|0x7"
        } else if cmd.starts_with("read_memory 0xe000edf0") {
            "OK:0x30000"
        } else if cmd.starts_with("read_memory 0xe000edf8") {
            "OK:0"
        } else if cmd.starts_with("read_memory") {
            "ERR:invalid command name read_memory"
        } else if cmd.starts_with("capture {mdw") {
            "OK:0x20000000: 0000002a"
        } else if cmd.starts_with("capture {mdh") {
            "OK:0x20000000: 1234"
        } else if cmd.starts_with("capture {mdb") {
            "OK:0x20000000: 56"
        } else if cmd.starts_with("write_memory 0x20000004") {
            "ERR:invalid command name write_memory"
        } else {
            "OK:"
        };
        io.get_mut()
            .write_all(format!("{reply}\x1a").as_bytes())
            .unwrap()
    }
    log
}
#[test]
fn openocd_recording_batch_legacy_and_control() {
    let (addr, worker) = server(tcl);
    let mut r = Recording::default();
    r.connect_in_place(
        &format!("openocd:{addr}"),
        &project(true),
        4000,
        2.,
        false,
        true,
    )
    .unwrap();
    wait(|| {
        r.pump();
        r.at(0, 1.) == 42. && r.at(1, 1.) == 7.
    });
    assert_eq!(json(r.read_svd_registers("[536870912]"))["536870912"], 42);
    wait(|| r.read_raw_hex(RAM, 2) == "3412");
    wait(|| r.read_raw_hex(RAM, 1) == "56");
    r.write_variable(RAM, "u32", 0, 0, "17").unwrap();
    r.write_variable(RAM + 4, "u8", 0, 0, "17").unwrap();
    r.write_variable(RAM + 4, "u32", 0, 0, "17").unwrap();
    r.set_paused(true).unwrap();
    r.diagnose_live_fault("", "", "", "", true);
    r.set_paused(false).unwrap();
    r.reset_target(true).unwrap();
    r.reset_target(false).unwrap();
    r.disconnect_in_place();
    let log = worker.join().unwrap();
    for c in [
        "proc _ld_p",
        "_ld_p",
        "halt",
        "resume",
        "reset run",
        "reset halt",
        "write_memory 0x20000000 32 {0x11}",
        "mwb 0x20000004 0x11",
        "mww 0x20000004 0x11",
        "read_memory 0xe000edf8 32 1",
    ] {
        assert!(
            log.iter().any(|v| v == c || (c == "proc _ld_p" && v.starts_with(c))),
            "{c} {log:?}"
        )
    }
}
#[test]
fn route_fallback_split_io_and_detach() {
    let (a, x) = server(rsp);
    let (b, y) = server(rsp);
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mode = format!("multi:0x20000000-0x20000003@gdb:{closed}|gdb:{a};*@gdb:{b}");
    let startup = Startup::default();
    let mut router = MultiProbeRouter::open(&mode, "", 4000, &startup.clone()).unwrap();
    assert_eq!(router.bytes(RAM, 8).unwrap(), [42, 0, 0, 0, 0, 0, 0, 0]);
    router.write(RAM, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    drop(router);
    for (log, cmd) in [
        (x.join().unwrap(), "M20000000,4:01020304"),
        (y.join().unwrap(), "M20000004,4:05060708"),
    ] {
        assert!(log.iter().any(|v| v == cmd));
        assert_eq!(log.last().unwrap(), "D")
    }
    assert!(validate("multi:10-20@gdb:;20-30@gdb:").is_err())
}
struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/t7-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn discovery_usb_aliases_and_tools() {
    use discovery::*;
    let root = Temp::new("usb");
    for (i, (vid, pid, name, sn)) in [
        ("0483", "374b", "ST", "ABCD"),
        ("1366", "0101", "J-Link", "000123"),
        ("1366", "0101", "J-Link", "123"),
        ("ffff", "0001", "DAPLink", "DAP"),
        ("1234", "5678", "other", "other"),
    ]
    .iter()
    .enumerate()
    {
        let dir = root.0.join(i.to_string());
        fs::create_dir_all(&dir).unwrap();
        for (k, v) in [
            ("idVendor", vid),
            ("idProduct", pid),
            ("product", name),
            ("serial", sn),
        ] {
            fs::write(dir.join(k), v).unwrap()
        }
    }
    let list = merge(scan(&root.0));
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["mode"], "stlink:ABCD");
    assert_eq!(list[1]["mode"], "jlink:123");
    assert_eq!(list[2]["driver"], "cmsis-dap");
    assert_eq!(normalize_probe_id("CMSIS_DAP"), Some("cmsis-dap"));
    assert_eq!(parse_host_port("[::1]:6666"), Some(("::1", 6666)));
    assert_eq!(parse_host_port(":42"), Some(("127.0.0.1", 42)));
    assert!(parse_host_port("abc").is_none());
    assert_eq!(
        resolve_openocd_target_script("STM32H723VG", None),
        "target/stm32h7x.cfg"
    );
    assert_eq!(resolve_probe_rs_chip("STM32H723VG")[1], "STM32H723VGTx");
    let tools = launch::Tools::default();
    for name in ["openocd", "pyocd", "ST-LINK_gdbserver", "probe-rs"] {
        assert!(tools.find(name, None).unwrap_err().contains("请安装"))
    }
}

#[cfg(target_os = "linux")]
#[test]
fn managed_servers_reaped_after_recording_disconnect() {
    use std::os::unix::fs::PermissionsExt;
    // Isolate path overrides from every other test, including concurrent Qt tests.
    if let Some(dir) = std::env::var_os("T7_MOCK_DIR") {
        let path = PathBuf::from(dir).join("pid");
        for mode in [
            "openocd:interface/cmsis-dap.cfg+target/stm32f4x.cfg",
            "pyocd:TEST",
            #[cfg(not(feature = "probe-rs"))]
            "stlink:ST_TEST",
            #[cfg(not(feature = "probe-rs"))]
            "probe-rs:1234:5678:PROBE_TEST",
        ] {
            let mut r = Recording::default();
            r.connect_in_place(mode, &project(false), 4000, 5., false, true)
                .unwrap();
            wait(|| {
                r.pump();
                r.at(0, 1.) == 42.
            });
            let id = fs::read_to_string(&path).unwrap();
            let proc = PathBuf::from(format!("/proc/{id}"));
            assert!(proc.exists());
            r.disconnect_in_place();
            assert!(!proc.exists(), "残留进程 {id}");
        }
        fs::remove_file(&path).unwrap();
        let mut r = Recording::default();
        r.connect_in_place("pyocd:BLOCK", &project(false), 4000, 5., false, false)
            .unwrap();
        wait(|| fs::read_to_string(&path).is_ok_and(|s| !s.is_empty()));
        assert_eq!(r.probe_startup(), "pending");
        let id = fs::read_to_string(&path).unwrap();
        let start = Instant::now();
        r.disconnect_in_place();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(!PathBuf::from(format!("/proc/{id}")).exists());
        return;
    }
    let dir = Temp::new("service");
    let script = dir.0.join("mock");
    fs::write(
        &script,
        r#"#!/usr/bin/env python3
import os, sys, socket, re, pathlib, signal
assert os.getpid() == os.getpgrp()
pathlib.Path(__file__).with_name("pid").write_text(str(os.getpid()))
signal.signal(signal.SIGTERM, signal.SIG_IGN)
for fd in (1, 2):
    os.write(fd, b'x' * 200000)
args=sys.argv
if '--help' in args:
    print('--gdb-connection-string --speed --probe')
    sys.exit(0)
gdb='-f' not in args or 'gdbserver' in args
if 'BLOCK' in args:
    signal.pause()
if 'gdb' in args:
    assert '--speed' in args
    assert args[args.index('--probe')+1]=='1234:5678:PROBE_TEST'
    port=int(args[args.index('--gdb-connection-string')+1].split(':')[1])
elif gdb:
    if '-u' in args: assert args[args.index('-u')+1]=='TEST'
    else: assert args[args.index('-i')+1]=='ST_TEST'
    port=int(args[args.index('-p')+1])
else:
    assert 'interface/cmsis-dap.cfg' in args and 'target/stm32f4x.cfg' in args
    port=int(re.search(r'tcl_port (\d+)', ' '.join(args))[1])
s=socket.socket()
s.bind(('127.0.0.1',port))
s.listen()
conn,_=s.accept()
f=conn.makefile('rb')
while True:
    c=f.read(1)
    if not c: break
    if gdb and c==b'+': continue
    msg=c
    while not msg.endswith(b'#' if gdb else b'\x1a'):
        c=f.read(1)
        if not c: sys.exit(1)
        msg+=c
    if gdb:
        f.read(2)
        payload=b'2a000000' if msg.startswith(b'$m') else b'OK' if msg==b'$D#' else b''
        conn.sendall(b'+$'+payload+b'#'+('%02x'%(sum(payload)%256)).encode())
    else:
        conn.sendall(b'OK:42\x1a')
signal.pause()
"#,
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "probes::tests::managed_servers_reaped_after_recording_disconnect",
            "--nocapture",
        ])
        .env("T7_MOCK_DIR", &dir.0)
        .env("PROBE_RS_PATH", &script)
        .env("STLINK_GDBSERVER_PATH", &script)
        .env("PYOCD_PATH", &script)
        .env("OPENOCD_PATH", &script)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn rsp_dhcsr_halt_resume_with_ack() {
    let (addr, worker) = server(|mut s| {
        let mut log = vec![];
        loop {
            let cmd = receive(&mut s);
            s.write_all(b"+").unwrap();
            match cmd[0] {
                b'q' => send(&mut s, "PacketSize=400"),
                b'X' => send(&mut s, ""),
                b'M' | b'D' => send(&mut s, "OK"),
                b'm' => send(&mut s, "00000200"),
                _ => panic!("unexpected packet {cmd:?}"),
            }
            assert_eq!(byte(&mut s), b'+');
            log.push(String::from_utf8_lossy(&cmd).to_string());
            if cmd == b"D" {
                break;
            }
        }
        log
    });
    let mut r = Recording::default();
    r.connect_in_place(
        &format!("gdb:{addr}"),
        &project(false),
        4000,
        1.,
        false,
        false,
    )
    .unwrap();
    wait(|| r.probe_startup() != "pending");
    assert_eq!(r.probe_startup(), "");
    r.set_paused(true).unwrap();
    r.set_paused(false).unwrap();
    r.disconnect_in_place();
    let log = worker.join().unwrap();
    assert_eq!(
        &log[2..],
        [
            "Me000edf0,4:03005fa0",
            "me000edf0,4",
            "Me000edf0,4:01005fa0",
            "D"
        ]
    );
}
#[test]
fn idle_attach_error_visible_without_starting_sampling() {
    let (addr, worker) = server(|s| {
        drop(s);
        vec![]
    });
    let mut r = Recording::default();
    r.connect_in_place(
        &format!("gdb:{addr}"),
        &project(false),
        4000,
        2.,
        false,
        false,
    )
    .unwrap();
    wait(|| r.probe_startup() != "pending");
    assert!(r.probe_startup().contains("gdb"));
    r.disconnect_in_place();
    worker.join().unwrap();
}

#[test]
fn tools_prefer_cubeide_openocd_and_pair_st_scripts() {
    let tools = launch::Tools::system();
    if let Ok(ocd) = tools.find("openocd", None) {
        let s = tools.scripts(&ocd);
        if ocd.to_string_lossy().contains("stm32cubeide") {
            assert!(
                s.as_ref().is_some_and(|p| {
                    p.to_string_lossy().contains(".mcu.debug.openocd_")
                        && p.to_string_lossy().contains("st_scripts")
                        && p.join("interface/cmsis-dap.cfg").is_file()
                }),
                "CubeIDE OpenOCD 必须配对含 interface/cmsis-dap.cfg 的 mcu st_scripts: ocd={ocd:?}, scripts={s:?}"
            );
        }
    }
}

#[test]
#[ignore = "需要连接真实 CMSIS-DAP 探针与运行中 STM32F407IG 目标板（验证 OpenOCD 0.12 修复与 _ld_p 性能）"]
fn live_openocd_cmsis_dap_readonly_benchmark() {
    let tools = launch::Tools::system();
    let ocd = tools.find("openocd", None).expect("未找到 openocd");
    let scripts = tools.scripts(&ocd);
    println!("openocd = {ocd:?}, scripts = {scripts:?}");
    let startup = Startup::default();
    let mut d = launch::open(
        "openocd",
        "interface/cmsis-dap.cfg+target/stm32f4x.cfg",
        "STM32F407IG",
        4000,
        &startup.clone(),
    )
    .expect("OpenOCD CMSIS-DAP 连接失败");
    let idcode = d.word(0xE004_2000).expect("读取 DBGMCU_IDCODE 失败");
    println!("DBGMCU_IDCODE = 0x{idcode:08x}");
    let tick0 = d.word(0x2000_0994).unwrap();
    thread::sleep(Duration::from_millis(20));
    let tick1 = d.word(0x2000_0994).unwrap();
    println!("uwTick: {tick0} -> {tick1} (delta={})", tick1.wrapping_sub(tick0));
    assert!(tick1.wrapping_sub(tick0) >= 5);
    let blk = |start, words: usize| ReadBlock {
        start,
        len: words * 4,
        members: vec![],
    };
    for (label, blocks) in [
        ("1ch (4B)", vec![blk(0x2000_0994, 1)]),
        ("4ch contig (16B)", vec![blk(0x2000_0990, 4)]),
        ("16ch contig (64B)", vec![blk(0x2000_0980, 16)]),
        ("64ch contig (256B)", vec![blk(0x2000_0900, 64)]),
        (
            "4ch dispersed",
            (0..4).map(|i| blk(0x2000_0900 + i * 0x40, 1)).collect(),
        ),
        (
            "16ch dispersed",
            (0..16).map(|i| blk(0x2000_0900 + i * 0x40, 1)).collect(),
        ),
    ] {
        let _ = d.batch(&blocks).unwrap().unwrap();
        let n = 200usize;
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
    println!("OpenOCD disconnected cleanly");
}

#[test]
#[ignore = "需要连接真实 ST-Link 探针与运行中 STM32F407IG 目标板（验证 OpenOCD stlink-dap.cfg 优先修复）"]
fn live_openocd_stlink_readonly_benchmark() {
    let startup = Startup::default();
    let mut d = launch::open("openocd", "target/stm32f4x.cfg", "STM32F407IG", 4000, &startup.clone())
        .or_else(|_| {
            launch::open(
                "openocd",
                "interface/stlink-dap.cfg+target/stm32f4x.cfg",
                "STM32F407IG",
                4000,
                &startup.clone(),
            )
        })
        .expect("OpenOCD ST-Link 连接失败");
    let idcode = d.word(0xE004_2000).expect("读取 DBGMCU_IDCODE 失败");
    println!("OpenOCD ST-Link DBGMCU_IDCODE = 0x{idcode:08x}");
    let blk = |start, words: usize| ReadBlock {
        start,
        len: words * 4,
        members: vec![],
    };
    let blocks = vec![blk(0x2000_0994, 1)];
    let _ = d.batch(&blocks).unwrap().unwrap();
    let n = 150usize;
    let t0 = Instant::now();
    for _ in 0..n {
        assert_eq!(d.batch(&blocks).unwrap().unwrap().len(), 1);
    }
    let dt = t0.elapsed().as_secs_f64();
    println!(
        "OpenOCD stlink-dap 1ch: {:.1} Hz ({:.3} ms/poll)",
        n as f64 / dt,
        dt * 1000.0 / n as f64
    );
    drop(d);
}
