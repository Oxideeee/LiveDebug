use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub type Frame = Result<(u64, f64, Vec<f64>), String>;
pub struct Stream {
    pub frames: Receiver<Frame>,
    commands: Sender<Option<u64>>,
    worker: Option<JoinHandle<()>>,
    pub generation: u64,
    pub running: bool,
    pub error: String,
}

impl Stream {
    pub fn spawn(mut sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static) -> Self {
        let (commands, control) = mpsc::channel::<Option<u64>>();
        let (tx, frames) = mpsc::sync_channel(2048);
        let worker = thread::spawn(move || {
            let mut generation = 1;
            let mut start = Instant::now();
            loop {
                if let Ok(cmd) = control.try_recv() {
                    generation = cmd.unwrap_or_default();
                    start = Instant::now();
                }
                if generation == 0 {
                    match control.recv() {
                        Ok(Some(id)) => {
                            generation = id;
                            start = Instant::now();
                        }
                        Ok(None) => continue,
                        Err(_) => break,
                    }
                }
                let t = start.elapsed().as_secs_f64();
                let frame = sample(t).map(|y| (generation, t, y));
                let failed = frame.is_err();
                if tx.send(frame).is_err() || failed {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
        Self {
            frames,
            commands,
            worker: Some(worker),
            generation: 1,
            running: true,
            error: String::new(),
        }
    }
    pub fn set_running(&mut self, run: bool) {
        if self.running == run || !self.error.is_empty() {
            return;
        }
        self.generation += 1;
        self.running = run;
        let _ = self.commands.send(run.then_some(self.generation));
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        // Release both blocked send and idle receive before joining.
        drop(std::mem::replace(&mut self.frames, mpsc::channel().1));
        drop(std::mem::replace(&mut self.commands, mpsc::channel().0));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(feature = "probe-rs")]
pub fn probe(spec: &str) -> Result<(Vec<String>, Stream), Box<dyn std::error::Error>> {
    use probe_rs::{
        config::Registry,
        probe::{list::Lister, DebugProbeSelector, WireProtocol},
        MemoryInterface, Permissions,
    };
    let mut args = spec.split(',');
    let chip = args.next().unwrap_or_default();
    let selector = args
        .next()
        .ok_or("missing VID:PID:SERIAL")?
        .parse::<DebugProbeSelector>()?;
    let addresses = args
        .map(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16))
        .collect::<Result<Vec<_>, _>>()?;
    if addresses.is_empty()
        || addresses.len() > 64
        || addresses
            .iter()
            .any(|a| a % 4 != 0 || !(0x20000000..0x20020000).contains(a))
    {
        return Err("expected 1–64 aligned STM32F407 SRAM addresses".into());
    }
    if !chip.eq_ignore_ascii_case("STM32F407IG") {
        return Err("only STM32F407IG supported".into());
    }
    let registry = Registry::from_builtin_families();
    let target = registry.get_target_by_name(chip)?;
    let probes = Lister::new().list_all();
    let mut matching = probes.iter().filter(|p| selector.matches_probe(p));
    let info = matching.next().ok_or("no matching probe")?;
    if matching.next().is_some() {
        return Err("ambiguous probe selector".into());
    }
    let mut probe = info.open()?;
    probe.select_protocol(WireProtocol::Swd)?;
    probe.set_speed(4000)?;
    let mut session = probe.attach_with_registry(target, Permissions::default(), &registry)?;
    let names = addresses.iter().map(|a| format!("0x{a:08X}")).collect();
    Ok((
        names,
        Stream::spawn(move |_| {
            let mut core = session.core(0).map_err(|e| e.to_string())?;
            addresses
                .iter()
                .map(|a| {
                    core.read_word_32(*a as u64)
                        .map(f64::from)
                        .map_err(|e| e.to_string())
                })
                .collect()
        }),
    ))
}
