use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub type Frame = Result<(u64, f64, Vec<f64>), String>;
enum Command {
    Run(u64),
    Stop,
    StopAndConfirm,
}
pub struct Stream {
    pub frames: Receiver<Frame>,
    commands: Sender<Command>,
    worker: Option<JoinHandle<()>>,
    pub generation: u64,
    pub running: bool,
    pub error: String,
}

impl Stream {
    pub fn spawn(sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static) -> Self {
        Self::worker(sample, true)
    }
    pub fn unpaced(sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static) -> Self {
        Self::worker(sample, false)
    }
    fn worker(
        mut sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        paced: bool,
    ) -> Self {
        let (commands, control) = mpsc::channel::<Command>();
        let (tx, frames) = mpsc::sync_channel(2048);
        let worker = thread::spawn(move || {
            let mut generation = 1;
            let mut start = Instant::now();
            loop {
                let command = if generation == 0 {
                    match control.recv() {
                        Ok(cmd) => Some(cmd),
                        Err(_) => break,
                    }
                } else {
                    control.try_recv().ok()
                };
                match command {
                    Some(Command::Run(id)) => {
                        generation = id;
                        start = Instant::now();
                    }
                    Some(cmd) => {
                        generation = 0;
                        // A generation-zero marker follows the last completed sample.
                        if matches!(cmd, Command::StopAndConfirm)
                            && tx.send(Ok((0, 0., vec![]))).is_err()
                        {
                            break;
                        }
                        continue;
                    }
                    None => {}
                }
                let t = start.elapsed().as_secs_f64();
                let frame = sample(t).map(|y| {
                    (
                        generation,
                        if paced {
                            t
                        } else {
                            start.elapsed().as_secs_f64()
                        },
                        y,
                    )
                });
                let failed = frame.is_err();
                if tx.send(frame).is_err() || failed {
                    break;
                }
                if paced {
                    thread::sleep(Duration::from_millis(1));
                }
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
        let _ = self.commands.send(if run {
            Command::Run(self.generation)
        } else {
            Command::Stop
        });
    }
    pub fn stop_and_confirm(&mut self) {
        self.generation += 1;
        self.running = false;
        let _ = self.commands.send(Command::StopAndConfirm);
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
    let mut args = spec.split(',');
    let chip = args.next().unwrap_or_default();
    let selector = args
        .next()
        .ok_or("missing VID:PID:SERIAL")?
        .parse::<probe_rs::probe::DebugProbeSelector>()?;
    let addresses = args
        .map(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16))
        .collect::<Result<Vec<_>, _>>()?;
    connect(crate::watch::Plan::raw(chip.into(), addresses)?, selector)
}

#[cfg(feature = "probe-rs")]
pub fn connect(
    mut plan: crate::watch::Plan,
    selector: probe_rs::probe::DebugProbeSelector,
) -> Result<(Vec<String>, Stream), Box<dyn std::error::Error>> {
    use probe_rs::{
        config::Registry,
        probe::{list::Lister, WireProtocol},
        MemoryInterface, Permissions,
    };
    plan.validate_swd()?;
    let chip = &plan.device;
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
    Ok((
        plan.names.clone(),
        Stream::spawn(move |_| {
            let mut core = session.core(0).map_err(|e| e.to_string())?;
            plan.sample(|addr, bytes| core.read_8(addr as u64, bytes).map_err(|e| e.to_string()))
        }),
    ))
}
