mod ai_engine;
mod algorithm;
use algorithm::editor_trial;
mod analysis;
mod config;
mod audit;
use config::{
    create_directory, cwd_dir, home_dir, import_theme, list_directory_json, load_ui_config, reset_ui_config,
    save_text_file, save_ui_config,
};
mod code;
mod dwarf;
mod fault;
mod firmware;
use fault::diagnose_demo;
mod http_bridge;
mod identify;
use http_bridge::{
    gui_bridge_experiment, gui_bridge_emergency_stop, gui_bridge_inject_shadow, gui_bridge_interval, gui_bridge_poll,
    gui_bridge_reply, gui_bridge_set_write, gui_bridge_start, gui_bridge_status, gui_bridge_stop,
};
mod jlink;
mod probes;
use probes::discover_probes;
mod layout;
mod mcp;
mod memory;
use memory::{export_memory, read_demo_memory};
mod mesh;
use mesh::load_meshes;
mod pose;
use pose::transform;
mod project;
mod source;
use source::source_preview;
mod recent;
use recent::recent_projects;
mod recording;
mod sessions;
use sessions::session_request;
mod rtt;
use rtt::export_rtt_log;
mod stream;
mod svd;
use svd::{demo_registers, discover_svds, load_svd};
mod updater;
use updater::{
    poll_update_apply, poll_update_check, start_update_apply, start_update_check, version_summary_json,
};
mod symbols;
mod watch;
use project::{elf_signature, launch_session, reload_symbols, save_as, save_copy, validate_project};
mod filters;
use recording::LabJob;
use recording::Recording;

fn load_project_json(path: &str) -> Result<String, String> {
    project::load(std::path::Path::new(path)).map_err(|e| e.to_string())
}

