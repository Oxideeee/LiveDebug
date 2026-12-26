use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub type Frame = Result<(u64, f64, Vec<f64>), String>;

pub enum ProbeOp {
    ReadMem {
        addr: u32,
        len: usize,
        reply: Sender<Result<Vec<u8>, String>>,
    },
    ReadMemAsync {
        addr: u32,
        len: usize,
        done: Box<dyn FnOnce(Result<Vec<u8>, String>) + Send>,
    },
    WriteMem {
        addr: u32,
        data: Vec<u8>,
        reply: Sender<Result<(), String>>,
    },
    Halt {
        reply: Sender<Result<(), String>>,
    },
    Resume {
        reply: Sender<Result<(), String>>,
    },
    Reset {
        halt: bool,
        reply: Sender<Result<(), String>>,
    },
    ReadCoreRegs {
        reply: Sender<Result<Vec<(String, u32)>, String>>,
    },
}

enum Command {
    Run(u64),
    SwapGeneration(u64),
    SetPollMs(f64),
    Stop,
    StopAndConfirm,
    Pause,
    Unpause,
    Op(ProbeOp),
}
pub struct Stream {
    pub frames: Receiver<Frame>,
    commands: std::sync::Arc<Sender<Command>>,
    worker: Option<JoinHandle<()>>,
    pub generation: u64,
    pub running: bool,
    pub paused: bool,
    pub hardware: bool,
    pub error: String,
}

// A background RTT transaction must never keep the probe alive across disconnect.
pub(crate) struct MemoryPort {
    commands: std::sync::Weak<Sender<Command>>,
}
impl MemoryPort {
    pub fn read_mem(&self, addr: u32, len: usize) -> Result<Vec<u8>, String> {
        let (tx, rx) = mpsc::channel();
        self.commands
            .upgrade()
            .ok_or("probe disconnected")?
            .send(Command::Op(ProbeOp::ReadMem {
                addr,
                len,
                reply: tx,
            }))
            .map_err(|_| "probe worker stopped".to_owned())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe read timeout".to_owned())?
    }
    pub fn write_mem(&self, addr: u32, data: Vec<u8>) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.commands
            .upgrade()
            .ok_or("probe disconnected")?
            .send(Command::Op(ProbeOp::WriteMem {
                addr,
                data,
                reply: tx,
            }))
            .map_err(|_| "probe worker stopped".to_owned())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe write timeout".to_owned())?
    }
}

