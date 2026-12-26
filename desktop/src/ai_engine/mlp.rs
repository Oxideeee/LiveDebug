use serde_json::Value;
use std::{
    fs::File,
    io::{Cursor, Read},
    path::PathBuf,
};
use zip::ZipArchive;

const LIMIT: u64 = 64 * 1024 * 1024;
const MAX_ELEMENTS: usize = 8 * 1024 * 1024;

pub(super) struct Layer {
    weights: Vec<f64>,
    cols: usize,
    bias: Vec<f64>,
    act: String,
}
impl Layer {
    fn new(
        weights: Vec<f64>,
        rows: usize,
        cols: usize,
        bias: Option<Vec<f64>>,
        act: &str,
    ) -> Result<Self, String> {
        if rows == 0
            || cols == 0
            || rows.checked_mul(cols) != Some(weights.len())
            || bias.as_ref().is_some_and(|b| b.len() != rows)
        {
            return Err("MLP W/b dimension mismatch".into());
        }
        let act = act.trim().to_ascii_lowercase();
        activate(0., &act)?;
        Ok(Self {
            weights,
            cols,
            bias: bias.unwrap_or_else(|| vec![0.; rows]),
            act,
        })
    }
}
fn activate(x: f64, act: &str) -> Result<f64, String> {
    if !x.is_finite() {
        return Err("non-finite MLP value".into());
    }
    Ok(match act {
        "" | "none" | "identity" | "linear" => x,
        "relu" => x.max(0.),
        "tanh" => x.tanh(),
        "sigmoid" => 1. / (1. + (-x.clamp(-60., 60.)).exp()),
        "gelu" => {
            0.5 * x
                * (1. + ((2. / std::f64::consts::PI).sqrt() * (x + 0.044715 * x.powi(3))).tanh())
        }
        _ => return Err("unsupported MLP activation".into()),
    })
}
pub(super) fn eval(layers: &[Layer], input: &[f64]) -> Result<Vec<f64>, String> {
    let mut h = input.to_vec();
    for layer in layers {
        // zip truncates excess inputs and omits zero-padded terms.
        h = layer
            .weights
            .chunks_exact(layer.cols)
            .zip(&layer.bias)
            .map(|(row, b)| {
                activate(
                    row.iter().zip(&h).map(|(w, x)| w * x).sum::<f64>() + b,
                    &layer.act,
                )
            })
            .collect::<Result<_, _>>()?;
    }
    Ok(h)
}
fn json_layers(raw: &Value) -> Result<Vec<Layer>, String> {
    let layers = raw
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 1024)
        .ok_or("expected nonempty MLP layers or model_path")?;
    let number = |v: &Value| {
        v.as_f64()
            .filter(|v| v.is_finite())
            .ok_or("invalid MLP number")
    };
    layers
        .iter()
        .map(|l| {
            let rows = l["W"]
                .as_array()
                .or_else(|| l["w"].as_array())
                .ok_or("expected W matrix")?;
            let cols = rows
                .first()
                .and_then(Value::as_array)
                .ok_or("expected 2D W")?
                .len();
            let mut w = vec![];
            for row in rows {
                for v in row
                    .as_array()
                    .filter(|r| r.len() == cols)
                    .ok_or("ragged W matrix")?
                {
                    w.push(number(v)?)
                }
            }
            let b = l
                .get("b")
                .map(|b| {
                    let mut flat = vec![];
                    for v in b.as_array().ok_or("expected b array")? {
                        if let Some(row) = v.as_array() {
                            for n in row {
                                flat.push(number(n)?)
                            }
                        } else {
                            flat.push(number(v)?)
                        }
                    }
                    Ok::<_, &str>(flat)
                })
                .transpose()?;
            let act = l
                .get("act")
                .map(|a| a.as_str().ok_or("invalid activation"))
                .transpose()?
                .unwrap_or("linear");
            Layer::new(w, rows.len(), cols, b, act)
        })
        .collect()
}
pub(super) fn load(spec: &Value) -> Result<Vec<Layer>, String> {
    if !spec["layers"].is_null() {
        return json_layers(&spec["layers"]);
    }
    let name = spec["model_path"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("MLP requires layers or model_path")?;
    let path = if let Some(rest) = name.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME").ok_or("HOME unavailable")?).join(rest)
    } else {
        PathBuf::from(name)
    };
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "json" | "npz") {
        return Err("expected .json or .npz model".into());
    }
    let meta = path.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("model must be a regular file <=64 MiB".into());
    }
    let mut bytes = vec![];
    File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("model too large".into());
    }
    if ext == "npz" {
        return npz(bytes);
    }
    let obj: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    json_layers(obj.get("layers").unwrap_or(&obj))
}

