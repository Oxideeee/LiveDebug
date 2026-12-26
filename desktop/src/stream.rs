use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(crate) mod injection;

/// Clock and queue evidence travel with the sample so a queued frame cannot be
/// reclassified after a pace change, HSS fallback or pause.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub hss: bool,
    pub target_ms: f64,
    pub boundary: bool,
    pub overflow_total: u64,
}

pub(crate) const FRAME_QUEUE_CAPACITY: usize = 16384;

pub type Frame = Result<(u64, f64, Vec<f64>, Timing), String>;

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
    SetPollMs(f64, bool),
    PreferHss(bool),
    Stop,
    StopAndConfirm,
    Pause,
    Unpause,
    AddInjector(Box<injection::Job>),
    InjectorChannels(Vec<String>),
    WakeInjectors,
    ClearInjectors(Option<Box<dyn FnOnce() + Send>>),
    Op(ProbeOp),
}

// A GUI disconnect must not wait for a driver call, even when the command
// queue is full of stale reads. Only a confirmed pause needs a final resume.
struct Shutdown {
    resume: Option<Sender<Result<(), String>>>,
}

pub(crate) struct Release {
    worker: JoinHandle<()>,
    resume: Option<Receiver<Result<(), String>>>,
}

impl Release {
    pub fn pending(&self) -> bool {
        !self.worker.is_finished()
    }

    pub fn result(self) -> Result<(), String> {
        match self.resume {
            Some(rx) => rx.try_recv().map_err(|_| "未收到恢复响应".to_owned())?,
            None => Ok(()),
        }
    }
}

pub struct Stream {
    pub(crate) startup: Option<crate::probes::Startup>,
    pub frames: Receiver<Frame>,
    overflows: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub(crate) points: injection::Points,
    hss: std::sync::Arc<std::sync::atomic::AtomicBool>,
    commands: std::sync::Arc<Sender<Command>>,
    worker: Option<JoinHandle<()>>,
    shutdown: std::sync::Arc<std::sync::OnceLock<Shutdown>>,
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
    pub(crate) fn inject(&self, job: injection::Job) -> Result<(), String> {
        self.commands
            .upgrade()
            .ok_or("probe disconnected")?
            .send(Command::AddInjector(Box::new(job)))
            .map_err(|_| "probe stopped".into())
    }
    pub(crate) fn clear_injectors(&self, done: impl FnOnce() + Send + 'static) -> bool {
        self.commands.upgrade().is_some_and(|tx| {
            tx.send(Command::ClearInjectors(Some(Box::new(done))))
                .is_ok()
        })
    }
    pub(crate) fn wake_injectors(&self) {
        if let Some(tx) = self.commands.upgrade() {
            let _ = tx.send(Command::WakeInjectors);
        }
    }
    // Queue core control on the existing sampler. Only a background worker waits for its reply.
    pub(crate) fn control(&self, action: &str) -> Result<bool, String> {
        let (tx, rx) = mpsc::channel();
        let pause = matches!(action, "pause" | "reset_halt");
        let op = match action {
            "pause" => ProbeOp::Halt { reply: tx },
            "reset" | "reset_run" | "reset_halt" => ProbeOp::Reset {
                halt: pause,
                reply: tx,
            },
            _ => ProbeOp::Resume { reply: tx },
        };
        let send = |cmd| {
            self.commands
                .upgrade()
                .ok_or("probe disconnected")?
                .send(cmd)
                .map_err(|_| "probe stopped")
        };
        if pause {
            send(Command::Pause)?;
        }
        send(Command::Op(op))?;
        let result = rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "probe timeout".to_owned())
            .and_then(|v| v);
        if pause != result.is_ok() {
            send(Command::Unpause)?;
        }
        result.map(|_| pause)
    }

    pub(crate) fn belongs_to(&self, stream: &Stream) -> bool {
        self.commands
            .ptr_eq(&std::sync::Arc::downgrade(&stream.commands))
    }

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

pub enum Samples {
    Single(Vec<f64>),
    Batch(Vec<(f64, Vec<f64>)>),
    Wait(Duration),
}

/// Owned by the worker. No UI thread ever calls a sampling or stop function.
pub trait Sampler {
    fn poll(&mut self, t: f64, poll_ms: f64, last: f64) -> Result<Samples, String>;
    fn interrupt(&mut self, _new_run: bool) {}
    fn prefer_hss(&mut self, _prefer: bool) {}
    fn op(&mut self, op: ProbeOp);
}

