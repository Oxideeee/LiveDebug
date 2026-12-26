use super::*;
use discovery::{resolve_openocd_target_script, resolve_probe_rs_chip};
use std::{
    env, fs,
    io::Read,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::Instant,
};

type TailBuf = Arc<std::sync::Mutex<Vec<u8>>>;

pub(super) struct Managed {
    child: Child,
    drains: Vec<thread::JoinHandle<()>>,
    out_tail: TailBuf,
    err_tail: TailBuf,
}
impl Managed {
    fn spawn(cmd: &mut Command) -> R<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000200);
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(err)?;
        let out_tail: TailBuf = Default::default();
        let err_tail: TailBuf = Default::default();
        let streams: [(Box<dyn Read + Send>, TailBuf, usize); 2] = [
            (Box::new(child.stdout.take().unwrap()), out_tail.clone(), 32768),
            (Box::new(child.stderr.take().unwrap()), err_tail.clone(), 8192),
        ];
        let mut proc = Self {
            child,
            drains: vec![],
            out_tail,
            err_tail,
        };
        for (mut stream, tail, cap) in streams {
            proc.drains.push(
                thread::Builder::new()
                    .spawn(move || {
                        let mut buf = [0; 4096];
                        while let Ok(n @ 1..) = stream.read(&mut buf) {
                            let mut v = tail.lock().unwrap();
                            let excess = (v.len() + n).saturating_sub(cap);
                            v.drain(..excess);
                            v.extend_from_slice(&buf[..n])
                        }
                    })
                    .map_err(err)?,
            )
        }
        Ok(proc)
    }
    fn help(mut self, startup: &Startup) -> R<String> {
        let start = Instant::now();
        while self.child.try_wait().map_err(err)?.is_none() {
            check_startup(startup)?;
            if start.elapsed() > Duration::from_secs(2) {
                return Err("probe-rs gdb --help 超时".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
        let out_tail = self.out_tail.clone();
        let err_tail = self.err_tail.clone();
        drop(self); // Join both drainers before inspecting the complete help output.
        let mut output = String::from_utf8_lossy(&out_tail.lock().unwrap()).into_owned();
        let stderr = err_tail.lock().unwrap();
        if !stderr.is_empty() {
            output.push('\n');
            output.push_str(&String::from_utf8_lossy(&stderr));
        }
        Ok(output)
    }
    fn log(&self) -> String {
        let out = self.out_tail.lock().unwrap();
        let err = self.err_tail.lock().unwrap();
        let mut s = String::from_utf8_lossy(&err).into_owned();
        if !out.is_empty() {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(&String::from_utf8_lossy(&out));
        }
        s
    }
    fn connect(mut self, port: u16, tcl: bool, startup: &Startup) -> R<Driver> {
        let start = Instant::now();
        loop {
            check_startup(startup)?;
            if let Some(code) = self.child.try_wait().map_err(err)? {
                return Err(format!("服务已退出 {code} · {}", self.log()));
            }
            if let Ok(s) = socket("127.0.0.1", port) {
                return if tcl {
                    tcl::connect(s, Some(self))
                } else {
                    gdb::connect(s, Some(self))
                };
            }
            if start.elapsed() > Duration::from_secs(6) {
                return Err(format!("服务启动超时 · {}", self.log()));
            }
            thread::sleep(Duration::from_millis(25))
        }
    }
}
impl Drop for Managed {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            // The child is its own process group leader. Also close inherited pipes
            // held by helpers if the leader has already exited.
            let group = -(self.child.id() as i32);
            // SAFETY: a negative PID addresses only our dedicated process group.
            if unsafe { kill(group, 15) } == 0 {
                thread::sleep(Duration::from_millis(40));
                unsafe {
                    kill(group, 9);
                }
            }
        }
        #[cfg(windows)]
        {
            let _ = Command::new("taskkill")
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        for handle in self.drains.drain(..) {
            let _ = handle.join();
        }
    }
}
fn dirs(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|p| p.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out.reverse();
    out
}
#[derive(Default)]
pub(super) struct Tools {
    pub paths: Vec<PathBuf>,
    pub programmer: Option<PathBuf>,
    pub scripts: Option<PathBuf>,
    pub bundled_scripts: Vec<(PathBuf, PathBuf)>,
}
impl Tools {
    pub fn system() -> Self {
        let mut paths = Vec::new();
        let mut bundled_scripts = Vec::new();
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let mut programmer = env::var_os("STM32_CUBEPROG_BIN").map(PathBuf::from);
        // Prefer STM32CubeIDE bundled OpenOCD (0.12+) and paired ST scripts before PATH
        // (/usr/bin/openocd 0.11 rejects 2-byte CMSIS-DAP v2 capability responses).
        for base in [
            PathBuf::from("/opt/st"),
            "/opt".into(),
            home.join("st"),
            "/usr/local".into(),
            "C:/ST".into(),
            "C:/Program Files/STMicroelectronics".into(),
        ] {
            for ide in dirs(&base).into_iter().filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_lowercase()
                    .starts_with("stm32cubeide")
            }) {
                let plugins = dirs(&ide.join("plugins"));
                let st_scripts = plugins
                    .iter()
                    .filter(|p| p.to_string_lossy().contains(".mcu.debug.openocd_"))
                    .chain(
                        plugins
                            .iter()
                            .filter(|p| p.to_string_lossy().contains(".debug.openocd_")),
                    )
                    .map(|p| p.join("resources/openocd/st_scripts"))
                    .find(|p| p.join("interface/cmsis-dap.cfg").is_file() || p.is_dir());
                for plugin in plugins {
                    let name = plugin.to_string_lossy();
                    let bin = plugin.join("tools/bin");
                    if name.contains(".cubeprogrammer.") && bin.is_dir() {
                        programmer.get_or_insert(bin);
                    } else if name.contains(".openocd.") {
                        if let Some(s) = &st_scripts {
                            bundled_scripts.push((bin.clone(), s.clone()));
                        }
                        paths.push(bin);
                    } else if name.contains(".stlink-gdb-server.") {
                        paths.push(bin);
                    }
                }
            }
        }
        paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        paths.push(home.join(".cargo/bin"));
        Self {
            paths,
            programmer,
            scripts: env::var_os("OPENOCD_SCRIPTS").map(PathBuf::from),
            bundled_scripts,
        }
    }
    pub fn find(&self, name: &str, override_path: Option<PathBuf>) -> R<PathBuf> {
        let exe = format!("{name}{}", env::consts::EXE_SUFFIX);
        let path = if let Some(p) = override_path {
            Some(if p.is_dir() { p.join(&exe) } else { p })
        } else {
            self.paths
                .iter()
                .map(|p| p.join(&exe))
                .find(|p| p.is_file())
        };
        path.filter(|p| p.is_file())
            .ok_or_else(|| format!("未找到 {name}，请安装并加入 PATH 或配置工具路径"))
    }
    pub(super) fn scripts(&self, bin: &Path) -> Option<PathBuf> {
        if let Some(s) = self.scripts.as_ref().filter(|p| p.is_dir()) {
            return Some(s.clone());
        }
        if let Some(bin_dir) = bin.parent() {
            if let Some((_, s)) = self
                .bundled_scripts
                .iter()
                .find(|(d, s)| d == bin_dir && s.is_dir())
            {
                return Some(s.clone());
            }
        }
        let base = bin.parent()?.parent()?;
        [
            base.join("openocd/scripts"),
            base.join("share/openocd/scripts"),
            base.join("scripts"),
            "/usr/share/openocd/scripts".into(),
            "/usr/local/share/openocd/scripts".into(),
        ]
        .into_iter()
        .find(|p| p.is_dir())
    }
}
fn port() -> R<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")
        .map_err(err)?
        .local_addr()
        .map_err(err)?
        .port())
}
fn launch(
    tools: &Tools,
    tool: &str,
    kind: &str,
    target: &str,
    device: &str,
    speed: u32,
    startup: &Startup,
) -> R<Driver> {
    let key = match tool {
        "openocd" => "OPENOCD_PATH",
        "probe-rs" => "PROBE_RS_PATH",
        "pyocd" => "PYOCD_PATH",
        _ => "STLINK_GDBSERVER_PATH",
    };
    let bin = tools.find(tool, env::var_os(key).map(PathBuf::from))?;
    let mut cmd = Command::new(&bin);
    let p;
    match tool {
        "ST-LINK_gdbserver" => {
            p = port()?;
            cmd.args([
                "-g",
                "-d",
                "-e",
                "-p",
                &p.to_string(),
                "--frequency",
                &speed.to_string(),
            ]);
            if let Some(cp) = &tools.programmer {
                cmd.arg("-cp").arg(cp);
            }
            if target.len() >= 4 {
                cmd.args(["-i", target]);
            }
        }
        "pyocd" => {
            p = port()?;
            cmd.args([
                "gdbserver",
                "-p",
                &p.to_string(),
                "-f",
                &(speed * 1000).to_string(),
                "-O",
                "connect_mode=attach",
                "-O",
                "persist=true",
                "-T",
                "0",
            ]);
            if !device.is_empty() {
                cmd.args(["-t", &device.to_lowercase()]);
            }
            if !target.is_empty() {
                cmd.args(["-u", target]);
            }
        }
        "probe-rs" => {
            let selector = selector(kind, target)?;
            let help = Managed::spawn(Command::new(&bin).args(["gdb", "--help"]))?.help(startup)?;
            let endpoint = if help.contains("--gdb ") && !help.contains("--gdb-connection-string") {
                "--gdb"
            } else {
                "--gdb-connection-string"
            };
            let mut errors = vec![];
            for chip in resolve_probe_rs_chip(device) {
                check_startup(startup)?;
                let mut cmd = Command::new(&bin);
                let p = port()?;
                cmd.args(["gdb", "--chip", &chip, endpoint, &format!("127.0.0.1:{p}")]);
                if help.contains("--speed") {
                    cmd.args(["--speed", &speed.to_string()]);
                }
                if !selector.is_empty() {
                    cmd.args(["--probe", &selector]);
                }
                match Managed::spawn(&mut cmd)?.connect(p, false, startup) {
                    Ok(d) => return Ok(d),
                    Err(e) => errors.push(e),
                }
            }
            return Err(errors.join("\n"));
        }
        _ => {
            let scripts = tools.scripts(&bin);
            let cfg = target
                .split('+')
                .find(|s| s.ends_with(".cfg") && !s.contains("interface/"))
                .map(str::to_string)
                .unwrap_or_else(|| resolve_openocd_target_script(device, scripts.as_deref()));
            let interfaces = if let Some(i) = target.split('+').find(|s| s.contains("interface/")) {
                vec![i]
            } else {
                match kind {
                    // Prefer modern dapdirect_swd first: ST CubeIDE OpenOCD 0.12's hla_swd recurses on stlink.cfg.
                    "stlink" => vec!["interface/stlink-dap.cfg", "interface/stlink.cfg"],
                    "cmsis-dap" => vec!["interface/cmsis-dap.cfg"],
                    _ => vec![
                        "interface/cmsis-dap.cfg",
                        "interface/stlink-dap.cfg",
                        "interface/stlink.cfg",
                    ],
                }
            };
            let mut errors = vec![];
            for interface in interfaces {
                let backend_modes: &[Option<&str>] = if interface == "interface/cmsis-dap.cfg" {
                    &[Some("usb_bulk"), None]
                } else {
                    &[None]
                };
                for backend_opt in backend_modes {
                    check_startup(startup)?;
                    let mut cmd = Command::new(&bin);
                    let p = port()?;
                    if let Some(path) = &scripts {
                        cmd.arg("-s").arg(path);
                    }
                    cmd.args([
                        "-c",
                        &format!("set AP_NUM 0; set CLOCK_FREQ {speed}"),
                        "-c",
                        &format!("tcl_port {p}; gdb_port disabled; telnet_port disabled"),
                        "-f",
                        interface,
                    ]);
                    if let Some(mode) = backend_opt {
                        cmd.args(["-c", &format!("cmsis_dap_backend {mode}")]);
                    }
                    let transport = match interface {
                        "interface/stlink.cfg" => "hla_swd",
                        "interface/stlink-dap.cfg" => "dapdirect_swd",
                        _ => "swd",
                    };
                    cmd.args(["-c", &format!("transport select {transport}")]);
                    if !target.is_empty() && !target.ends_with(".cfg") {
                        if !target
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
                        {
                            return Err("OpenOCD 序列号无效".into());
                        }
                        cmd.args(["-c", &format!("adapter serial {target}")]);
                    }
                    cmd.args(["-f", &cfg, "-c", &format!("adapter speed {speed}; init")]);
                    match Managed::spawn(&mut cmd)?.connect(p, true, startup) {
                        Ok(d) => return Ok(d),
                        Err(e) => {
                            let hint = if e.contains("SWD not supported") {
                                "（OpenOCD 0.11 不兼容 2 字节 CMSIS-DAP v2 能力字节，请安装 STM32CubeIDE 或 OpenOCD 0.12+）"
                            } else {
                                ""
                            };
                            let unsupported_flag = backend_opt.is_some()
                                && (e.contains("cmsis_dap_backend")
                                    || e.contains("invalid command"));
                            errors.push(format!("{e}{hint}"));
                            if !unsupported_flag {
                                break;
                            }
                        }
                    }
                }
            }
            return Err(errors.join("\n"));
        }
    }
    Managed::spawn(&mut cmd)?.connect(p, false, startup)
}
fn selector(kind: &str, target: &str) -> R<String> {
    if kind == "probe-rs" || target.contains(':') {
        return Ok(target.to_string());
    }
    let mut matches = discovery::scan(Path::new("/sys/bus/usb/devices"))
        .into_iter()
        .filter(|v| v["driver"] == kind && (target.is_empty() || v["serial"] == target));
    let p = matches
        .next()
        .ok_or_else(|| format!("probe-rs 未找到 {kind}，请指定 VID:PID:序列号"))?;
    if matches.next().is_some() {
        return Err("检测到多个探针，请指定序列号".into());
    }
    let mut id = format!(
        "{}:{}",
        p["vid"].as_str().unwrap(),
        p["pid"].as_str().unwrap()
    );
    if let Some(sn) = p["serial"].as_str().filter(|s| !s.is_empty()) {
        id.push(':');
        id.push_str(sn)
    }
    Ok(id)
}
pub(super) fn open(
    kind: &str,
    target: &str,
    device: &str,
    speed: u32,
    startup: &Startup,
) -> R<Driver> {
    let mut errors = vec![];
    #[cfg(target_os = "linux")]
    if kind == "cmsis-dap" {
        match super::cmsis_dap::open(target, device, speed) {
            Ok(d) => return Ok(d),
            Err(e) => errors.push(format!("cmsis-dap-v2 · {e}")),
        }
    } else if kind == "stlink" {
        match super::stlink::open(target, device, speed) {
            Ok(d) => return Ok(d),
            Err(e) => errors.push(format!("stlink-usb · {e}")),
        }
    }
    #[cfg(feature = "probe-rs")]
    if matches!(kind, "stlink" | "cmsis-dap" | "probe-rs") {
        match super::native::open(kind, target, device, speed) {
            Ok(d) => return Ok(d),
            Err(e) => errors.push(e),
        }
    }
    let tools = Tools::system();
    let order: &[&str] = match kind {
        "stlink" => &["ST-LINK_gdbserver", "probe-rs", "openocd"],
        "cmsis-dap" => &["probe-rs", "openocd", "pyocd"],
        _ => &[kind],
    };
    for tool in order {
        check_startup(startup)?;
        match launch(&tools, tool, kind, target, device, speed, startup) {
            Ok(d) => return Ok(d),
            Err(e) => errors.push(format!("{tool} · {e}")),
        }
    }
    Err(errors.join("\n"))
}
