use super::*;
use std::io::{BufRead, BufReader, Read, Write};
struct OpenOcdTclClient(BufReader<TcpStream>);
impl OpenOcdTclClient {
    fn eval_raw(&mut self, msg: &str) -> R<String> {
        self.0
            .get_mut()
            .write_all(format!("{msg}\x1a").as_bytes())
            .map_err(err)?;
        let mut buf = vec![];
        self.0
            .by_ref()
            .take(1024 * 1024)
            .read_until(26, &mut buf)
            .map_err(err)?;
        if buf.pop() != Some(26) {
            return Err("OpenOCD TCL 帧未结束".into());
        }
        Ok(std::str::from_utf8(&buf).map_err(err)?.trim().to_string())
    }
    fn eval(&mut self, cmd: &str) -> R<String> {
        let msg = format!(
            "if {{[catch {{{cmd}}} _ld_r]}} {{set _ld_out \"ERR:$_ld_r\"}} else {{set _ld_out \"OK:$_ld_r\"}}"
        );
        let s = self.eval_raw(&msg)?;
        if s.starts_with("ERR:") || s.starts_with("Error:") {
            return Err(s);
        }
        Ok(s.strip_prefix("OK:").unwrap_or(&s).trim().to_string())
    }
}
fn parse(text: &str, width: usize, len: usize, md: bool) -> R<Vec<u8>> {
    let mut out = vec![];
    for line in text.lines() {
        let line = if md {
            line.split_once(':').map_or(line, |(_, v)| v)
        } else {
            line
        };
        for v in line.split_whitespace() {
            let n = if md || v.starts_with("0x") {
                u32::from_str_radix(v.trim_start_matches("0x"), 16)
            } else {
                v.parse()
            }
            .map_err(err)?;
            out.extend_from_slice(&n.to_le_bytes()[..width])
        }
    }
    if out.len() != len {
        return Err(format!("OpenOCD 返回 {} 字节，预期 {len}", out.len()));
    }
    Ok(out)
}
fn width(a: u32, n: usize) -> usize {
    if (a as usize | n) & 3 == 0 {
        4
    } else if (a as usize | n) & 1 == 0 {
        2
    } else {
        1
    }
}
struct OpenOcdBackend {
    rpc: OpenOcdTclClient,
    _child: Option<launch::Managed>,
    halted: bool,
    prefix: String,
    cached_batch_key: Option<(String, Vec<(u32, usize)>)>,
}
pub(super) fn connect(s: TcpStream, child: Option<launch::Managed>) -> R<Driver> {
    let mut rpc = OpenOcdTclClient(BufReader::new(s));
    rpc.eval("version")?;
    // Target object commands are available even on builds without the
    // global read_memory command. Never interpolate arbitrary server text.
    let name = rpc.eval("target current").unwrap_or_default();
    let mut prefix = String::new();
    if !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && rpc
            .eval(&format!("{name} read_memory 0x{DHCSR:x} 32 1"))
            .and_then(|v| parse(&v, 4, 4, false))
            .is_ok()
    {
        prefix = format!("{name} ");
    }
    Ok(Box::new(OpenOcdBackend {
        rpc,
        prefix,
        _child: child,
        halted: false,
        cached_batch_key: None,
    }))
}
impl Drop for OpenOcdBackend {
    fn drop(&mut self) {
        if self.halted {
            let _ = self.resume();
        }
    }
}
impl Backend for OpenOcdBackend {
    fn batch(&mut self, blocks: &[ReadBlock]) -> R<Option<Vec<Vec<u8>>>> {
        if blocks.is_empty()
            || blocks.iter().any(|b| {
                !crate::watch::is_valid_pointer_addr(b.start) || width(b.start, b.len) != 4
            })
        {
            return Ok(None);
        }
        // Cache compiled Jim Tcl proc `_ld_p` when all blocks fit in one frame (matches Python).
        if blocks.len() <= 64 {
            let layout_key = (
                self.prefix.clone(),
                blocks.iter().map(|b| (b.start, b.len / 4)).collect(),
            );
            let joined = blocks
                .iter()
                .map(|b| {
                    format!(
                        "[{}read_memory 0x{:x} 32 {}]",
                        self.prefix,
                        b.start,
                        b.len / 4
                    )
                })
                .collect::<Vec<_>>()
                .join("|");
            let cached_res = (|| -> R<Option<Vec<Vec<u8>>>> {
                if self.cached_batch_key.as_ref() != Some(&layout_key) {
                    let proc_def = format!(
                        "proc _ld_p {{}} {{if {{[catch {{set _r \"{joined}\"}} _e]}} {{return \"ERR:$_e\"}}; return \"OK:$_r\"}}"
                    );
                    self.rpc.eval(&proc_def)?;
                    self.cached_batch_key = Some(layout_key);
                }
                let raw = self.rpc.eval_raw("_ld_p")?;
                if raw.starts_with("ERR:") || raw.starts_with("Error:") {
                    return Err(raw);
                }
                let body = raw.strip_prefix("OK:").unwrap_or(&raw).trim();
                let parts: Vec<_> = body.split('|').collect();
                if parts.len() != blocks.len() {
                    return Ok(None);
                }
                let mut data = Vec::with_capacity(blocks.len());
                for (part, b) in parts.into_iter().zip(blocks) {
                    data.push(parse(part, 4, b.len, false)?);
                }
                Ok(Some(data))
            })();
            match cached_res {
                Ok(Some(v)) => return Ok(Some(v)),
                Ok(None) => self.cached_batch_key = None,
                Err(e) if e.starts_with("ERR:") || e.starts_with("Error:") => {
                    self.cached_batch_key = None;
                }
                Err(e) => {
                    self.cached_batch_key = None;
                    return Err(e);
                }
            }
        }
        if blocks.len() < 2 {
            return Ok(None);
        }
        let mut data = vec![];
        for group in blocks.chunks(64) {
            let commands = group
                .iter()
                .map(|b| {
                    format!(
                        "[{}read_memory 0x{:x} 32 {}]",
                        self.prefix,
                        b.start,
                        b.len / 4
                    )
                })
                .collect::<Vec<_>>()
                .join("|");
            let reply = match self.rpc.eval(&format!("set _ld_batch \"{commands}\"")) {
                Ok(v) => v,
                Err(e) if e.starts_with("ERR:") => return Ok(None),
                Err(e) => return Err(e),
            };
            let parts: Vec<_> = reply.split('|').collect();
            if parts.len() != group.len() {
                return Ok(None);
            }
            for (part, b) in parts.into_iter().zip(group) {
                data.push(parse(part, 4, b.len, false)?)
            }
        }
        Ok(Some(data))
    }
    fn read(&mut self, mut a: u32, b: &mut [u8]) -> R<()> {
        for chunk in b.chunks_mut(1024) {
            let n = chunk.len();
            let w = width(a, n);
            let cmd = format!("{}read_memory 0x{a:x} {} {}", self.prefix, 8 * w, n / w);
            let data = match self.rpc.eval(&cmd) {
                Ok(v) => parse(&v, w, n, false)?,
                Err(e) if e.starts_with("ERR:") || e.starts_with("Error:") => {
                    let op = match w {
                        4 => "mdw",
                        2 => "mdh",
                        _ => "mdb",
                    };
                    let v = self
                        .rpc
                        .eval(&format!("capture {{{op} 0x{a:x} {}}}", n / w))?;
                    parse(&v, w, n, true)?
                }
                Err(e) => return Err(e),
            };
            chunk.copy_from_slice(&data);
            a = a.wrapping_add(n as u32)
        }
        Ok(())
    }
    fn write(&mut self, mut a: u32, b: &[u8]) -> R<()> {
        for chunk in b.chunks(256) {
            let w = width(a, chunk.len());
            let values = chunk
                .chunks(w)
                .map(|x| {
                    let mut v = [0; 4];
                    v[..w].copy_from_slice(x);
                    format!("0x{:x}", u32::from_le_bytes(v))
                })
                .collect::<Vec<_>>();
            let cmd = format!(
                "{}write_memory 0x{a:x} {} {{{}}}",
                self.prefix,
                w * 8,
                values.join(" ")
            );
            if let Err(e) = self.rpc.eval(&cmd) {
                if !e.contains("invalid command") && !e.contains("unknown command") {
                    return Err(e);
                }
                let op = match w {
                    4 => "mww",
                    2 => "mwh",
                    _ => "mwb",
                };
                for (i, v) in values.iter().enumerate() {
                    let addr = a.wrapping_add((i * w) as u32);
                    self.rpc.eval(&format!("{op} 0x{addr:x} {v}"))?;
                }
            }
            a = a.wrapping_add(chunk.len() as u32)
        }
        Ok(())
    }
    fn halt(&mut self) -> R<()> {
        self.rpc.eval("halt")?;
        self.halted = true;
        Ok(())
    }
    fn resume(&mut self) -> R<()> {
        self.rpc.eval("resume")?;
        self.halted = false;
        Ok(())
    }
    fn reset(&mut self, h: bool) -> R<()> {
        self.rpc.eval(if h { "reset halt" } else { "reset run" })?;
        self.halted = h;
        Ok(())
    }
}
