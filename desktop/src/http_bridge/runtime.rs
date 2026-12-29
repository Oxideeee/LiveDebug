use super::{
    dispatch::Request,
    io::{Target, Writes},
    *,
};
use crate::{
    ai_engine::{
        Binding, ClosedLoopControllerHub, ExternalPolicyBinding, InternalInjectorBinding, Output,
    },
    stream::injection::{Job, Stats, Status},
    Recording,
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::mpsc,
    time::Instant,
};

type Completion = Box<dyn FnOnce(&mut Runtime, &mut Recording) + Send>;
struct Runtime {
    dispatcher: Arc<Dispatcher>,
    stop: Option<Arc<AtomicBool>>,
    port: u16,
    allow: bool,
    valid: Arc<AtomicBool>,
    hub: ClosedLoopControllerHub,
    targets: HashMap<String, Target>,
    start: Instant,
    logs: VecDeque<String>,
    calls: u64,
    alarms: u64,
    current: Option<Request>,
    events: VecDeque<Value>,
    tx: mpsc::Sender<Completion>,
    rx: mpsc::Receiver<Completion>,
    control_busy: bool,
    stats: Arc<Stats>,
}
impl Default for Runtime {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            dispatcher: Default::default(),
            stop: None,
            port: 8770,
            allow: false,
            valid: Arc::new(AtomicBool::new(true)),
            hub: Default::default(),
            targets: Default::default(),
            start: Instant::now(),
            logs: Default::default(),
            calls: 0,
            alarms: 0,
            current: None,
            events: Default::default(),
            tx,
            rx,
            control_busy: false,
            stats: Default::default(),
        }
    }
}
// Each Qt application owns one project window. Never access this thread-local from HTTP jobs.
thread_local! { static RT: RefCell<Runtime> = RefCell::default(); }

