//! One instance per algorithm, shared by all its output columns. Run untrusted
//! instructions outside Qt, keeping the sample/trigger order deterministic.
use crate::algorithm::Machine;
use serde_json::Value;
use std::{sync::mpsc, time::Duration};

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
    pub error: Option<String>,
}

impl Worker {
    pub fn new(id: &str, spec: &Value, inputs: Vec<usize>) -> Result<Self, String> {
        if inputs.len() != spec["inputs"].as_array().ok_or("算法输入无效")?.len()
            || inputs.len() > 26
        {
            return Err("算法输入绑定与声明不一致".into());
        }
        let mut machine = Machine::new(spec)?;
        let (send, frames) = mpsc::sync_channel::<Frame>(1);
        let (results, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("fx-wasm".into())
            .spawn(move || {
                let mut started = false;
                for frame in frames {
                    let result = (|| {
                        if started && frame.dt <= 0. {
                            machine.reset()?
                        }
                        started = true;
                        machine.step(frame.t, frame.dt, &frame.inputs)
                    })();
                    if results.send(result).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            send,
            receive,
            inputs,
            outputs: vec![],
            id: id.into(),
            error: None,
        })
    }

    pub fn step(&mut self, t: f64, dt: f64, frame: &mut [f64]) {
        let inputs: Vec<_> = self.inputs.iter().map(|&i| frame[i]).collect();
        for &(index, _) in &self.outputs {
            frame[index] = f64::NAN
        }
        if self.error.is_some() || inputs.iter().any(|v| !v.is_finite()) {
            return;
        }
        let result = self
            .send
            .try_send(Frame { t, dt, inputs })
            .map_err(|_| "算法线程不可用".to_owned())
            .and_then(|_| {
                self.receive
                    .recv_timeout(Duration::from_millis(10))
                    .map_err(|_| "算法超时，已停用".to_owned())
            })
            .and_then(|v| v);
        match result {
            Ok(values) => {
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
