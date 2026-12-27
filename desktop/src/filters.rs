//! Fixed-rate cascades shared by live formulas, replay and coefficient export.
use rustfft::{num_complex::Complex64 as C, FftPlanner};
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};
const TYPES: [&str; 9] = [
    "low1", "low2", "high", "band", "notch", "butter", "mean", "median", "ema",
];
#[derive(Clone)]
pub(crate) struct Stage {
    id: usize,
    n: usize,
    gain: f64,
    sos: Vec<[f64; 5]>,
    state: Vec<[f64; 2]>,
    history: Vec<f64>,
}
impl Stage {
    pub fn new(id: usize, fs: f64, fc: f64, q: f64, gain: f64, n: usize) -> Result<Self, String> {
        if id >= TYPES.len()
            || !(fs > 0.
                && fc > 0.
                && fc < fs / 2.
                && q > 0.
                && q <= 500.
                && gain > 0.
                && gain <= 100.)
            || !(1..=127).contains(&n)
        {
            return Err("滤波频率须低于奈奎斯特频率，Q ≤ 500，增益 ≤ 100，长度 1–127".into());
        }
        if id == 5 && !matches!(n, 2 | 4 | 6 | 8) {
            return Err("Butterworth 阶数须为 2、4、6 或 8".into());
        }
        let w = TAU * fc / fs;
        let mut sos = Vec::new();
        for i in 0..if id == 5 { n / 2 } else { 1 } {
            let quality = if id == 5 {
                0.5 / (((2 * i + 1) as f64) * PI / (2. * n as f64)).cos()
            } else {
                q
            };
            let c = w.cos();
            let a = w.sin() / (2. * quality);
            let k = (w / 2.).tan();
            let mut row = match id {
                0 => [k, k, 0., k - 1., 0.],
                1 | 5 => [(1. - c) / 2., 1. - c, (1. - c) / 2., -2. * c, 1. - a],
                2 => [(1. + c) / 2., -1. - c, (1. + c) / 2., -2. * c, 1. - a],
                3 => [a, 0., -a, -2. * c, 1. - a],
                4 => [1., -2. * c, 1., -2. * c, 1. - a],
                8 => [1. - (-w).exp(), 0., 0., -(-w).exp(), 0.],
                _ => break,
            };
            let scale = match id {
                0 => 1. + k,
                8 => 1.,
                _ => 1. + a,
            };
            for v in &mut row {
                *v /= scale
            }
            if i == 0 {
                for v in &mut row[..3] {
                    *v *= gain
                }
            }
            if row[4].abs() >= 1. || 1. + row[4] <= row[3].abs() {
                return Err("滤波系数精度不足".into());
            }
            sos.push(row);
        }
        Ok(Self {
            id,
            n,
            gain,
            state: vec![[0.; 2]; sos.len()],
            sos,
            history: Vec::with_capacity(n),
        })
    }
    pub fn reset(&mut self) {
        self.state.fill([0.; 2]);
        self.history.clear()
    }
    pub fn step(&mut self, mut x: f64) -> f64 {
        if self.sos.is_empty() {
            if self.history.len() == self.n {
                self.history.remove(0);
            }
            self.history.push(x);
            if self.id == 6 {
                return self.gain * self.history.iter().sum::<f64>() / self.history.len() as f64;
            }
            let mut tmp = [0.; 127];
            let len = self.history.len();
            tmp[..len].copy_from_slice(&self.history);
            return self.gain * *tmp[..len].select_nth_unstable_by(len / 2, f64::total_cmp).1;
        }
        for (&[b0, b1, b2, a1, a2], s) in self.sos.iter().zip(&mut self.state) {
            let y = b0 * x + s[0];
            s[0] = b1 * x - a1 * y + s[1];
            s[1] = b2 * x - a2 * y;
            x = y;
        }
        x
    }
    fn transfer(&self, z: C) -> C {
        if self.id == 6 {
            return (0..self.n).map(|i| z.powu(i as u32)).sum::<C>() * self.gain / self.n as f64;
        }
        self.sos.iter().fold(C::new(1., 0.), |h, &[b, c, d, e, f]| {
            h * (b + c * z + d * z * z) / (1. + e * z + f * z * z)
        })
    }
}
fn spectrum(x: &[f64], n: usize) -> Vec<f64> {
    let mut v: Vec<_> = x[x.len() - n..]
        .iter()
        .enumerate()
        .map(|(i, &x)| C::new(x * (1. - (TAU * i as f64 / n as f64).cos()), 0.))
        .collect();
    FftPlanner::new().plan_fft_forward(n).process(&mut v);
    v[..n / 2].iter().map(|z| z.norm() / n as f64).collect()
}
pub fn preview(x: &[f64], fs: f64, q: &Value) -> Result<Value, String> {
    let configs = q["stages"].as_array().ok_or("需要滤波级")?;
    let mut stages = Vec::new();
    let mut expr = "A".to_owned();
    for s in configs.iter().filter(|s| s["enabled"] != false) {
        let id = TYPES
            .iter()
            .position(|k| s["type"] == *k)
            .ok_or("未知滤波器")?;
        let fc = if matches!(id, 6 | 7) {
            fs / 4.
        } else {
            s["fc"].as_f64().ok_or("请填写频率")?
        };
        let quality = s["q"].as_f64().unwrap_or(if id == 4 {
            5.
        } else {
            std::f64::consts::FRAC_1_SQRT_2
        });
        let gain = s["gain"].as_f64().unwrap_or(1.);
        if !s["n"].is_null() && s["n"].as_u64().is_none() {
            return Err("阶数和长度必须为正整数".into());
        }
        let n = s["n"].as_u64().unwrap_or(if id == 5 { 4 } else { 5 }) as usize;
        stages.push(Stage::new(id, fs, fc, quality, gain, n)?);
        expr = format!("dsp({expr},{id},{fs},{fc},{quality},{gain},{n})");
    }
    if stages.is_empty() || stages.len() > 12 {
        return Err("请启用 1–12 级滤波器".into());
    }
    let y: Vec<_> = x
        .iter()
        .map(|&v| stages.iter_mut().fold(v, |a, s| s.step(a)))
        .collect();
    if y.iter().any(|v| !v.is_finite()) {
        return Err("滤波结果溢出".into());
    }
    let n = (q["nfft"].as_u64().unwrap_or(4096) as usize).min(1 << (x.len().ilog2()));
    let a = spectrum(x, n);
    let b = spectrum(&y, n);
    let db = |v: f64| 20. * v.max(1e-12).log10();
    let mut fft = vec![];
    for (i, chunk) in a.chunks(a.len().div_ceil(2048)).enumerate() {
        let j = i * a.len().div_ceil(2048)
            + chunk
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0;
        fft.push([fs * j as f64 / n as f64, db(a[j]), db(b[j])])
    }
    let mut theory = vec![];
    if !stages.iter().any(|s| s.id == 7) {
        let mut phase = 0.;
        for i in 1..=2048 {
            let z = C::from_polar(1., -PI * i as f64 / 2048.);
            let h = stages.iter().map(|s| s.transfer(z)).product::<C>();
            let dp = (h.arg() - phase + PI).rem_euclid(TAU) - PI;
            phase += dp;
            theory.push([
                fs * i as f64 / 4096.,
                db(h.norm()),
                phase.to_degrees(),
                -dp * 2048. * 1000. / (PI * fs),
            ])
        }
    }
    let stats = |v: &[f64]| {
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        (
            (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt(),
            v.iter().map(|x| x.abs()).fold(0., f64::max),
        )
    };
    let (rx, px) = stats(x);
    let (ry, py) = stats(&y);
    let band = |v: &[f64]| {
        v.iter()
            .enumerate()
            .filter(|(i, _)| {
                let f = *i as f64 * fs / n as f64;
                f >= q["fmin"].as_f64().unwrap_or(0.) && f <= q["fmax"].as_f64().unwrap_or(fs / 2.)
            })
            .map(|(_, v)| v * v)
            .sum::<f64>()
            .sqrt()
    };
    let points: Vec<_> = (0..x.len())
        .step_by(x.len().div_ceil(4000))
        .map(|i| [i as f64 / fs, x[i], y[i]])
        .collect();
    let mut out = json!({"points":points,"fft":fft,"theory":theory,"expr":expr,"metrics":{"rmsBefore":rx,"rmsAfter":ry,"reductionPct":(rx>0.).then(||100.*(1.-ry/rx)),"peakBefore":px,"peakAfter":py,"attenuationDb":(band(&a)>0.).then(||db(band(&a))-db(band(&b)))}});
    if q["export"] == true {
        let len = x.len().min(128);
        out["files"] = exports(&stages);
        out["files"]["design.json"] =
            json!({"fs":fs,"stages":configs,"input":x[..len],"expected":y[..len]})
                .to_string()
                .into();
    }
    Ok(out)
}

fn exports(stages: &[Stage]) -> Value {
    let mut body = String::new();
    let mut py = String::new();
    let mut cmsis = Vec::new();
    let mut j = 0;
    for s in stages {
        if s.sos.is_empty() {
            let n = s.n;
            let g = s.gain;
            body+=&format!("  {{ double *v=s->v[{j}]; int m=s->len[{j}]; if(m=={n}) {{for(int k=1;k<m;k++) v[k-1]=v[k]; m--;}} v[m++]=x; s->len[{j}]=m; ");
            py += &format!("    a=v[{j}]; a.append(x); del a[:-{n}]\n");
            if s.id == 6 {
                body += &format!("x=0; for(int k=0;k<m;k++) x+=v[k]; x*={g:.17e}/m; }}\n");
                py += &format!("    x=sum(a)*{g}/len(a)\n");
            } else {
                body+=&format!("double a[{n}]; for(int i=0;i<m;i++){{int k=i; while(k && a[k-1]>v[i]){{a[k]=a[k-1];k--;}} a[k]=v[i];}} x=a[m/2]*{g:.17e}; }}\n");
                py += &format!("    x=sorted(a)[len(a)//2]*{g}\n");
            }
            j += 1;
        }
        for &[b, c, d, e, f] in &s.sos {
            cmsis.extend([b, c, d, -e, -f]);
            body+=&format!("  {{double *a=s->v[{j}]; double y={b:.17e}*x+a[0]; a[0]={c:.17e}*x-({e:.17e})*y+a[1]; a[1]={d:.17e}*x-({f:.17e})*y; x=y;}}\n");
            py += &format!(
                "    a=v[{j}]; y={b}*x+a[0]; a[0]={c}*x-({e})*y+a[1]; a[1]={d}*x-({f})*y; x=y\n"
            );
            j += 1;
        }
    }
    let width = stages
        .iter()
        .filter(|s| s.sos.is_empty())
        .map(|s| s.n)
        .max()
        .unwrap_or(2)
        .max(2);
    let header=format!("#pragma once\n#include <string.h>\ntypedef struct {{double v[{j}][{width}]; int len[{j}];}} Filter;\nstatic inline void Filter_Init(Filter *s){{memset(s,0,sizeof(*s));}}\nstatic inline double Filter_Update(Filter *s,double x){{\n{body}  return x;\n}}\n");
    let init = stages
        .iter()
        .flat_map(|s| {
            if s.sos.is_empty() {
                vec!["[]"]
            } else {
                vec!["[0.,0.]"; s.sos.len()]
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let mut out = json!({"filter.h":header,"filter.c":"#include \"filter.h\"\n",
        "filter.hpp":format!("{header}class Cascade {{Filter s{{}}; public: double update(double x){{return Filter_Update(&s,x);}} }};\n"),
        "filter.py":format!("v=[{init}]\ndef update(x):\n{py}    return x\n")});
    if stages.iter().all(|s| !s.sos.is_empty()) {
        out["cmsis.h"]=format!("// arm_biquad_cascade_df2T_f32, b0 b1 b2 -a1 -a2\nstatic const float coeffs[] = {{{}}};\n",cmsis.iter().map(|v|format!("{v:.9e}f")).collect::<Vec<_>>().join(", ")).into();
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notch_and_nyquist() {
        let mut s = Stage::new(4, 1000., 100., 6., 1., 5).unwrap();
        for i in 0..1000 {
            let v = s.step((TAU * i as f64 / 10.).sin());
            if i > 900 {
                assert!(v.abs() < 1e-8)
            }
        }
        assert!(Stage::new(2, 1000., 500., 1., 1., 5).is_err());
    }
}