fn latest(r: &Recording, name: &str) -> Option<f64> {
    r.ai_samples(name, 0.)
        .or_else(|| r.ai_samples(&format!("{name}[0]"), 0.))?
        .1
        .last()
        .copied()
        .filter(|v| v.is_finite())
}
pub(super) fn virtual_name(n: &str) -> bool {
    ["ai.", "nn.", "shadow."].iter().any(|p| n.starts_with(p))
}
fn names(r: &Recording, a: &Value) -> Vec<String> {
    let mut ns: Vec<_> = a
        .get("vars")
        .unwrap_or(&a["names"])
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if a["include_watch"].as_bool().unwrap_or(ns.is_empty()) {
        for s in r.names().into_iter().chain(r.math_names()) {
            let n = s.trim_start_matches("[模拟] ").to_string();
            if !ns.contains(&n) {
                ns.push(n)
            }
        }
    }
    ns
}
impl Runtime {
    fn log(&mut self, s: impl Into<String>) {
        if self.logs.len() >= 80 {
            self.logs.pop_front();
        }
        self.logs.push_back(s.into());
    }
    fn status(&self) -> Value {
        json!({"ok":true,"running":self.stop.is_some(),"port":self.port,"allow_write":self.allow,"injection_count":self.hub.injectors.len(),"external_count":self.hub.policies.len(),"watchdog_count":self.alarms,"logs":self.logs})
    }
    fn engine(&self) -> Value {
        json!({"write_stats":self.stats.info(),"injectors":self.hub.injectors.values().map(InternalInjectorBinding::info).collect::<Vec<_>>(),"external_policies":self.hub.policies.values().map(ExternalPolicyBinding::info).collect::<Vec<_>>()})
    }
    fn cancel(&mut self) {
        self.valid.store(false, Ordering::Release);
        self.valid = Arc::new(AtomicBool::new(true));
    }
    fn stop_all(&mut self, r: &mut Recording) -> Value {
        r.cancel_tuning();
        self.dispatcher.cancel_injections();
        self.cancel();
        let (n, safe) = self.hub.emergency_stop();
        self.fallback(r, safe);
        self.allow = false;
        self.targets.clear();
        self.log(format!("急停 · 已停止 {n} 路，写入已锁定"));
        json!({"ok":true,"stopped":n,"write_unlocked":false})
    }
    fn fallback(&mut self, r: &mut Recording, safe: Vec<Output>) {
        if !self.allow {
            return;
        }
        let mut items = vec![];
        for o in safe {
            let _ = r.push_ai(&o.name, o.safe);
            if let Err(e) = self.prepare(r, &o.target, &json!(o.safe), &mut items) {
                self.log(format!("安全值失败: {e}"))
            }
        }
        self.apply(r, items, None, true);
    }
    fn prepare(
        &mut self,
        r: &mut Recording,
        name: &str,
        v: &Value,
        items: &mut Vec<(Target, Vec<u8>)>,
    ) -> Result<(), String> {
        if !self.allow {
            return Err("write_locked".into());
        }
        if r.ai_channel(name) || virtual_name(name) {
            let new = !r.ai_channel(name);
            r.push_ai(name, v.as_f64().ok_or("expected finite scalar")?)?;
            if new {
                self.events.push_back(json!({"channels":r.names()}));
            }
        } else {
            if !r.is_hardware() {
                return Err("not connected to hardware".into());
            }
            let target = self.targets.get(name).ok_or("unknown target")?;
            items.push((target.clone(), target.encode(v)?));
        }
        Ok(())
    }
    fn apply(
        &mut self,
        r: &Recording,
        items: Vec<(Target, Vec<u8>)>,
        reply: Option<(u64, Value)>,
        safe: bool,
    ) {
        // Read external policy inputs after the ordered write, even when sampling is stopped.
        let reads: Vec<_> = reply
            .as_ref()
            .and_then(|(_, v)| v["inputs"].as_object())
            .into_iter()
            .flat_map(|m| m.keys())
            .filter_map(|n| self.targets.get(n).map(|t| (n.clone(), t.clone())))
            .collect();
        if items.is_empty() && reads.is_empty() {
            if let Some((id, v)) = reply {
                self.dispatcher.finish(id, v)
            }
            return;
        }
        let Some(port) = r.ai_port() else {
            if let Some((id, _)) = reply {
                self.dispatcher.finish(id, error("disconnected"))
            }
            return;
        };
        let valid = if safe {
            Arc::new(AtomicBool::new(true))
        } else {
            self.valid.clone()
        };
        let task = Writes {
            items,
            valid,
            deadline: Instant::now() + Duration::from_secs(if safe { 5 } else { 1 }),
        };
        let queue = self.dispatcher.clone();
        let tx = self.tx.clone();
        io::submit(move || {
            let res = task.run(&port);
            if let Err(ref e) = res {
                let msg = format!("写入失败: {e}");
                let _ = tx.send(Box::new(move |rt, _| rt.log(msg)));
            }
            if let Some((id, mut value)) = reply {
                if res.is_ok() {
                    for (name, target) in reads {
                        if let Ok(values) = target.read(&mut &port) {
                            value["inputs"][name] = if values.len() == 1 {
                                json!(values[0])
                            } else {
                                json!(values)
                            };
                        }
                    }
                }
                queue.finish(id, res.map_or_else(error, |_| value))
            }
        });
    }
    fn tick(&mut self, r: &mut Recording) {
        r.drain_injection_points();
        while let Ok(done) = self.rx.try_recv() {
            done(self, r)
        }
        if self.hub.injectors.is_empty() && self.hub.policies.is_empty() {
            return;
        }
        let now = Instant::now();
        for p in self.hub.check_watchdogs(now) {
            self.alarms += 1;
            let message = format!("看门狗超时 · 已停止 {}", p.binding.id);
            self.events.push_back(json!({"log":message,"level":"warn"}));
            self.log(message);
            if p.binding.write {
                self.cancel();
                self.fallback(r, p.binding.fallback());
            }
        }
        let t = now.duration_since(self.start).as_secs_f64();
        let mut expired = vec![];
        let mut failures = vec![];
        let mut outputs = vec![];
        for (id, b) in &mut self.hub.injectors {
            if b.worker.is_some() {
                continue;
            }
            if b.expired(t) {
                expired.push(id.clone());
                continue;
            }
            if !b.due(t) || r.paused() {
                continue;
            }
            let x: Option<Vec<_>> = b.binding.inputs.iter().map(|n| latest(r, n)).collect();
            if b.binding.write && x.is_none() {
                continue;
            }
            let values = b.evaluate(t, &x.unwrap_or_else(|| vec![0.; b.binding.inputs.len()]));
            let values = match values {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!("注入失败 · {id} · {e}"));
                    expired.push(id.clone());
                    continue;
                }
            };
            if values.is_empty() {
                expired.push(id.clone());
                continue;
            }
            for (o, (_, v, _)) in b.binding.outputs.iter().zip(values) {
                outputs.push((o.clone(), v, b.binding.write));
            }
        }
        let mut items = vec![];
        for (o, v, write) in outputs {
            if let Err(e) = r.push_ai(&o.name, v).and_then(|_| {
                if write {
                    self.prepare(r, &o.target, &json!(v), &mut items)
                } else {
                    Ok(())
                }
            }) {
                self.log(e);
                self.stop_all(r);
                return;
            }
        }
        self.apply(r, items, None, false);
        for msg in failures {
            self.log(msg)
        }
        for id in expired {
            let b = self.hub.injectors.remove(&id).unwrap();
            self.log(format!("注入已结束 · {id}"));
            self.fallback(r, b.binding.fallback());
        }
    }
    fn finished(&mut self, id: String, status: Arc<Status>, error: Option<String>) {
        // A replacement may already be running under the same user-provided id.
        if self
            .hub
            .injectors
            .get(&id)
            .and_then(|i| i.worker.as_ref())
            .is_some_and(|s| Arc::ptr_eq(s, &status))
        {
            self.hub.injectors.remove(&id);
        }
        let v = status.stats.info();
        let level = if error.is_some() { "error" } else { "ok" };
        let reason = error.map_or_else(|| "注入已结束".to_string(), |e| format!("注入失败 · {e}"));
        let message = format!(
            "{reason} · {id} · 写 {} 次 · {:.1} Hz · P95 {:.2} ms · Max {:.2} ms · 迟到 {} · 饱和 {}",
            v["write_count"], v["actual_write_hz"].as_f64().unwrap_or_default(),
            v["p95_dt_ms"].as_f64().unwrap_or_default(), v["max_dt_ms"].as_f64().unwrap_or_default(),
            v["late_count"], v["saturation_count"]
        );
        self.events.push_back(json!({"log":message,"level":level}));
        self.log(message);
    }
    fn remove_injector(&mut self, r: &Recording, id: &str) -> Option<Binding> {
        let mut old = self.hub.injectors.remove(id)?;
        if let Some(status) = old.worker {
            status.valid.store(false, Ordering::Release);
            if let Some(port) = r.ai_port() {
                port.wake_injectors();
            }
            // The worker owns the fallback, including bitfield RMW.
            old.binding.write = false;
        }
        Some(old.binding)
    }
    fn bind(
        &mut self,
        r: &mut Recording,
        a: &Value,
        ctx: &Value,
        external: bool,
        mut injector: Option<InternalInjectorBinding>,
    ) -> Result<Value, String> {
        let id = a["id"]
            .as_str()
            .unwrap_or(if external { "nn0" } else { "sig0" });
        match a["action"].as_str() {
            Some("list") => {
                let engine = self.engine();
                return Ok(
                    json!({"ok":true,"injectors":engine["injectors"],"policies":engine["external_policies"],"write_stats":engine["write_stats"]}),
                );
            }
            Some("stop" | "remove") => {
                let old = if external {
                    self.hub.policies.remove(id).map(|p| p.binding)
                } else {
                    self.remove_injector(r, id)
                };
                if let Some(b) = old.as_ref().filter(|b| b.write) {
                    self.cancel();
                    self.fallback(r, b.fallback())
                }
                return Ok(json!({"ok":true,"stopped":id,"existed":old.is_some()}));
            }
            _ => {}
        }
        if a["mode"] == "write" && !self.allow {
            return Err("write_locked".into());
        }
        let b = Binding::parse(a, external)?;
        if b.write && r.math_names().any(|name| b.inputs.contains(&name) || b.outputs.iter().any(|o| o.target == name)) {
            return Err("数学通道仅用于主机分析".into());
        }
        let mut destinations = Vec::new();
        let ns: Vec<_> = b.outputs.iter().map(|o| o.name.clone()).collect();
        for o in &b.outputs {
            if b.write && !virtual_name(&o.target) && !r.ai_channel(&o.target) {
                if !r.is_hardware() {
                    return Err("not connected to hardware".into());
                }
                let target = Target::resolve(ctx, &o.target)?;
                destinations.push(Some(target.clone()));
                target.encode(&json!(o.safe))?;
                self.targets.insert(o.target.clone(), target);
            } else {
                destinations.push(None);
            }
        }
        let inputs = b.inputs.clone();
        let observed_targets: Vec<_> = b.outputs.iter().map(|o| o.target.clone()).collect();
        if external && r.is_hardware() {
            for name in &inputs {
                if !r.ai_channel(name) {
                    if let Ok(target) = Target::resolve(ctx, name) {
                        self.targets.insert(name.clone(), target);
                    }
                }
            }
        }
        let start = self.start.elapsed().as_secs_f64();
        if let Some(i) = injector.as_mut() {
            i.restart(start)
        } else if !external {
            injector = Some(InternalInjectorBinding::new(b.clone(), a, start)?)
        }
        let hardware = destinations.iter().any(Option::is_some);
        let worker_inputs = if hardware && !external {
            inputs
                .iter()
                .map(|n| Ok((r.probe_index(n), Target::resolve(ctx, n)?)))
                .collect::<Result<Vec<_>, String>>()?
        } else {
            vec![]
        };
        for n in &ns {
            r.ensure_ai(n)?
        }
        let mut out = json!({"ok":true,"virtual_channels":ns});
        let old = if external {
            self.hub.policies.remove(&b.id).map(|p| p.binding)
        } else {
            self.remove_injector(r, &b.id)
        };
        if let Some(old) = old.filter(|old| old.write) {
            self.cancel();
            self.fallback(r, old.fallback());
        }
        if let Some(mut i) = injector {
            if hardware {
                let status = Arc::new(Status::default());
                i.worker = Some(status.clone());
                let tx = self.tx.clone();
                let id = b.id.clone();
                let finished = status.clone();
                let done = Box::new(move |error: Option<String>| {
                    let _ = tx.send(Box::new(move |rt, _| rt.finished(id, finished, error)));
                });
                self.dispatcher.install(
                    r.ai_port().ok_or("disconnected")?,
                    Job {
                        program: i.clone(),
                        inputs: worker_inputs,
                        outputs: destinations,
                        status,
                        total: self.stats.clone(),
                        points: r.injection_points().ok_or("disconnected")?,
                        done,
                        start: Instant::now(),
                    },
                )?;
            }
            out["injector"] = i.info();
            self.hub.injectors.insert(b.id.clone(), i);
        } else {
            let p = ExternalPolicyBinding {
                binding: b,
                watchdog_ms: a["watchdog_ms"].as_u64().unwrap_or(500).clamp(50, 10000),
                last_step_instant: Instant::now(),
                steps: 0,
            };
            out["policy"] = p.info();
            self.hub.policies.insert(p.binding.id.clone(), p);
        }
        let plot = a.get("auto_plot").or(a.get("plot")) != Some(&Value::Bool(false));
        self.events.push_back(
            json!({"channels":r.names(),"plot":if plot{ns}else{vec![]},"inputs":inputs,"observed_targets":observed_targets}),
        );
        Ok(out)
    }
    fn step(&mut self, r: &mut Recording, req: &Request) -> Result<(), String> {
        let a = &req.args;
        let id = a["id"].as_str().unwrap_or("nn0");
        let p = self.hub.policies.get_mut(id).ok_or("policy_not_found")?;
        let b = p.binding.clone();
        if b.write && (!self.allow || r.paused()) {
            return Err("write_locked".into());
        }
        let raw: Vec<f64> =
            serde_json::from_value(a["outputs"].clone()).map_err(|_| "expected numeric outputs")?;
        if raw.len() != b.outputs.len() {
            return Err("dimension mismatch".into());
        }
        let mut items = vec![];
        let mut applied = vec![];
        for (o, v) in b.outputs.iter().zip(raw) {
            let (_, y, clamped) = o.clamp(v);
            if b.write {
                self.prepare(r, &o.target, &json!(y), &mut items)?
            }
            r.push_ai(&o.name, y)?;
            applied.push(json!({"target":o.target,"virtual_name":o.name,"raw":v,"value":y,"clamped":clamped}));
        }
        let p = self.hub.policies.get_mut(id).unwrap();
        p.last_step_instant = Instant::now();
        p.steps += 1;
        let mut inputs = json!({});
        for n in &b.inputs {
            inputs[n] = json!(latest(r, n))
        }
        let out = json!({"ok":true,"id":id,"mode":if b.write{"write"}else{"shadow"},"applied":applied,"inputs":inputs,"step_count":p.steps,"seq":a["seq"].as_u64().unwrap_or(p.steps),"wrote_hw":!items.is_empty(),"ts":self.start.elapsed().as_secs_f64()});
        self.apply(r, items, Some((req.id, out)), false);
        Ok(())
    }
    fn control(&mut self, r: &mut Recording, req: &Request, ctx: Value) -> Result<(), String> {
        let action = req.args["action"].as_str().unwrap_or("status");
        if action == "status" {
            self.dispatcher.finish(req.id, self.state(r, ctx));
            return Ok(());
        }
        if !self.allow {
            return Err("write_locked".into());
        }
        if self.control_busy || r.disconnect_pending() {
            return Err("probe busy".into());
        }
        let run = match action {
            "run" | "start_polling" => Some(true),
            "stop" | "stop_polling" => Some(false),
            _ => None,
        };
        let id = req.id;
        let tx = self.tx.clone();
        let queue = self.dispatcher.clone();
        let valid = self.valid.clone();
        let deadline = req.deadline;
        if action == "connect" {
            if r.live() {
                return Err("already connected".into());
            }
            self.control_busy = true;
            std::thread::spawn(move || {
                let mut new = Recording::default();
                new.set_prefer_hss(ctx["prefer_hss"] != false);
                let mut mode = ctx["mode"].as_str().unwrap_or("").to_string();
                if mode == "jlink:" {
                    if let Ok(probes) =
                        serde_json::from_str::<Value>(&crate::jlink::discover_probes())
                    {
                        if let Some(sn) = probes[0]["serial"].as_str() {
                            mode.push_str(sn);
                        }
                    }
                }
                let result = new.connect_in_place(
                    &mode,
                    &ctx.to_string(),
                    ctx["speed"].as_u64().unwrap_or(4000) as u32,
                    ctx["poll"].as_f64().unwrap_or(1.),
                    ctx["adaptive"] == true,
                    false,
                ).and_then(|names| loop {
                    if !valid.load(Ordering::Acquire) || Instant::now() >= deadline {
                        break Err("connect cancelled".into());
                    }
                    match new.probe_startup().as_str() {
                        "pending" => std::thread::sleep(std::time::Duration::from_millis(10)),
                        "" => break Ok(names),
                        error => break Err(error.to_owned()),
                    }
                });
                let _ = tx.send(Box::new(move |rt, r| {
                    rt.control_busy = false;
                    let out = match result {
                        Ok(_) if !r.live() && valid.load(Ordering::Acquire) && Instant::now() < deadline => {
                            for n in r.names().into_iter().filter(|n|r.ai_channel(n)) {
                                let _=new.ensure_ai(&n);
                            }
                            *r = new;
                            rt.events.push_back(json!({"connection":true,"channels":r.names(),"running":false,"paused":false}));
                            json!({"ok":true,"connected":true})
                        }
                        _ => {
                            std::thread::spawn(move || drop(new));
                            error(result.err().unwrap_or("connect cancelled".into()))
                        }
                    };
                    queue.finish(id, out);
                }));
            });
            return Ok(());
        }
        if action == "disconnect" {
            self.stop_all(r);
            r.disconnect_from_ui();
            self.events.push_back(
                json!({"connection":false,"channels":[],"running":false,"paused":false}),
            );
            queue.finish(id, json!({"ok":true,"connected":false}));
            return Ok(());
        }
        if !r.live() {
            return Err("not connected".into());
        }
        if run.is_none()
            && !matches!(
                action,
                "pause" | "resume" | "reset" | "reset_run" | "reset_halt"
            )
        {
            return Err("invalid probe action".into());
        }
        if let Some(port) = r.ai_port().filter(|_| run.is_none() || r.paused()) {
            self.control_busy = true;
            let action = action.to_owned();
            io::submit(move || {
                let result = if valid.load(Ordering::Acquire) && Instant::now() < deadline {
                    port.control(&action)
                } else {
                    Err("cancelled".into())
                };
                let _ = tx.send(Box::new(move |rt, r| {
                    rt.control_busy = false;
                    let res = result.and_then(|paused| r.ai_control_done(&port, paused));
                    queue.finish(id, res.map_or_else(error, |_| rt.control_state(r, run)))
                }));
            });
        } else {
            if !r.is_hardware() {
                if action.starts_with("reset") {
                    r.clear_samples()
                }
                r.set_paused(matches!(action, "pause" | "reset_halt"))?;
            }
            queue.finish(id, self.control_state(r, run))
        }
        Ok(())
    }
    fn control_state(&mut self, r: &mut Recording, run: Option<bool>) -> Value {
        if let Some(enabled) = run {
            r.run(enabled)
        }
        let out = json!({"ok":true,"running":r.ai_running(),"paused":r.paused()});
        self.events.push_back(out.clone());
        out
    }
    fn state(&self, r: &Recording, mut ctx: Value) -> Value {
        let mut watches = ctx["watch"].as_array().cloned().unwrap_or_default();
        for n in r.names() {
            let name = n.trim_start_matches("[模拟] ");
            if r.ai_channel(name) || name.starts_with("rtt.") {
                watches.push(json!({"name":name,"kind":"virtual","dtype":"f64","visible":true}))
            }
        }
        for w in &mut watches {
            let name = w["name"].as_str().unwrap_or("");
            let count = w["count"].as_u64().unwrap_or(1).clamp(1, 4096);
            let value = if count == 1 {
                json!(latest(r, name))
            } else {
                json!((0..count)
                    .map(|i| latest(r, &format!("{name}[{i}]")))
                    .collect::<Vec<_>>())
            };
            let samples = r.ai_samples(name, f64::INFINITY).map_or(0, |p| p.1.len());
            w["samples"] = json!(samples);
            w["last_values"] = value;
        }
        ctx["ok"] = json!(true);
        ctx["watch_count"] = json!(watches.len());
        ctx["watch"] = json!(watches);
        ctx["watches"] = json!(watches);
        ctx["window_count"] = json!(ctx["windows"].as_array().map_or(0, Vec::len));
        ctx["connected"] = json!(r.live());
        ctx["running"] = json!(r.ai_running());
        ctx["paused"] = json!(r.paused());
        ctx["rate_hz"] = json!(r.rate());
        ctx["sampling_quality"] = r.quality_summary();
        ctx["hss_active"] = json!(r.hss_active());
        ctx["swd_blocks"] = json!(r.swd_blocks());
        ctx["allow_write"] = json!(self.allow);
        ctx["write_unlocked"] = json!(self.allow);
        ctx["bridge_running"] = json!(self.stop.is_some());
        ctx["bridge_port"] = json!(self.port);
        ctx["bridge_calls"] = json!(self.calls);
        ctx["ai_engine"] = self.engine();
        ctx["injection_count"] = json!(self.hub.injectors.len());
        ctx["external_count"] = json!(self.hub.policies.len());
        ctx["watchdog_count"] = json!(self.alarms);
        ctx
    }
    fn execute(&mut self, r: &mut Recording, req: Request, ctx: Value) -> Result<(), String> {
        let a = &req.args;
        let queue = self.dispatcher.clone();
        let id = req.id;
        if req.deadline <= Instant::now() && req.command != "ld_emergency_stop" {
            return Err("expired request".into());
        }
        if req.command == "ld_inject_signal" && req.stop_generation != queue.stop_generation() {
            return Err("injection cancelled by emergency stop".into());
        }
        if ctx["ok"] == false {
            queue.finish(id, ctx);
            return Ok(());
        }
        let value = match req.command.as_str() {
            "ld_manage_identification" | "ld_manage_filter" | "ld_restore_version" | "ld_manage_versions" | "ld_list_operations" | "ld_blackbox" => ctx,
            "ld_fit_model" | "ld_compare_shadow" | "ld_frequency_response" | "ld_identify_system" | "ld_find_resonance" | "ld_analyze_delay" | "ld_preview_filter" | "ld_compare_filter" | "ld_export_filter" | "ld_analyze_spectrogram" => {
                let job=r.lab_job(&ctx.to_string())?;
                std::thread::spawn(move || {
                    let mut out=job.evaluate().unwrap_or_else(error);
                    if matches!(req.command.as_str(),"ld_find_resonance"|"ld_identify_system") {
                        out.as_object_mut().unwrap().remove("points");
                    }
                    queue.finish(id,out);
                });
                return Ok(())
            }
            "ld_get_state" => self.state(r, ctx),
            "ld_manage_capsule"
            | "ld_manage_math"
            | "ld_preview_math"
            | "ld_manage_tuning"
            | "ld_apply_tuning"
            | "ld_rollback_tuning"
            | "ld_manage_response"
            | "ld_analyze_response"
            | "ld_manage_experiments"
            | "ld_compare_experiments"
            | "ld_manage_trigger"
            | "ld_create_algorithm"
            | "ld_update_algorithm"
            | "ld_bind_algorithm"
            | "ld_run_algorithm"
            | "ld_set_algorithm_params"
            | "_algorithm_source"
            | "_algorithm_compiled"
            | "ld_manage_window"
            | "ld_manage_watch"
            | "ld_bind_plots"
            | "ld_bind_pose" => ctx,
            "ld_read_rtt" => {
                let mut out = ctx;
                out["stream_channels"] = json!(r
                    .names()
                    .iter()
                    .filter(|n| n.starts_with("rtt."))
                    .map(|n| {
                        let samples = r.ai_samples(n, f64::INFINITY).map_or(0, |p| p.1.len());
                        json!({"name":n,"sample_count":samples,"latest":latest(r,n)})
                    })
                    .collect::<Vec<_>>());
                out
            }
            "ld_probe_control" => return self.control(r, &req, ctx),
            "ld_inject_signal" | "ld_bind_external_policy" => self.bind(
                r,
                a,
                &ctx,
                req.command == "ld_bind_external_policy",
                req.injector,
            )?,
            "ld_emergency_stop" => self.stop_all(r),
            "controller/step" => return self.step(r, &req),
            "ld_write_vars" => {
                if !self.allow {
                    return Err("write_locked".into());
                }
                let mut items = vec![];
                let writes = a["writes"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(std::slice::from_ref(a));
                if writes.is_empty() {
                    return Err("missing writes".into());
                }
                for w in writes {
                    let name = w["name"]
                        .as_str()
                        .or(w["var"].as_str())
                        .ok_or("missing name")?;
                    if !virtual_name(name) && !r.ai_channel(name) {
                        self.targets
                            .insert(name.to_owned(), Target::resolve(&ctx, name)?);
                    }
                    let mut v = w["value"].clone();
                    if w.get("min").is_some() || w.get("max").is_some() {
                        let lo = w["min"].as_f64().unwrap_or(f64::NEG_INFINITY);
                        let hi = w["max"].as_f64().unwrap_or(f64::INFINITY);
                        if lo > hi {
                            return Err("invalid bounds".into());
                        }
                        v = json!(v.as_f64().ok_or("expected number")?.clamp(lo, hi));
                    }
                    self.prepare(r, name, &v, &mut items)?;
                }
                self.apply(
                    r,
                    items,
                    Some((id, json!({"ok":true,"count":writes.len()}))),
                    false,
                );
                return Ok(());
            }
            "ld_read_snapshot" => {
                if a["fresh"] != false && r.ai_running() {
                    let failure = r.pump();
                    if !failure.is_empty() {
                        return Err(failure);
                    }
                }
                let mut ns = names(r, a);
                if a["include_watch"]
                    .as_bool()
                    .unwrap_or_else(|| a["names"].as_array().is_none_or(Vec::is_empty))
                {
                    for w in ctx["targets"].as_array().into_iter().flatten() {
                        if let Some(name) = w["name"].as_str().filter(|_| w["is_struct"] != true) {
                            if !ns.iter().any(|n| n == name) {
                                ns.push(name.into())
                            }
                        }
                    }
                }
                let mut out = json!({"ok":true,"values":{},"errors":{},"ts":self.start.elapsed().as_secs_f64()});
                for n in &ns {
                    let row = ctx["targets"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|w| w["name"] == *n)
                        .unwrap_or(&Value::Null);
                    let count = row["count"].as_u64().unwrap_or(1).clamp(1, 4096);
                    let first = if count > 1 {
                        format!("{n}[0]")
                    } else {
                        n.clone()
                    };
                    if let Some((ts, ys)) = r
                        .ai_samples(&first, f64::INFINITY)
                        .filter(|p| !p.1.is_empty())
                    {
                        let vals: Vec<_> = if count == 1 {
                            vec![*ys.last().unwrap()]
                        } else {
                            (0..count)
                                .filter_map(|i| latest(r, &format!("{n}[{i}]")))
                                .collect()
                        };
                        out["values"][n] = json!({"values":vals,"value":vals.first(),"formatted":mcp::live::display::format(row,&vals),"dtype":row["dtype"],"addr":row["addr"],"last_t":ts.last(),"samples":ys.len(),"source":"recording"});
                    } else {
                        out["errors"][n] = json!("no samples")
                    }
                }
                if let Some(port) = r.ai_port().filter(|_| a["fresh"] != false) {
                    std::thread::spawn(move || queue.finish(id, io::fresh(&ctx, &port, &ns, out)));
                    return Ok(());
                }
                out
            }
            "ld_analyze_wave" => {
                let window = a["window_s"].as_f64().unwrap_or(5.).max(0.05);
                let k = a["fft_top_k"].as_u64().unwrap_or(5).min(20) as usize;
                let points = a["points"].as_u64().unwrap_or(0).min(256) as usize;
                let mut rows = vec![];
                let mut missing = vec![];
                for n in names(r, a) {
                    if let Some((ts, ys)) = r.ai_samples(&n, window) {
                        let scale = mcp::live::display::scale(&ctx["formats"][&n]);
                        rows.push((
                            n,
                            ts.iter()
                                .copied()
                                .zip(ys.iter().map(|v| v * scale))
                                .filter(|p| p.1.is_finite())
                                .collect::<Vec<_>>(),
                        ));
                    } else {
                        missing.push(n)
                    }
                }
                std::thread::spawn(move || {
                    let mut planner = rustfft::FftPlanner::new();
                    let channels: Vec<_> = rows
                        .iter()
                        .map(|(n, s)| mcp::live::wave::summary(n, s, k, points, &mut planner))
                        .collect();
                    queue.finish(
                        id,
                        json!({"ok":true,"window_s":window,"channels":channels,"missing":missing}),
                    )
                });
                return Ok(());
            }
            "ld_search_symbols" | "ld_get_code_location" | "ld_read_svd" | "ld_diagnose_fault" => {
                let port = r.ai_port();
                std::thread::spawn(move || {
                    queue.finish(id, io::inspect(&req.command, &ctx, &req.args, port))
                });
                return Ok(());
            }
            _ => return Err("unknown command".into()),
        };
        queue.finish(id, value);
        Ok(())
    }
}

