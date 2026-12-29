use super::Expr;
use std::collections::VecDeque;

pub(super) struct Signal {
    filter: Option<crate::filters::Stage>,
    kind: String,
    param: f64,
    last: Option<f64>,
    result: f64,
    window: VecDeque<(f64, f64)>,
    lo: VecDeque<(f64, f64)>,
    hi: VecDeque<(f64, f64)>,
    invalid_until: f64,
    sum: f64,
    square: f64,
    mean: f64,
    m2: f64,
}
impl Signal {
    pub fn new(kind: &str, args: &[Expr]) -> Result<Self, String> {
        let filter = if kind == "dsp" {
            let [_, Expr::Number(id), Expr::Number(fs), Expr::Number(fc), Expr::Number(q), Expr::Number(gain), Expr::Number(n)] =
                args
            else {
                return Err("滤波参数须为常数".into());
            };
            Some(crate::filters::Stage::new(
                *id as usize,
                *fs,
                *fc,
                *q,
                *gain,
                *n as usize,
            )?)
        } else {
            None
        };
        let param = match (kind, args) {
            ("dsp", _) => 0.,
            ("rad" | "deg" | "wrap180" | "wrap360" | "unwrap" | "diff" | "integral", [_]) => 0.,
            (
                "lowpass" | "highpass" | "mean" | "rms" | "std" | "peak_to_peak" | "delay",
                [_, Expr::Number(n)],
            ) if *n > 0. => *n,
            _ => return Err(format!("{kind} 参数不正确，频率或时长须为正数常量")),
        };
        Ok(Self {
            filter,
            kind: kind.into(),
            param,
            last: None,
            result: 0.,
            window: VecDeque::new(),
            lo: VecDeque::new(),
            hi: VecDeque::new(),
            invalid_until: f64::NEG_INFINITY,
            sum: 0.,
            square: 0.,
            mean: 0.,
            m2: 0.,
        })
    }
    pub fn step(&mut self, t: f64, dt: f64, x: f64) -> f64 {
        if dt <= 0. || !x.is_finite() {
            if let Some(f) = &mut self.filter {
                f.reset();
            }
            self.last = None;
            self.result = 0.;
            self.window.clear();
            self.lo.clear();
            self.hi.clear();
            self.invalid_until = f64::NEG_INFINITY;
            self.sum = 0.;
            self.square = 0.;
            self.mean = 0.;
            self.m2 = 0.;
            if !x.is_finite() {
                return f64::NAN;
            }
        }
        if let Some(f) = &mut self.filter {
            return f.step(x);
        }
        let prev = self.last.replace(x);
        let delta = |v: f64| (v + 180.).rem_euclid(360.) - 180.;
        self.result = match self.kind.as_str() {
            "deg" => x.to_degrees(),
            "rad" => x.to_radians(),
            "wrap180" => delta(x),
            "wrap360" => x.rem_euclid(360.),
            "unwrap" => prev.map_or(x, |p| self.result + delta(x - p)),
            "diff" => prev.map_or(f64::NAN, |p| (x - p) / dt),
            "integral" => prev.map_or(0., |p| self.result + dt * (p + x) / 2.),
            "lowpass" | "highpass" => {
                let a = (-std::f64::consts::TAU * self.param * dt).exp();
                if self.kind == "lowpass" {
                    prev.map_or(x, |_| x + a * (self.result - x))
                } else {
                    prev.map_or(0., |p| a * (self.result + x - p))
                }
            }
            _ => self.windowed(t, x),
        };
        if t <= self.invalid_until {
            f64::NAN
        } else {
            self.result
        }
    }
    fn windowed(&mut self, t: f64, x: f64) -> f64 {
        let cutoff = t - self.param;
        let delay = self.kind == "delay";
        let peaks = self.kind == "peak_to_peak";
        let index = usize::from(delay);
        while self
            .window
            .get(index)
            .is_some_and(|&(time, _)| time <= cutoff)
        {
            let (time, v) = self.window.pop_front().unwrap();
            if self.kind == "std" {
                // Reverse Welford on eviction. A singleton has exactly zero variance.
                match self.window.len() {
                    0 => (self.mean, self.m2) = (0., 0.),
                    1 => (self.mean, self.m2) = (self.window[0].1, 0.),
                    n => {
                        let delta = v - self.mean;
                        self.mean -= delta / n as f64;
                        let prior = self.m2;
                        self.m2 -= delta * (v - self.mean);
                        if self.m2 < prior * 1e-10 {
                            // Removing an outlier can erase all significant digits.
                            let origin = self.window[0].1;
                            self.mean = origin + self.window.iter().map(|p| p.1 - origin).sum::<f64>() / n as f64;
                            self.m2 = self.window.iter().map(|p| (p.1 - self.mean).powi(2)).sum();
                        }
                    }
                }
            } else if self.kind == "mean" {
                self.sum -= v;
            } else if !delay && !peaks {
                self.square -= v * v;
            }
            for q in [&mut self.lo, &mut self.hi] {
                if q.front().is_some_and(|p| p.0 == time) {
                    q.pop_front();
                }
            }
        }
        // Never manufacture a shorter moving window at excessive input rates.
        if self.window.len() >= 65536 {
            self.invalid_until = t + self.param;
            return f64::NAN;
        }
        self.window.push_back((t, x));
        if delay {
            return self
                .window
                .front()
                .filter(|p| p.0 <= cutoff)
                .map_or(f64::NAN, |p| p.1);
        }
        if peaks {
            while self.lo.back().is_some_and(|p| p.1 >= x) {
                self.lo.pop_back();
            }
            while self.hi.back().is_some_and(|p| p.1 <= x) {
                self.hi.pop_back();
            }
            self.lo.push_back((t, x));
            self.hi.push_back((t, x));
            return self.hi[0].1 - self.lo[0].1;
        }
        let n = self.window.len() as f64;
        if self.kind == "std" {
            let delta = x - self.mean;
            self.mean += delta / n;
            self.m2 += delta * (x - self.mean);
            return (self.m2 / n).sqrt();
        }
        if self.kind == "mean" {
            self.sum += x;
            self.sum / n
        } else {
            self.square += x * x;
            (self.square / n).max(0.).sqrt()
        }
    }
}
