#[path = "../../native/src/dwarf.rs"]
mod dwarf;
#[path = "../../native/src/envelope.rs"]
mod envelope;
mod layout;
mod project;
mod recording;
mod stream;
#[path = "../../native/src/symbols.rs"]
mod symbols;
use project::save_copy;
use recording::Recording;

#[cxx::bridge]
mod ffi {
    struct Point {
        x: f32,
        y: f32,
    }
    extern "Rust" {
        fn save_copy(snapshot: &str, edits: &str) -> Result<String>;
        type Recording;
        fn live(&self) -> bool;
        fn pump(&mut self) -> String;
        fn run(&mut self, enabled: bool);
        fn start_time(&self) -> f64;
        fn duration(&self) -> f64;
        fn names(&self) -> Vec<String>;
        fn points(&self, channel: usize, width: usize, zoom: f64, pan: f64) -> Vec<Point>;
        fn cursor(&self, channel: usize, zoom: f64, pan: f64, fraction: f64) -> String;
    }
    unsafe extern "C++" {
        include!("livedebug-quick/src/view.h");
        fn run_project(json: &str, source: &str, smoke: bool) -> i32;
        fn run_view(data: Box<Recording>, source: &str, smoke: bool) -> i32;
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut smoke = false;
    let mut path = None;
    for arg in std::env::args_os().skip(1) {
        if arg == "--smoke" {
            smoke = true;
        } else if path.replace(arg).is_some() {
            return Err("usage: livedebug-quick [--smoke] [capture.csv]".into());
        }
    }
    if let Some(p) = path.as_deref().map(std::path::Path::new) {
        if project::is_elf(p)
            || p.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("livedebug"))
        {
            let data = project::load(p).map_err(|e| e.to_string())?;
            if ffi::run_project(&data, include_str!("Project.qml"), smoke) != 0 {
                return Err("project viewer failed".into());
            }
            return Ok(());
        }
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