pub fn gui_bridge_interval() -> i32 {
    RT.with_borrow(|rt| {
        if rt.hub.injectors.values().any(|i| i.worker.is_none()) {
            1
        } else if rt.stop.is_some() || rt.control_busy {
            4
        } else {
            50
        }
    })
}

pub fn gui_bridge_poll(r: &mut Recording) -> String {
    RT.with_borrow_mut(|rt| {
        if let Some(id) = rt.dispatcher.take_emergency() {
            rt.calls += 1;
            rt.log("ld_emergency_stop");
            let out = rt.stop_all(r);
            // Acknowledge only after the worker has attempted every safety write.
            // Qt never waits on USB, and the initial cancellation already ran on HTTP ingress.
            let queue = rt.dispatcher.clone();
            let reply = out.clone();
            if !r
                .ai_port()
                .is_some_and(|port| port.clear_injectors(move || queue.finish(id, reply)))
            {
                rt.dispatcher.finish(id, out);
            }
        }
        rt.tick(r);
        if let Some(event) = rt.events.pop_front() {
            return json!({"event":event}).to_string();
        }
        if let Some(event) = rt.dispatcher.take_log() {
            return json!({"event":event}).to_string();
        }
        if let Some(req) = rt.dispatcher.take() {
            rt.calls += 1;
            rt.log(format!("#{} {}", rt.calls, req.command));
            let s = json!({"command":req.command,"args":req.args}).to_string();
            rt.current = Some(req);
            return s;
        }
        String::new()
    })
}
pub fn gui_bridge_reply(r: &mut Recording, context: &str) {
    RT.with_borrow_mut(|rt| {
        if let Some(req) = rt.current.take() {
            let id = req.id;
            let ctx =
                serde_json::from_str(context).unwrap_or_else(|_| error("invalid UI response"));
            if let Err(e) = rt.execute(r, req, ctx) {
                rt.log(format!("失败 · {e}"));
                rt.dispatcher.finish(id, error(e))
            }
        }
    })
}
pub fn gui_bridge_start(r: &mut Recording, port: u16, allow_write: bool) -> String {
    if RT.with_borrow(|rt| rt.stop.is_some()) {
        gui_bridge_stop(r);
    }
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => return error(e).to_string(),
    };
    if let Err(e) = listener.set_nonblocking(true) {
        return error(e).to_string();
    }
    RT.with_borrow_mut(|rt| {
        rt.port = listener.local_addr().unwrap().port();
        rt.allow = allow_write;
        rt.dispatcher = Default::default();
        let flag = Arc::new(AtomicBool::new(false));
        rt.stop = Some(flag.clone());
        listen(listener, rt.dispatcher.clone(), flag);
        rt.log(format!("AI 网桥已启动 · 127.0.0.1:{}", rt.port));
        rt.status().to_string()
    })
}
pub fn gui_bridge_stop(r: &mut Recording) -> String {
    RT.with_borrow_mut(|rt| {
        if let Some(flag) = rt.stop.take() {
            flag.store(true, Ordering::Release)
        }
        rt.dispatcher.close();
        rt.current = None;
        rt.stop_all(r);
        rt.log("AI 网桥已停止");
        rt.status().to_string()
    })
}
pub fn gui_bridge_set_write(r: &mut Recording, allow: bool) -> String {
    RT.with_borrow_mut(|rt| {
        if !allow {
            rt.stop_all(r);
        } else {
            rt.log("写入已解锁");
            rt.allow = true;
        }
        rt.status().to_string()
    })
}
pub fn gui_bridge_status() -> String {
    RT.with_borrow(|rt| rt.status().to_string())
}
pub fn gui_bridge_emergency_stop(r: &mut Recording) -> String {
    RT.with_borrow_mut(|rt| {
        rt.stop_all(r);
        rt.status().to_string()
    })
}
pub fn gui_bridge_inject_shadow(r: &mut Recording) -> String {
    RT.with_borrow_mut(|rt| {
        let a = json!({"id":"demo_sine","kind":"sine","virtual_name":"ai.demo_sine.ref","params":{"freq":1.5}});
        if let Err(e) = rt.bind(r, &a, &Value::Null, false, None) { return error(e).to_string(); }
        rt.log("已插入影子波形 · ai.demo_sine.ref");
        rt.tick(r);
        rt.status().to_string()
    })
}