struct Callbacks<S, O>(S, O);
impl<S: FnMut(f64) -> Result<Vec<f64>, String>, O: FnMut(ProbeOp)> Sampler for Callbacks<S, O> {
    fn poll(&mut self, t: f64, _: f64, _: f64) -> Result<Samples, String> {
        self.0(t).map(Samples::Single)
    }
    fn op(&mut self, op: ProbeOp) {
        self.1(op);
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
    #[cfg(test)]
    pub fn hardware_paced_with_start(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        on_op: impl FnMut(ProbeOp) + Send + 'static,
        poll_ms: f64,
        start_running: bool,
    ) -> Self {
        Self::worker_with_ops(sample, on_op, poll_ms > 0., true, poll_ms, start_running)
    }
    fn worker_with_ops(
        sample: impl FnMut(f64) -> Result<Vec<f64>, String> + Send + 'static,
        on_op: impl FnMut(ProbeOp) + Send + 'static,
        paced: bool,
        hardware: bool,
        poll_ms: f64,
        start_running: bool,
    ) -> Self {
        Self::with_sampler(
            move |_| Ok(Callbacks(sample, on_op)),
            paced,
            hardware,
            poll_ms,
            start_running,
        )
    }

    pub fn with_sampler<S: Sampler>(
        init: impl FnOnce(std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<S, String>
            + Send
            + 'static,
        mut paced: bool,
        hardware: bool,
        mut poll_ms: f64,
        start_running: bool,
    ) -> Self {
        let hss = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let active = hss.clone();
        let shutdown = std::sync::Arc::new(std::sync::OnceLock::<Shutdown>::new());
        let closing = shutdown.clone();
        let (commands, control) = mpsc::channel::<Command>();
        let (tx, frames) = mpsc::sync_channel(FRAME_QUEUE_CAPACITY);
        let overflows = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let lost = overflows.clone();
        let worker = thread::spawn(move || {
            let mut timing = Timing::default();
            let mut sampler = match init(active) {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let mut last: Option<f64> = None;
            // At most one read remains pending under UI backpressure.
            let mut pending = std::collections::VecDeque::<(f64, Vec<f64>)>::new();
            let mut poll_due = Instant::now();
            let mut writes = injection::Scheduler::default();
            let mut generation = if start_running { 1u64 } else { 0u64 };
            let mut paused = false;
            let mut paused_at: Option<Instant> = None;
            let mut paused_total = Duration::ZERO;
            let mut start = Instant::now();
            'outer: while closing.get().is_none() {
                // A command also wakes long polling waits and empty HSS reads.
                let poll_wait =
                    (generation != 0).then(|| poll_due.saturating_duration_since(Instant::now()));
                let wait = poll_wait
                    .into_iter()
                    .chain(writes.wait())
                    .min()
                    .filter(|_| !paused);
                let next = match wait {
                    Some(delay) => control.recv_timeout(delay),
                    None => control
                        .recv()
                        .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                };
                let mut next = match next {
                    Ok(cmd) => Some(cmd),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                while let Some(cmd) = next.take().or_else(|| control.try_recv().ok()) {
                    if closing.get().is_some() {
                        break 'outer;
                    }
                    if matches!(
                        cmd,
                        Command::Run(_)
                            | Command::SwapGeneration(_)
                            | Command::Stop
                            | Command::StopAndConfirm
                    ) {
                        pending.clear();
                        timing.boundary = true;
                        writes.invalidate();
                    }
                    if !matches!(
                        cmd,
                        Command::AddInjector(_)
                            | Command::WakeInjectors
                            | Command::ClearInjectors(_)
                    ) {
                        poll_due = Instant::now();
                    }
                    match cmd {
                        Command::AddInjector(job) => writes.add(job),
                        Command::InjectorChannels(names) => writes.reindex(&names),
                        Command::WakeInjectors => {}
                        Command::ClearInjectors(done) => {
                            writes.clear(&mut sampler);
                            if let Some(done) = done {
                                done();
                            }
                        }
                        Command::Run(id) => {
                            sampler.interrupt(true);
                            last = None;
                            generation = id;
                            paused = false;
                            writes.resume();
                            paused_at = None;
                            paused_total = Duration::ZERO;
                            start = Instant::now();
                        }
                        Command::SwapGeneration(id) => {
                            sampler.interrupt(false);
                            generation = id;
                        }
                        Command::PreferHss(prefer) => sampler.prefer_hss(prefer),
                        Command::SetPollMs(ms, pace) => {
                            if poll_ms != ms {
                                sampler.interrupt(false);
                            }
                            poll_ms = ms;
                            paced = pace;
                        }
                        Command::Stop => {
                            sampler.interrupt(false);
                            generation = 0;
                            paused = false;
                            writes.resume();
                            paused_at = None;
                        }
                        Command::StopAndConfirm => {
                            sampler.interrupt(false);
                            generation = 0;
                            paused = false;
                            writes.resume();
                            paused_at = None;
                            if tx.send(Ok((0, 0., vec![], timing))).is_err() {
                                break 'outer;
                            }
                        }
                        Command::Pause => {
                            timing.boundary = true;
                            sampler.interrupt(false);
                            if !paused {
                                writes.pause();
                                paused = true;
                                paused_at = Some(Instant::now());
                            }
                        }
                        Command::Unpause => {
                            if paused {
                                if let Some(at) = paused_at.take() {
                                    paused_total += at.elapsed();
                                }
                                writes.resume();
                                paused = false;
                            }
                        }
                        Command::Op(op) => {
                            // Long bursts of unrelated reads must not starve a due write.
                            writes.run(&mut sampler);
                            sampler.op(op);
                        }
                    }
                }
                if closing.get().is_some() {
                    break;
                }
                writes.run(&mut sampler);
                if generation == 0 || paused || Instant::now() < poll_due {
                    continue;
                }
                while let Some((ts, y)) = pending.pop_front() {
                    let ts = last.map_or(ts, |prev| ts.max(prev));
                    // HSS batches are retried on backpressure. Queue saturation
                    // here is not evidence of lost samples.
                    timing.hss = true;
                    timing.target_ms = 0.;
                    match tx.try_send(Ok((generation, ts, y, timing))) {
                        Ok(()) => {
                            timing.boundary = false;
                            last = Some(ts);
                        }
                        Err(mpsc::TrySendError::Full(Ok((_, _, y, _)))) => {
                            pending.push_front((ts, y));
                            poll_due = Instant::now() + Duration::from_millis(1);
                            continue 'outer;
                        }
                        Err(_) => break 'outer,
                    }
                }
                if closing.get().is_some() {
                    break;
                }
                let iter_start = Instant::now();
                let t = start.elapsed().saturating_sub(paused_total).as_secs_f64();
                match sampler.poll(t, poll_ms, last.unwrap_or(0.0)) {
                    Err(e) => {
                        writes.clear(&mut sampler);
                        let _ = tx.send(Err(e));
                        break;
                    }
                    Ok(Samples::Wait(delay)) => poll_due = Instant::now() + delay,
                    Ok(Samples::Batch(batch)) => {
                        if let Some((_, y)) = batch.last() {
                            writes.capture(y);
                        }
                        pending = batch.into();
                    }
                    Ok(Samples::Single(y)) => {
                        writes.capture(&y);
                        let ts = if paced && !hardware {
                            t
                        } else {
                            start.elapsed().saturating_sub(paused_total).as_secs_f64()
                        };
                        let stamped = last.map_or(ts, |prev| ts.max(prev + 1e-6));
                        last = Some(stamped);
                        // Preserve bounded, non-blocking delivery for a slow UI.
                        timing.hss = false;
                        timing.target_ms = if paced { poll_ms } else { 0. };
                        match tx.try_send(Ok((generation, stamped, y, timing))) {
                            Ok(()) => timing.boundary = false,
                            Err(mpsc::TrySendError::Full(_)) => {
                                timing.overflow_total += 1;
                                lost.store(timing.overflow_total, std::sync::atomic::Ordering::Relaxed);
                            }
                            Err(mpsc::TrySendError::Disconnected(_)) => break,
                        }
                        if paced && poll_ms > 0.0 {
                            poll_due = iter_start + Duration::from_secs_f64(poll_ms / 1000.);
                        }
                    }
                }
            }
            writes.clear(&mut sampler);
            if let Some(reply) = closing.get().and_then(|s| s.resume.as_ref()) {
                sampler.op(ProbeOp::Resume { reply: reply.clone() });
            }
        });
        Self {
            startup: None,
            points: Default::default(),
            frames,
            overflows,
            hss,
            commands: commands.into(),
            worker: Some(worker),
            shutdown,
            generation: 1,
            running: start_running,
            paused: false,
            hardware,
            error: String::new(),
        }
    }
    pub fn overflows(&self) -> u64 {
        self.overflows.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn hss_active(&self) -> bool {
        self.hss.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn set_prefer_hss(&self, prefer: bool) {
        let _ = self.commands.send(Command::PreferHss(prefer));
    }
    pub fn set_poll_ms(&self, poll_ms: f64, adaptive: bool) {
        let clamped = if self.hardware {
            poll_ms.clamp(0.0, 5000.0)
        } else {
            poll_ms.clamp(0.1, 5000.0)
        };
        let _ = self.commands.send(Command::SetPollMs(
            clamped,
            !(self.hardware && adaptive && clamped <= 0.15),
        ));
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
    pub(crate) fn injector_channels(&self, names: &[String]) {
        if self.hardware {
            let _ = self.commands.send(Command::InjectorChannels(names.to_vec()));
        }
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
                if let Err(e) = self.halt() {
                    let _ = self.commands.send(Command::Unpause);
                    return Err(e);
                }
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

    pub(crate) fn release_from_ui(mut self) -> Release {
        let (resume, result) = if self.paused {
            let (tx, rx) = mpsc::channel();
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        let _ = self.shutdown.set(Shutdown { resume });
        self.startup.take();
        // Wake paused/idle workers. Dropping frames also frees blocked sends.
        let _ = self.commands.send(Command::WakeInjectors);
        Release {
            worker: self.worker.take().expect("live stream owns its worker"),
            resume: result,
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        if self.worker.is_none() {
            return; // The worker owns cleanup after a GUI disconnect.
        }
        let _ = self.commands.send(Command::ClearInjectors(None));
        self.startup.take(); // Cancel pending managed server launches before joining.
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