struct Array {
    shape: Vec<usize>,
    fortran: bool,
    big: bool,
    kind: u8,
    width: usize,
    data: Vec<u8>,
}
fn quoted<'a>(s: &mut &'a str) -> Result<&'a str, String> {
    let q = s
        .chars()
        .next()
        .filter(|c| matches!(c, '\'' | '"'))
        .ok_or("expected quoted NPY field")?;
    let (v, rest) = s[1..].split_once(q).ok_or("unterminated NPY field")?;
    *s = rest.trim_start();
    Ok(v)
}
impl Array {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        if !bytes.starts_with(b"\x93NUMPY") || bytes.len() < 12 {
            return Err("invalid NPY magic or length".into());
        }
        let (offset, len) = match &bytes[6..8] {
            [1, 0] => (10, u16::from_le_bytes([bytes[8], bytes[9]]) as usize),
            [2 | 3, 0] => (
                12,
                u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
            ),
            _ => return Err("unsupported NPY version".into()),
        };
        if len > 65536 || len + offset > bytes.len() {
            return Err("invalid NPY header length".into());
        }
        let header = std::str::from_utf8(&bytes[offset..offset + len])
            .map_err(|_| "invalid NPY header")?
            .trim();
        let mut s = header
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .ok_or("invalid NPY dictionary")?
            .trim();
        let (mut descr, mut order, mut dims) = (None, None, None);
        while !s.is_empty() {
            let key = quoted(&mut s)?;
            s = s.strip_prefix(':').ok_or("missing NPY colon")?.trim_start();
            match key {
                "descr" if descr.is_none() => descr = Some(quoted(&mut s)?),
                "fortran_order" if order.is_none() => {
                    let (v, rest) = s.split_once(',').unwrap_or((s, ""));
                    order = Some(match v.trim() {
                        "True" => true,
                        "False" => false,
                        _ => return Err("invalid NPY order".into()),
                    });
                    s = rest.trim_start();
                    continue;
                }
                "shape" if dims.is_none() => {
                    let (v, rest) = s
                        .strip_prefix('(')
                        .and_then(|s| s.split_once(')'))
                        .ok_or("invalid NPY shape")?;
                    let mut shape = vec![];
                    for dim in v.trim().split_terminator(',') {
                        shape.push(
                            dim.trim()
                                .parse::<usize>()
                                .map_err(|_| "invalid NPY dimension")?,
                        );
                    }
                    dims = Some(shape);
                    s = rest.trim_start();
                }
                _ => return Err("unknown or duplicate NPY key".into()),
            }
            if !s.is_empty() {
                s = s.strip_prefix(',').ok_or("missing NPY comma")?.trim_start()
            }
        }
        let dtype = descr.ok_or("missing NPY dtype")?;
        if dtype.contains('O') {
            return Err("object/pickle dtype forbidden".into());
        }
        if !dtype.is_ascii() || dtype.len() < 3 {
            return Err("invalid NPY dtype".into());
        }
        let big = match dtype.as_bytes()[0] {
            b'>' => true,
            b'<' | b'|' => false,
            b'=' => cfg!(target_endian = "big"),
            _ => return Err("invalid NPY byte order".into()),
        };
        let kind = dtype.as_bytes()[1];
        let size = dtype[2..]
            .parse::<usize>()
            .map_err(|_| "invalid NPY item size")?;
        let width = match (kind, size) {
            (b'U', 1..=256) => size * 4,
            (b'S', 1..=1024) | (b'f', 4 | 8) | (b'i' | b'u', 1 | 2 | 4 | 8) => size,
            _ => return Err("unsupported NPY dtype".into()),
        };
        let shape = dims.ok_or("missing NPY shape")?;
        let data = &bytes[offset + len..];
        let count = shape
            .iter()
            .try_fold(1usize, |n, &d| n.checked_mul(d))
            .ok_or("NPY size overflow")?;
        if count == 0
            || count > MAX_ELEMENTS
            || count.checked_mul(width) != Some(data.len())
            || shape.len() > 2
        {
            return Err("NPY size or shape mismatch".into());
        }
        Ok(Self {
            shape,
            fortran: order.ok_or("missing NPY order")?,
            big,
            kind,
            width,
            data: data.to_vec(),
        })
    }
    fn uint(&self, b: &[u8]) -> u64 {
        let mut bytes = [0; 8];
        bytes[..b.len()].copy_from_slice(b);
        if self.big {
            bytes[..b.len()].reverse()
        }
        u64::from_le_bytes(bytes)
    }
    fn numbers(&self) -> Result<Vec<f64>, String> {
        if !matches!(self.kind, b'f' | b'i' | b'u') {
            return Err("expected numeric NPY array".into());
        }
        let mut out = vec![0.; self.data.len() / self.width];
        for (i, b) in self.data.chunks_exact(self.width).enumerate() {
            let n = self.uint(b);
            let v = match self.kind {
                b'f' if self.width == 4 => f32::from_bits(n as u32) as f64,
                b'f' => f64::from_bits(n),
                b'u' => n as f64,
                b'i' => {
                    let shift = 64 - 8 * self.width;
                    (((n << shift) as i64) >> shift) as f64
                }
                _ => unreachable!(),
            };
            if !v.is_finite() {
                return Err("non-finite MLP weight or bias".into());
            }
            let j = match self.shape.as_slice() {
                [r, c] if self.fortran => (i % r) * c + i / r,
                _ => i,
            };
            out[j] = v;
        }
        Ok(out)
    }
    fn activation(&self) -> Result<String, String> {
        if self.data.len() != self.width {
            return Err("expected scalar activation".into());
        }
        let s = match self.kind {
            b'U' => self
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| char::from_u32(self.uint(b) as u32).ok_or("invalid UTF-32"))
                .collect::<Result<String, _>>()?,
            b'S' => std::str::from_utf8(&self.data)
                .map_err(|_| "invalid UTF-8")?
                .to_owned(),
            _ => return Err("expected string activation".into()),
        };
        Ok(s.trim_end_matches('\0').to_owned())
    }
}
fn npz(bytes: Vec<u8>) -> Result<Vec<Layer>, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    if zip.len() > 3072 {
        return Err("too many NPZ entries".into());
    }
    let mut budget = LIMIT;
    let mut arrays = std::collections::HashMap::new();
    let mut elements = MAX_ELEMENTS;
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().to_owned();
        if file.size() > budget {
            return Err("NPZ exceeds 64 MiB".into());
        }
        let mut buf = vec![];
        file.take(budget + 1)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        budget = budget
            .checked_sub(buf.len() as u64)
            .ok_or("NPZ exceeds 64 MiB")?;
        if let Some(key) = name.strip_suffix(".npy") {
            let a = Array::parse(&buf)?;
            elements = elements
                .checked_sub(a.data.len() / a.width)
                .ok_or("too many model elements")?;
            arrays.insert(key.to_owned(), a);
        }
    }
    let mut layers = vec![];
    while let Some(w) = arrays.remove(&format!("W{}", layers.len())) {
        let i = layers.len();
        let &[r, c] = w.shape.as_slice() else {
            return Err("expected 2D W".into());
        };
        let b = arrays
            .remove(&format!("b{i}"))
            .map(|b| b.numbers())
            .transpose()?;
        let act = arrays
            .remove(&format!("act{i}"))
            .map(|a| a.activation())
            .transpose()?;
        let default = if arrays.contains_key(&format!("W{}", i + 1)) {
            "tanh"
        } else {
            "linear"
        };
        layers.push(Layer::new(
            w.numbers()?,
            r,
            c,
            b,
            act.as_deref().unwrap_or(default),
        )?);
    }
    if layers.is_empty() {
        return Err("NPZ missing W0.npy".into());
    }
    Ok(layers)
}