#[cfg(test)]
pub(super) fn test_dispatcher() -> Arc<Dispatcher> {
    RT.with_borrow(|rt| rt.dispatcher.clone())
}

pub fn gui_bridge_experiment(r: &mut Recording, request: &str) -> String {
    let mut run = || -> Result<Value, String> {
        let q: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
        let mut a = super::experiment::plan(&q)?;
        if q["preview"] == true {
            a["mode"] = json!("signal");
            let count = (a["duration_s"].as_f64().unwrap() * a["rate_hz"].as_f64().unwrap()).ceil() as usize;
            let mut points = vec![];
            for i in (0..count).step_by(count.div_ceil(1500)) {
                let t = i as f64 / a["rate_hz"].as_f64().unwrap();
                a["t"] = json!(t);
                let value = ai_engine::eval_shadow(&a);
                if value["ok"] != true { return Err("信号计算失败".into()); }
                points.push(json!([t, value["output"][0]]));
            }
            return Ok(json!({"ok":true,"points":points}));
        }
        RT.with_borrow_mut(|rt| {
            if rt.stop.is_none() || r.paused() { return Err("请开启 AI 网桥并恢复采集".into()); }
            if rt.hub.injectors.contains_key("identify_excitation") { return Err("已有实验运行中".into()); }
            if a["mode"] == "write" {
                let target = a["target"].as_str().unwrap();
                if !rt.allow || !r.is_hardware() || r.probe_index(target).is_none() || r.ai_channel(target)
                    || !rt.hub.injectors.is_empty() || !rt.hub.policies.is_empty() {
                    return Err("请检查真机连接、写入解锁、在观目标及其他注入任务".into());
                }
                let address = Target::resolve(&q["context"], target)?;
                for key in ["min","max","safe_value"] { address.encode(&a[key])?; }
            }
            rt.bind(r, &a, &q["context"], false, None)
        })
    };
    run().unwrap_or_else(error).to_string()
}
