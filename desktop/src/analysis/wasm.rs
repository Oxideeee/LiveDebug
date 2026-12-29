//! One instance per algorithm, shared by all its output columns. Run untrusted
//! instructions outside Qt, keeping the sample/trigger order deterministic.
use crate::algorithm::Processor;
use serde_json::Value;
use std::{
    sync::{mpsc, Arc, OnceLock},
    time::Duration,
};

struct Frame {
    t: f64,
    dt: f64,
    inputs: Vec<f64>,
}

pub(super) struct Worker {
    send: mpsc::SyncSender<Frame>,
    receive: mpsc::Receiver<Result<Vec<f64>, String>>,
    pub inputs: Vec<usize>,
    pub outputs: Vec<(usize, usize)>,
    pub id: String,
    ready: Arc<OnceLock<Result<(), String>>>,
    pub error: Option<String>,
    pub elapsed_ns: u128,
    pub calls: u64,
    reset_pending: bool,
}

impl Worker {
    pub fn new(id: &str, spec: &Value, inputs: Vec<usize>) -> Result<Self, String> {
        if inputs.len() != spec["inputs"].as_array().ok_or("算法输入无效")?.len()
            || inputs.len() > 26
        {
            return Err("算法输入绑定与声明不一致".into());
        }
        let python = spec["language"] == "python";
        let pending = if python {
            Processor::validate_python(spec)?;
            Some(spec.clone())
        } else {
            None
        };
        let compiled = if python {
            None
        } else {
            Some(Processor::new(spec)?)
        };

        let ready = Arc::new(OnceLock::new());
        let initialized = ready.clone();
        let (send, frames) = mpsc::sync_channel::<Frame>(1);
        let (results, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name(if python { "fx-python" } else { "fx-wasm" }.into())
            .spawn(move || {
                let mut machine = match (compiled, pending) {
                    (Some(machine), _) => machine,
                    (_, Some(spec)) => match Processor::new(&spec) {
                        Ok(m) => m,
                        Err(e) => {
                            let _ = initialized.set(Err(e));
                            return;
                        }
                    },
                    _ => return,
                };
                let _ = initialized.set(Ok(()));
                let mut started = false;
                for frame in frames {
                    let result =
                        machine.step(frame.t, frame.dt, &frame.inputs, started && frame.dt <= 0.);
                    started = true;
                    let failed = result.is_err();
                    if results.send(result).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            ready,
            send,
            receive,
            inputs,
            outputs: vec![],
            id: id.into(),
            error: None,
            elapsed_ns: 0,
            calls: 0,
            reset_pending: false,
        })
    }

    pub fn starting(&self) -> bool {
        self.ready.get().is_none()
    }

    pub fn step(&mut self, t: f64, dt: f64, frame: &mut [f64]) {
        // A derivative can be undefined on the first frame of a new segment.
        self.reset_pending |= dt <= 0.;
        let inputs: Vec<_> = self.inputs.iter().map(|&i| frame[i]).collect();
        for &(index, _) in &self.outputs {
            frame[index] = f64::NAN
        }
        if self.error.is_some() || inputs.iter().any(|v| !v.is_finite()) {
            return;
        }
        if let Some(Err(e)) = self.ready.get() {
            self.error = Some(e.clone());
            return;
        }
        // The live pump defers draining its queue until startup has completed.
        // A replay worker may already be processing its first frame.
        let timeout = if self.starting() { 600 } else { 10 };
        let dt = if std::mem::take(&mut self.reset_pending) {
            0.
        } else {
            dt
        };
        let begin = std::time::Instant::now();
        let result = self
            .send
            .try_send(Frame { t, dt, inputs })
            .map_err(|_| "算法线程不可用".to_owned())
            .and_then(|_| {
                self.receive
                    .recv_timeout(Duration::from_millis(timeout))
                    .map_err(|_| "算法超时，已停用".to_owned())
            })
            .and_then(|v| v);
        match result {
            Ok(values) => {
                self.elapsed_ns += begin.elapsed().as_nanos();
                self.calls += 1;
                for &(index, output) in &self.outputs {
                    frame[index] = values
                        .get(output)
                        .copied()
                        .filter(|v| v.is_finite())
                        .unwrap_or(f64::NAN);
                }
            }
            Err(e) => self.error = Some(e),
        }
    }
}