#[cxx::bridge]
mod ffi {
    struct Point {
        x: f32,
        y: f32,
    }
    #[derive(Debug, PartialEq)]
    struct MeshFace {
        vertices: [f32; 9],
        normal: [f32; 3],
        rgba: [u8; 4],
    }
    struct MeshBatch {
        metadata: String,
        faces: Vec<MeshFace>,
    }
    extern "Rust" {
        fn recent_projects(action: &str, path: &str) -> Result<Vec<String>>;
        fn load_meshes(source: &str, windows: &str) -> MeshBatch;
        fn load_svd(source: &str, path: &str) -> String;
        fn discover_svds(source: &str, device_hint: &str) -> String;
        fn elf_signature(source: &str, elf_raw: &str) -> String;
        fn reload_symbols(snapshot: &str) -> Result<String>;
        fn demo_registers(elapsed_s: f64) -> String;
        fn read_demo_memory(
            base_addr: u32,
            page_size: u32,
            unit_bytes: u32,
            elapsed_s: f64,
            prev_hex: &str,
        ) -> String;
        fn export_memory(path: &str, base_addr: u32, raw_hex: &str, unit_bytes: u32) -> Result<String>;
        fn export_rtt_log(path: &str, log: &str) -> Result<()>;
        fn diagnose_demo(source: &str, elf_raw: &str, device: &str, scenario: &str) -> String;
        fn discover_probes() -> String;
        fn version_summary_json() -> String;
        fn start_update_check(manual: bool, skipped_version: &str) -> String;
        fn poll_update_check() -> String;
        fn start_update_apply() -> String;
        fn poll_update_apply() -> String;
        fn load_ui_config() -> String;
        fn save_ui_config(patch_json: &str) -> Result<String>;
        fn reset_ui_config() -> Result<String>;
        fn import_theme(path: &str) -> Result<String>;
        fn save_text_file(path: &str, content: &str) -> Result<String>;
        fn gui_bridge_interval() -> i32;
        fn gui_bridge_poll(r: &mut Recording) -> String;
        fn gui_bridge_reply(r: &mut Recording, context: &str);
        fn gui_bridge_start(r: &mut Recording, port: u16, allow_write: bool) -> String;
        fn gui_bridge_stop(r: &mut Recording) -> String;
        fn gui_bridge_status() -> String;
        fn gui_bridge_set_write(r: &mut Recording, allow_write: bool) -> String;
        fn gui_bridge_experiment(r: &mut Recording, request: &str) -> String;
        fn gui_bridge_inject_shadow(r: &mut Recording) -> String;
        fn gui_bridge_emergency_stop(r: &mut Recording) -> String;
        fn home_dir() -> String;
        fn cwd_dir() -> String;
        fn list_directory_json(dir_path: &str, exts_csv: &str) -> String;
        fn create_directory(path: &str) -> Result<String>;
        fn load_project_json(path: &str) -> Result<String>;
        fn source_preview(path: &str, line: u32) -> String;
        fn transform(mode: &str, v: &[f64]) -> Vec<f64>;
        fn validate_project(path: &str) -> Result<()>;
        fn launch_session(snapshot: &str, edits: &str, mode: &str, smoke: bool) -> Result<()>;
        fn save_as(snapshot: &str, edits: &str, path: &str) -> Result<String>;
        fn save_copy(snapshot: &str, edits: &str) -> Result<String>;
        fn lab_job(self: &Recording, request: &str) -> Result<Box<LabJob>>;
    }
    extern "Rust" {
        type LabJob;
        fn lab_result(self: &LabJob) -> String;
    }
    extern "Rust" {
        type Recording;
        fn retain_trail(&mut self, seconds: f64);
        fn intersection(&self, channel: usize, t: f64, style: &str) -> f64;
        fn xy(&self, request: &str) -> String;
        fn spectra(&self, a: f64, b: f64, request: &str) -> String;
        fn fit_interval(&self, channel: usize, a: f64, b: f64, request: &str) -> String;
        fn interval(&self, channel: usize, a: f64, b: f64, style: &str) -> Vec<f64>;
        fn trail_samples(&self, index: usize, from: f64, to: f64) -> Vec<f64>;
        fn at(&self, index: usize, fraction: f64) -> f64;
        fn rate(&self) -> f64;
        fn live(&self) -> bool;
        fn connect_in_place(
            &mut self,
            mode: &str,
            project_json: &str,
            speed_khz: u32,
            poll_ms: f64,
            adaptive_pace: bool,
            auto_run: bool,
        ) -> Result<Vec<String>>;
        fn disconnect_from_ui(&mut self);
        fn finish_disconnect(&mut self) -> String;
        fn set_live_pace(&mut self, poll_ms: f64, adaptive_pace: bool);
        fn set_retention(&mut self, exact_cache_secs: f64, archive_compress: bool);
        fn update_live_watches(&mut self, project_json: &str) -> Result<Vec<String>>;
        fn clear_samples(&mut self);
        fn hss_active(&self) -> bool;
        fn set_prefer_hss(&mut self, prefer: bool);
        fn swd_blocks(&self) -> u32;
        fn read_raw_hex(&self, addr: u32, len: u32) -> String;
        fn write_svd_register(&self, addr: u32, value: u32) -> Result<()>;
        fn write_memory_bytes(&self, addr: u32, hex_bytes: &str) -> Result<()>;
        fn rtt_request(&mut self, client: &str, request: &str) -> String;
        fn editor_trial(request: &str) -> String;
        fn session_request(request: &str) -> String;
        fn configure_sessions(&mut self, enabled: bool, gb: f64, days: u32, label: &str);
        fn session_warning(&mut self) -> String;
        fn history_summary(&self) -> String;
        fn sampling_quality(&self) -> String;
        fn history_slice(&self, offset: usize, limit: usize) -> String;
        fn history_snapshot(&self) -> Box<Recording>;
        fn export_history_csv_with_options(
            &self,
            path: &str,
            mode: &str,
            decimals: u32,
        ) -> Result<u64>;
        fn export_history_csv(&self, path: &str) -> Result<u64>;
        fn probe_startup(&self) -> String;
        fn is_hardware(&self) -> bool;
        fn paused(&self) -> bool;
        fn set_paused(&mut self, paused: bool) -> Result<()>;
        fn reset_target(&mut self, halt: bool) -> Result<()>;
        fn read_svd_registers(&self, addrs_json: &str) -> String;
        fn read_memory_page(
            &self,
            base_addr: u32,
            page_size: u32,
            unit_bytes: u32,
            prev_hex: &str,
        ) -> String;
        fn write_variable(
            &self,
            addr: u32,
            dtype: &str,
            bit_offset: u8,
            bit_size: u8,
            value_text: &str,
        ) -> Result<()>;
        fn diagnose_live_fault(
            &self,
            source: &str,
            elf_raw: &str,
            device: &str,
            scenario: &str,
            allow_halt: bool,
        ) -> String;
        fn record(&mut self, path: &str) -> Result<()>;
        fn end_capture(&mut self) -> Result<()>;
        fn capture_path(&self) -> String;
        fn capture_rows(&self) -> u64;
        fn inspect_target(&mut self, source: &str, elf: &str) -> Result<()>;
        fn take_inspection(&mut self) -> String;
        fn validate_scope(&self, request: &str, sources: &str) -> Result<()>;
        fn blackbox_command(self: &mut Recording, request: &str) -> String;
        fn operations(self: &Recording, limit: u32) -> String;
        fn tune(&mut self, request: &str) -> String;
        fn response(&self, request: &str) -> String;
        fn configure_scope(&mut self, request: &str, sources: &str) -> Result<()>;
        fn scope_sources(&self) -> Vec<String>;
        fn scope_state(&mut self, command: &str) -> String;
        fn preview_stats(&self, request: &str, name: &str) -> Result<String>;
        fn preview_scope(&self, request: &str, name: &str) -> Result<String>;
        fn trigger_snapshot(&self, zero: f64) -> Result<Box<Recording>>;
        fn pump(&mut self) -> String;
        fn run(&mut self, enabled: bool);
        fn archive_end(&self) -> f64;
        fn start_time(&self) -> f64;
        fn duration(&self) -> f64;
        fn magnitude_names(&self) -> Vec<String>;
        fn names(&self) -> Vec<String>;
        fn bounds(&self, channel: usize, zoom: f64, pan: f64, global: bool) -> Vec<f64>;
        fn scaled_points(
            &self,
            channel: usize,
            width: usize,
            zoom: f64,
            pan: f64,
            axis: &[f64],
        ) -> Vec<Point>;
        fn points(&self, channel: usize, width: usize, zoom: f64, pan: f64) -> Vec<Point>;
        fn cursor(&self, channel: usize, zoom: f64, pan: f64, fraction: f64) -> String;
    }
    unsafe extern "C++" {
        include!("livedebug-quick/src/view.h");
        fn run_project(recording: Box<Recording>, json: &str, source: &str, smoke: bool) -> i32;
        fn run_view(data: Box<Recording>, source: &str, smoke: bool) -> i32;
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Explorer does not normally set HOME. Resolve per-user storage before Qt
    // or any worker starts, keeping explicit HOME and XDG overrides intact.
    #[cfg(windows)]
    if std::env::var_os("HOME").is_none() {
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|s| !s.is_empty()) {
            std::env::set_var("HOME", profile);
        }
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(http_pos) = args
        .iter()
        .position(|a| a.to_string_lossy().starts_with("--http="))
    {
        let port: u16 = args[http_pos]
            .to_string_lossy()
            .strip_prefix("--http=")
            .unwrap()
            .parse()
            .map_err(|_| "invalid --http=PORT")?;
        let mut mode = None;
        let mut path = None;
        for (i, a) in args.iter().enumerate() {
            if i == http_pos {
                continue;
            }
            let s = a.to_string_lossy();
            if let Some(m) = s.strip_prefix("--monitor=") {
                mode = Some(m.to_owned());
            } else if !s.starts_with("--") {
                path = Some(a.clone());
            }
        }
        let path = path.ok_or("usage: livedebug-quick --http=PORT [--monitor=MODE] project.livedebug|image.elf")?;
        let mut code = mcp::Code::default();
        let data = project::load_indexed(std::path::Path::new(&path), Some(&mut code))
            .map_err(|e| e.to_string())?;
        let mut input: serde_json::Value = serde_json::from_str(&data)?;
        let live = if let Some(mode) = mode {
            let plan = watch::Plan::project(&data)?;
            for (w, r) in input["profile"]["watch"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip(&plan.regions)
            {
                w["addr"] = serde_json::json!(format!("0x{:08X}", r.address));
            }
            let recording = probes::monitor(&mode, plan)?;
            Some(mcp::Live::start(recording.into_stream(), mode == "demo" || mode == "mock"))
        } else {
            None
        };
        return Ok(http_bridge::serve_http(
            port,
            http_bridge::BridgeState {
                data: input,
                code,
                live,
            },
        )?);
    }
    if args.iter().any(|a| a == "--mcp") {
        let (mode,path)=match args.as_slice(){
            [flag,path] if flag=="--mcp" => (None,path),
            [flag,opt,path] if flag=="--mcp" && opt.to_string_lossy().starts_with("--monitor=") => (Some(opt.to_string_lossy()[10..].to_owned()),path),
            _=>return Err("usage: livedebug-quick --mcp [--monitor=MODE] project.livedebug|image.elf".into())
        };
        if path.to_string_lossy().starts_with("--") {
            return Err("missing project".into());
        }
        let mut code = mcp::Code::default();
        let data = project::load_indexed(std::path::Path::new(path), Some(&mut code))
            .map_err(|e| e.to_string())?;
        let mut input: serde_json::Value = serde_json::from_str(&data)?;
        let live = if let Some(mode) = mode {
            let plan = watch::Plan::project(&data)?;
            for (w, r) in input["profile"]["watch"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip(&plan.regions)
            {
                w["addr"] = serde_json::json!(format!("0x{:08X}", r.address));
                if r.bit_size > 0 {
                    w["bit_offset"] = serde_json::json!(r.bit_offset);
                    w["bit_size"] = serde_json::json!(r.bit_size);
                }
                if let Some(map) = &r.enum_map {
                    w["enum_map"] = map.clone();
                }
            }
            let recording = probes::monitor(&mode, plan)?;
            Some(mcp::Live::start(recording.into_stream(), mode == "demo" || mode == "mock"))
        } else {
            None
        };
        return Ok(mcp::serve(
            &input,
            &code,
            live.as_ref(),
            std::io::stdin().lock(),
            std::io::stdout().lock(),
        )?);
    }
    let mut session = false;
    let mut workspace = false;
    let mut smoke = false;
    let mut cache_view = false;
    let mut path = None;
    let mut record = None;
    let mut replay = None;
    let mut monitor = None;
    for arg in std::env::args_os().skip(1) {
        if arg == "--session-stdin" {
            session = true;
        } else if arg == "--workspace" {
            workspace = true;
        } else if arg == "--smoke" {
            smoke = true;
        } else if arg == "--cache-view" {
            cache_view = true;
        } else if let Some(file) = arg.to_string_lossy().strip_prefix("--record=") {
            if record.replace(file.to_owned()).is_some() {
                return Err("duplicate record".into());
            }
        } else if let Some(file) = arg.to_string_lossy().strip_prefix("--replay=") {
            if replay.replace(file.to_owned()).is_some() {
                return Err("duplicate replay".into());
            }
            workspace = true;
        } else if let Some(mode) = arg.to_string_lossy().strip_prefix("--monitor=") {
            if monitor.replace(mode.to_owned()).is_some() {
                return Err("duplicate monitor".into());
            }
        } else if path.replace(arg).is_some() {
            return Err("usage: livedebug-quick [--smoke] [capture.csv]".into());
        }
    }
    if cache_view {
        let p = path.ok_or("usage: livedebug-quick --cache-view [--smoke] view.csv")?;
        let data = Recording::read(std::fs::File::open(&p)?)?;
        let analysis = std::env::var("LIVEDEBUG_CACHE_ANALYSIS")
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .unwrap_or_default();
        let mut vars = data.scope_sources();
        vars.extend(
            analysis["math"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["name"].as_str().map(str::to_owned)),
        );
        let doc = serde_json::json!({"source":"","symbols":[],"replayFile":p,"profile":{
            "name":"历史会话","watch":[],"windows":[{"kind":"wave","win_id":"wave-1",
            "short_tag":"波1","title":"波形 1","snap_zone":"full","active":true,"state":{"vars":vars}}],
            "analysis":analysis}});
        let status = ffi::run_project(
            Box::new(data),
            &doc.to_string(),
            include_str!("Project.qml"),
            smoke,
        );
        let _ = std::fs::remove_file(&p);
        if status != 0 {
            return Err("Qt Quick startup or render failed".into());
        }
        return Ok(());
    }
    if session && (!workspace || (monitor.is_none() && replay.is_none()) || path.is_none()) {
        return Err("session input requires workspace monitor or replay and source".into());
    }
    if (record.is_some() && monitor.is_none()) || (replay.is_some() && monitor.is_some()) {
        return Err("use --record with --monitor or --replay alone".into());
    }
    if let Some(p) = path.as_deref().map(std::path::Path::new) {
        if project::is_elf(p)
            || p.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("livedebug"))
        {
            let data = if session {
                let profile = serde_json::from_reader(std::io::stdin().lock())?;
                project::load_profile(p, profile, None)
            } else {
                project::load(p)
            }
            .map_err(|e| e.to_string())?;
            if monitor.is_some() || replay.is_some() {
                let mut input: serde_json::Value = serde_json::from_str(&data)?;
                let watches = input["profile"]["watch"]
                    .as_array()
                    .ok_or("invalid watch list")?;
                let mut replay_info = None;
                let mut recording = if let Some(file) = replay {
                    let recording = Recording::read_project(std::fs::File::open(&file)?, watches)?;
                    replay_info = Some((file, recording.replay_warning(watches)?));
                    recording
                } else {
                    match monitor.as_deref().unwrap() {
                        // A workspace launched from the CLI needs the same swappable watch plan
                        // as an in-place connection when the GUI or an AI client edits watches.
                        mode if workspace && (mode == "demo" || mode == "mock" || probes::validate(mode).is_ok()) => {
                            if let Some(serial) = mode.strip_prefix("jlink:") {
                                jlink::validate(&watch::Plan::project(&data)?, serial)?;
                            }
                            let cfg = serde_json::from_str::<serde_json::Value>(&load_ui_config())
                                .unwrap_or_default();
                            let mut rec = Recording::default();
                            rec.set_prefer_hss(
                                cfg["config"]["prefer_hss"].as_bool().unwrap_or(true),
                            );
                            let poll = if mode == "demo" || mode == "mock" {
                                1.0
                            } else {
                                cfg["config"]["default_poll_ms"].as_f64().unwrap_or(0.5)
                            };
                            rec.connect_in_place(mode, &data, 4000, poll, true, true)?;
                            rec
                        }
                        mode if matches!(mode, "demo" | "mock") || probes::validate(mode).is_ok() => {
                            probes::monitor(mode, watch::Plan::project(&data)?)?
                        }
                        #[cfg(feature = "probe-rs")]
                        id if id.contains(':') => {
                            let (names, stream) =
                                stream::connect(watch::Plan::project(&data)?, id.parse()?)?;
                            Recording::streaming(names, stream)
                        }
                        _ => {
                            return Err("需要 demo、mock 或 驱动:目标（jlink/stlink/cmsis-dap/openocd/pyocd/gdb/probe-rs/multi）".into())
                        }
                    }
                };
                if recording.live() && input["profile"]["analysis"].is_object() {
                    recording.configure_scope(&input["profile"]["analysis"].to_string(), "[]")?;
                }
                if let Some(file) = record {
                    recording.record(&file)?;
                }
                let status = if workspace {
                    if recording.live() {
                        recording.keep_history = true;
                        if let Ok(cfg) =
                            serde_json::from_str::<serde_json::Value>(&load_ui_config())
                        {
                            let secs = cfg["config"]["exact_cache_s"].as_f64().unwrap_or(300.0);
                            let comp = cfg["config"]["archive_compress"].as_bool().unwrap_or(false);
                            recording.set_retention(secs, comp);
                        }
                        recording.bind_arrays(watches);
                        if let Some(mode) = monitor.as_deref() {
                            input["monitorMode"] = serde_json::json!(mode);
                        }
                    }
                    if let Some((file, warning)) = replay_info {
                        input["replayFile"] = serde_json::json!(file);
                        if !warning.is_empty() {
                            let prior = input["warning"].as_str().unwrap_or_default();
                            input["warning"] = serde_json::json!(if prior.is_empty() {
                                warning
                            } else {
                                format!("{warning} · {prior}")
                            });
                        }
                    }
                    let math_only = input["profile"]["math_hud"]["shown"] == true;
                    let windows = input["profile"]["windows"]
                        .as_array_mut()
                        .ok_or("invalid windows")?;
                    if windows.is_empty() && !math_only {
                        windows.push(serde_json::json!({"kind":"wave","win_id":"wave-1","short_tag":"波1","title":"波形 1","snap_zone":"full","active":true,"state":{}}));
                    }
                    let data = input.to_string();
                    ffi::run_project(
                        Box::new(recording),
                        &data,
                        include_str!("Project.qml"),
                        smoke,
                    )
                } else {
                    ffi::run_view(Box::new(recording), include_str!("Main.qml"), smoke)
                };
                if status != 0 {
                    return Err("monitor failed".into());
                }
                return Ok(());
            }
            let launch_data = if !smoke {
                if let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&data) {
                    if doc["profile"]["math_hud"]["shown"] != true
                        && doc["profile"]["windows"]
                            .as_array()
                            .is_some_and(Vec::is_empty)
                    {
                        doc["profile"]["windows"] = serde_json::json!([{
                            "kind": "wave",
                            "win_id": "wave-1",
                            "short_tag": "波1",
                            "title": "波形 1",
                            "snap_zone": "full",
                            "active": true,
                            "state": {}
                        }]);
                    }
                    doc.to_string()
                } else {
                    data
                }
            } else {
                data
            };
            if ffi::run_project(
                Box::default(),
                &launch_data,
                include_str!("Project.qml"),
                smoke,
            ) != 0
            {
                return Err("project viewer failed".into());
            }
            return Ok(());
        }
    }
    if monitor.is_some() || replay.is_some() {
        return Err("monitor requires a project".into());
    }
    let smoke_blank = std::env::var_os("LIVEDEBUG_SMOKE_BLANK_DIR").is_some();
    if path.is_none() && (!smoke || smoke_blank) {
        let blank = serde_json::json!({
            "source": "",
            "warning": "",
            "profile": {
                "name": "LiveDebug",
                "target": {"device": "STM32F407IG", "elf": ""},
                "watch": [],
                "windows": []
            },
            "symbols": []
        })
        .to_string();
        if ffi::run_project(Box::default(), &blank, include_str!("Project.qml"), smoke) != 0 {
            return Err("workspace failed".into());
        }
        return Ok(());
    }
    let data = match path {
        Some(p) if p == "--live-demo" => Recording::streaming(
            vec!["sin".into(), "cos".into()],
            stream::Stream::spawn(|t| Ok(vec![(6. * t).sin(), (6. * t).cos()])),
        ),
        #[cfg(feature = "probe-rs")]
        Some(p) if p.to_string_lossy().starts_with("--swd=") => {
            let (names, stream) = stream::probe(&p.to_string_lossy()[6..])?;
            Recording::streaming(names, stream)
        }
        Some(p) => Recording::read(std::fs::File::open(p)?)?,
        None => Recording::demo(),
    };
    if ffi::run_view(Box::new(data), include_str!("Main.qml"), smoke) != 0 {
        return Err("Qt Quick startup or render failed".into());
    }
    Ok(())
}
