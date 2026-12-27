use super::{Formula, Value};

pub(super) struct Trigger {
    mode: String,
    kind: String,
    source: usize,
    expression: Option<Formula>,
    level: f64,
    low: f64,
    hyst: f64,
    dwell: f64,
    post: f64,
    holdoff: f64,
    last: Option<f64>,   // previous sample, also used for the slope trigger
    state: Option<bool>, // Schmitt state, unknown on a discontinuity
    candidate: Option<(f64, bool)>,
    confirmed: Option<f64>,
    ready_at: f64,
    waiting: Option<f64>,
    pub force: bool,
    pub status: &'static str,
}
impl Trigger {
    pub fn new(tr: &Value, names: &[String]) -> Result<Option<Self>, String> {
        let mode = tr["mode"].as_str().unwrap_or("free");
        if mode == "free" {
            return Ok(None);
        }
        let kind = tr["kind"].as_str().unwrap_or("rise");
        if !matches!(mode, "single" | "normal" | "auto")
            || !matches!(
                kind,
                "rise"
                    | "fall"
                    | "either"
                    | "enter"
                    | "exit"
                    | "above"
                    | "below"
                    | "rate"
                    | "expr"
                    | "invalid"
            )
        {
            return Err("无效触发模式或条件".into());
        }
        let (source, expression) = if kind == "expr" {
            (0, Some(Formula::new(tr, names)?))
        } else {
            (
                names
                    .iter()
                    .position(|n| Some(n.as_str()) == tr["source"].as_str())
                    .ok_or("请选择有效的触发源")?,
                None,
            )
        };
        let num = |key: &str, default: f64| tr[key].as_f64().unwrap_or(default);
        let (level, low, hyst, dwell, post, holdoff) = (
            num("level", 5.),
            num("low", -5.),
            num("hysteresis", 0.),
            num("dwell", 0.),
            num("post", 1.5),
            num("holdoff", 0.1),
        );
        if hyst < 0. || dwell < 0. || holdoff < 0. || post < 0. || kind == "rate" && level < 0. {
            return Err("时间、迟滞和绝对斜率阈值不能为负".into());
        }
        if matches!(kind, "enter" | "exit") && low >= level {
            return Err("窗口下限须低于上限".into());
        }
        Ok(Some(Self {
            mode: mode.into(),
            kind: kind.into(),
            source,
            expression,
            level,
            low,
            hyst,
            dwell,
            post,
            holdoff,
            last: None,
            state: None,
            candidate: None,
            confirmed: None,
            ready_at: f64::NEG_INFINITY,
            waiting: None,
            force: false,
            status: "armed",
        }))
    }
    fn observe(&mut self, v: f64, t: f64) {
        if !v.is_finite() {
            self.state = None;
            self.candidate = None;
            return;
        }
        let old = self.state;
        let inside = old == Some(true);
        let h = if inside { self.hyst } else { 0. };
        let value = match self.kind.as_str() {
            "expr" | "invalid" => v != 0.,
            "enter" | "exit" => v >= self.low - h && v <= self.level + h,
            "fall" | "below" => v <= self.level + h,
            "either" if !inside => v >= self.level + self.hyst,
            _ => v >= self.level - h,
        };
        self.state = Some(value);
        if self.candidate.is_some_and(|(_, target)| value != target) {
            self.candidate = None
        }
        let start = match self.kind.as_str() {
            "exit" => old == Some(true) && !value,
            "either" => old.is_some_and(|o| o != value),
            "above" | "below" | "expr" | "rate" | "invalid" => value && !inside,
            _ => value && old == Some(false),
        };
        if start && t >= self.ready_at && self.confirmed.is_none() {
            self.candidate = Some((t, value))
        }
    }
    pub fn step(&mut self, t: f64, dt: f64, frame: &[f64]) -> Option<f64> {
        if self.status == "held" {
            return None;
        }
        if dt <= 0. {
            self.last = None;
            self.state = None;
            self.candidate = None;
            self.confirmed = None;
            self.waiting = None;
            self.status = "armed";
            self.ready_at = f64::NEG_INFINITY;
        }
        let v = if let Some(f) = &mut self.expression {
            f.step(t, dt, frame)
        } else {
            let x = frame[self.source];
            let prev = self.last.replace(x);
            if self.kind == "invalid" {
                f64::from(!x.is_finite())
            } else if self.kind == "rate" {
                prev.map_or(f64::NAN, |p| ((x - p) / dt).abs())
            } else {
                x
            }
        };
        self.observe(v, t);
        let since = *self.waiting.get_or_insert(t);
        if self.force {
            self.force = false;
            self.confirmed = Some(t);
            self.candidate = None;
        } else if let Some((at, _)) = self.candidate {
            if t + 1e-12 >= at + self.dwell {
                self.confirmed = Some(at);
                self.candidate = None
            }
        }
        if let Some(at) = self.confirmed {
            self.status = "post";
            if t + 1e-12 >= at + self.post {
                self.confirmed = None;
                self.status = if self.mode == "single" {
                    "held"
                } else {
                    "armed"
                };
                self.ready_at = t + self.holdoff;
                self.waiting = Some(t);
                return Some(at);
            }
        } else if self.mode == "auto" && t >= since + 1. {
            self.status = "auto"
        }
        None
    }
}
