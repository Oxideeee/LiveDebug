#[path = "../../native/src/envelope.rs"]
mod envelope;
mod recording;
use recording::Recording;

#[cxx::bridge]
mod ffi {
    struct Point {
        x: f32,
        y: f32,
    }
    extern "Rust" {
        type Recording;
        fn start_time(&self) -> f64;
        fn duration(&self) -> f64;
        fn names(&self) -> Vec<String>;
        fn points(&self, channel: usize, width: usize, zoom: f64, pan: f64) -> Vec<Point>;
        fn cursor(&self, channel: usize, zoom: f64, pan: f64, fraction: f64) -> String;
    }
    unsafe extern "C++" {
        include!("livedebug-quick/src/view.h");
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
    let data = match path {
        Some(p) => Recording::read(std::fs::File::open(p)?)?,
        None => Recording::demo(),
    };
    if ffi::run_view(Box::new(data), include_str!("Main.qml"), smoke) != 0 {
        return Err("Qt Quick startup or render failed".into());
    }
    Ok(())
}