impl Stream {
    pub fn spawn(sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static) -> Self {
        Self::spawn_paced(sample, 1.0)
    }
    pub fn spawn_paced(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        poll_ms: f64,
    ) -> Self {
        Self::spawn_paced_with_start(sample, poll_ms, true)
    }
    pub fn spawn_paced_with_start(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        poll_ms: f64,
        start_running: bool,
    ) -> Self {
        Self::worker_with_ops(
            sample,
            |op| match op {
                ProbeOp::ReadMem { reply, .. } => {
                    let _ = reply.send(Err("offline or demo stream".into()));
                }
                ProbeOp::ReadMemAsync { done, .. } => {
                    done(Err("offline or demo stream".into()));
                }
                ProbeOp::WriteMem { reply, .. }
                | ProbeOp::Halt { reply }
                | ProbeOp::Resume { reply }
                | ProbeOp::Reset { reply, .. } => {
                    let _ = reply.send(Err("offline or demo stream".into()));
                }
                ProbeOp::ReadCoreRegs { reply } => {
                    let _ = reply.send(Err("offline or demo stream".into()));
                }
            },
            true,
            false,
            poll_ms.clamp(0.1, 5000.0),
            start_running,
        )
    }
    #[allow(dead_code)]
    pub fn unpaced(sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static) -> Self {
        Self::worker_with_ops(
            sample,
            |op| match op {
                ProbeOp::ReadMem { reply, .. } => {
                    let _ = reply.send(Err("probe side-channel unavailable".into()));
                }
                ProbeOp::ReadMemAsync { done, .. } => {
                    done(Err("probe side-channel unavailable".into()));
                }
                ProbeOp::WriteMem { reply, .. }
                | ProbeOp::Halt { reply }
                | ProbeOp::Resume { reply }
                | ProbeOp::Reset { reply, .. } => {
                    let _ = reply.send(Err("probe side-channel unavailable".into()));
                }
                ProbeOp::ReadCoreRegs { reply } => {
                    let _ = reply.send(Err("probe side-channel unavailable".into()));
                }
            },
            false,
            false,
            0.0,
            true,
        )
    }
    pub fn hardware_unpaced(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        on_op: impl FnMut(ProbeOp) + Send + 'static,
    ) -> Self {
        Self::worker_with_ops(sample, on_op, false, true, 0.0, true)
    }
    #[allow(dead_code)]
    pub fn hardware_paced(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        on_op: impl FnMut(ProbeOp) + Send + 'static,
        poll_ms: f64,
    ) -> Self {
        Self::hardware_paced_with_start(sample, on_op, poll_ms, true)
    }
    pub fn hardware_paced_with_start(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        on_op: impl FnMut(ProbeOp) + Send + 'static,
        poll_ms: f64,
        start_running: bool,
    ) -> Self {
        Self::worker_with_ops(
            sample,
            on_op,
            poll_ms > 0.0,
            true,
            poll_ms.clamp(0.0, 5000.0),
            start_running,
        )
    }
    fn worker_with_ops(
        mut sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        mut on_op: impl FnMut(ProbeOp) + Send + 'static,
        mut paced: bool,
        hardware: bool,
        mut poll_ms: f64,
        start_running: bool,
    ) -> Self {
        let (commands, control) = mpsc::channel::<Command>();
        let (tx, frames) = mpsc::sync_channel(16384);
        let worker = thread::spawn(move || {
            let mut generation = if start_running { 1u64 } else { 0u64 };
            let mut paused = false;
            let mut paused_at: Option<Instant> = None;
            let mut paused_total = Duration::ZERO;
            let mut start = Instant::now();
            'outer: loop {
                let idle = generation == 0 || paused;
                if idle {
                    match control.recv() {
                        Ok(cmd) => match cmd {
                            Command::Run(id) => {
                                generation = id;
                                paused = false;
                                paused_at = None;
                                paused_total = Duration::ZERO;
                                start = Instant::now();
                            }
                            Command::SwapGeneration(id) => {
                                generation = id;
                            }
                            Command::SetPollMs(ms) => {
                                poll_ms = ms;
                                paced = ms > 0.0;
                            }
                            Command::Stop => {
                                generation = 0;
                                paused = false;
                                paused_at = None;
                            }
                            Command::StopAndConfirm => {
                                generation = 0;
                                paused = false;
                                paused_at = None;
                                if tx.send(Ok((0, 0., vec![]))).is_err() {
                                    break 'outer;
                                }
                            }
                            Command::Pause => {
                                if !paused {
                                    paused = true;
                                    paused_at = Some(Instant::now());
                                }
                            }
                            Command::Unpause => {
                                if paused {
                                    if let Some(at) = paused_at.take() {
                                        paused_total += at.elapsed();
                                    }
                                    paused = false;
                                }
                            }
                            Command::Op(op) => {
                                on_op(op);
                            }
                        },
                        Err(_) => break 'outer,
                    }
                    continue;
                }
                // Drain all pending side-channel commands before polling the next sample so
                // high-rate unpaced loops never starve Stop/Pause/ReadMem/HUD preview requests.
                while let Ok(cmd) = control.try_recv() {
                    match cmd {
                        Command::Run(id) => {
                            generation = id;
                            paused = false;
                            paused_at = None;
                            paused_total = Duration::ZERO;
                            start = Instant::now();
                        }
                        Command::SwapGeneration(id) => {
                            generation = id;
                        }
                        Command::SetPollMs(ms) => {
                            poll_ms = ms;
                            paced = ms > 0.0;
                        }
                        Command::Stop => {
                            generation = 0;
                            paused = false;
                            paused_at = None;
                        }
                        Command::StopAndConfirm => {
                            generation = 0;
                            paused = false;
                            paused_at = None;
                            if tx.send(Ok((0, 0., vec![]))).is_err() {
                                break 'outer;
                            }
                        }
                        Command::Pause => {
                            if !paused {
                                paused = true;
                                paused_at = Some(Instant::now());
                            }
                        }
                        Command::Unpause => {
                            if paused {
                                if let Some(at) = paused_at.take() {
                                    paused_total += at.elapsed();
                                }
                                paused = false;
                            }
                        }
                        Command::Op(op) => {
                            on_op(op);
                        }
                    }
                }
                if generation == 0 || paused {
                    continue;
                }
                let iter_start = Instant::now();
                let t = start.elapsed().saturating_sub(paused_total).as_secs_f64();
                let frame = sample(t).map(|y| {
                    let ts = if paced && !hardware {
                        t
                    } else {
                        start.elapsed().saturating_sub(paused_total).as_secs_f64()
                    };
                    (generation, ts, y)
                });
                let failed = frame.is_err();
                match tx.try_send(frame) {
                    Ok(()) => {
                        if failed {
                            break;
                        }
                    }
                    Err(mpsc::TrySendError::Full(err_frame)) => {
                        // Never block the probe worker thread on a full UI queue, or side-channel
                        // Stop/Pause/Reset/ReadMem commands would time out.
                        if failed {
                            let _ = tx.send(err_frame);
                            break;
                        }
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
                if paced && poll_ms > 0.0 {
                    let period = Duration::from_secs_f64(poll_ms / 1000.0);
                    if let Some(rem) = period.checked_sub(iter_start.elapsed()) {
                        if rem >= Duration::from_micros(50) {
                            thread::sleep(rem);
                        }
                    }
                }
            }
        });
        Self {
            frames,
            commands: commands.into(),
            worker: Some(worker),
            generation: 1,
            running: start_running,
            paused: false,
            hardware,
            error: String::new(),
        }
    }
    pub fn set_poll_ms(&self, poll_ms: f64) {
        let clamped = if self.hardware {
            poll_ms.clamp(0.0, 5000.0)
        } else {
            poll_ms.clamp(0.1, 5000.0)
        };
        let _ = self.commands.send(Command::SetPollMs(clamped));
    }
    pub fn read_mem_async(
        &self,
        addr: u32,
        len: usize,
        done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static,
    ) {
        let _ = self.commands.send(Command::Op(ProbeOp::ReadMemAsync {
            addr,
            len,
            done: Box::new(done),
        }));
    }
    pub fn set_running(&mut self, run: bool) {
        if self.hardware && self.paused {
            let _ = self.resume();
            let _ = self.commands.send(Command::Unpause);
            self.paused = false;
        }
        if self.running == run || !self.error.is_empty() {
            return;
        }
        self.generation += 1;
        self.running = run;
        self.paused = false;
        let _ = self.commands.send(if run {
            Command::Run(self.generation)
        } else {
            Command::Stop
        });
        while self.frames.try_recv().is_ok() {}
    }
    /// Bump generation without resetting the session timestamp clock (used when hot-swapping watches).
    pub fn swap_generation(&mut self) {
        if !self.error.is_empty() {
            return;
        }
        self.generation += 1;
        if self.running {
            let _ = self.commands.send(Command::SwapGeneration(self.generation));
        }
        while self.frames.try_recv().is_ok() {}
    }
    pub fn stop_and_confirm(&mut self) {
        self.generation += 1;
        self.running = false;
        self.paused = false;
        let _ = self.commands.send(Command::StopAndConfirm);
    }
    pub fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        if self.paused == paused {
            return Ok(());
        }
        if self.hardware {
            if paused {
                let _ = self.commands.send(Command::Pause);
                self.halt()?;
            } else {
                self.resume()?;
                let _ = self.commands.send(Command::Unpause);
            }
        } else {
            let _ = self.commands.send(if paused {
                Command::Pause
            } else {
                Command::Unpause
            });
        }
        self.paused = paused;
        Ok(())
    }
    pub(crate) fn memory_port(&self) -> MemoryPort {
        MemoryPort {
            commands: std::sync::Arc::downgrade(&self.commands),
        }
    }
    pub fn read_mem(&self, addr: u32, len: usize) -> Result<Vec<u8>, String> {
        self.memory_port().read_mem(addr, len)
    }
    pub fn write_mem(&self, addr: u32, data: Vec<u8>) -> Result<(), String> {
        self.memory_port().write_mem(addr, data)
    }
    pub fn halt(&self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.commands
            .send(Command::Op(ProbeOp::Halt { reply: tx }))
            .map_err(|_| "probe worker stopped".to_owned())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe halt timeout".to_owned())?
    }
    pub fn resume(&self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.commands
            .send(Command::Op(ProbeOp::Resume { reply: tx }))
            .map_err(|_| "probe worker stopped".to_owned())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe resume timeout".to_owned())?
    }
    pub fn reset(&mut self, halt: bool) -> Result<(), String> {
        if halt && !self.paused {
            let _ = self.commands.send(Command::Pause);
        }
        let (tx, rx) = mpsc::channel();
        self.commands
            .send(Command::Op(ProbeOp::Reset { halt, reply: tx }))
            .map_err(|_| "probe worker stopped".to_owned())?;
        let res = rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe reset timeout".to_owned())?;
        if res.is_ok() {
            if halt {
                self.paused = true;
            } else if self.paused {
                let _ = self.commands.send(Command::Unpause);
                self.paused = false;
            }
        } else if halt && !self.paused {
            let _ = self.commands.send(Command::Unpause);
        }
        res
    }
    pub fn read_core_regs(&self) -> Result<Vec<(String, u32)>, String> {
        let (tx, rx) = mpsc::channel();
        self.commands
            .send(Command::Op(ProbeOp::ReadCoreRegs { reply: tx }))
            .map_err(|_| "probe worker stopped".to_owned())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe core-reg read timeout".to_owned())?
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        // If MCU was halted by pause, resume cleanly before releasing probe (HANDOVER §2.3).
        if self.hardware && self.paused {
            let _ = self.resume();
        }
        // Release both blocked send and idle receive before joining.
        drop(std::mem::replace(&mut self.frames, mpsc::channel().1));
        drop(std::mem::replace(
            &mut self.commands,
            mpsc::channel().0.into(),
        ));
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
