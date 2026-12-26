use super::*;
use std::io::{BufReader, Read, Write};

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(s: &[u8]) -> R<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return Err("RSP 奇数长度".into());
    }
    s.as_chunks::<2>()
        .0
        .iter()
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).map_err(err)?, 16).map_err(err))
        .collect()
}
fn checksum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, b| a.wrapping_add(*b))
}
fn decode(raw: &[u8]) -> R<Vec<u8>> {
    let mut out = vec![];
    let mut it = raw.iter().copied();
    while let Some(c) = it.next() {
        match c {
            b'}' => out.push(it.next().ok_or("RSP 转义错误")? ^ 32),
            b'*' => {
                let v = *out.last().ok_or("RSP RLE 缺少前缀")?;
                let n = it
                    .next()
                    .filter(|n| (32..=126).contains(n))
                    .ok_or("RSP RLE 长度错误")?
                    - 29;
                out.resize(out.len() + n as usize, v)
            }
            _ => out.push(c),
        }
        if out.len() > 1024 * 1024 {
            return Err("RSP 解码过长".into());
        }
    }
    Ok(out)
}
struct GdbRspClient {
    io: BufReader<TcpStream>,
    ack: bool,
    started: bool,
    size: usize,
}
impl GdbRspClient {
    fn byte(&mut self) -> R<u8> {
        let mut b = [0];
        self.io.read_exact(&mut b).map_err(err)?;
        Ok(b[0])
    }
    fn send(&mut self, data: &[u8]) -> R<()> {
        self.io.get_mut().write_all(data).map_err(err)
    }
    fn packet(&mut self, data: &[u8]) -> R<()> {
        let mut p = vec![b'$'];
        p.extend(data);
        p.extend(format!("#{:02x}", checksum(data)).bytes());
        for _ in 0..3 {
            self.send(&p)?;
            if !self.ack {
                return Ok(());
            }
            match self.byte()? {
                b'+' => return Ok(()),
                b'-' => continue,
                b'$' => {
                    self.started = true;
                    return Ok(());
                }
                _ => return Err("RSP ACK 无效".into()),
            }
        }
        Err("RSP NACK 重试失败".into())
    }
    fn body(&mut self) -> R<Vec<u8>> {
        let started = std::mem::take(&mut self.started);
        for attempt in 0..3 {
            if !(started && attempt == 0) {
                let mut skipped = 0;
                while self.byte()? != b'$' {
                    skipped += 1;
                    if skipped > 1024 {
                        return Err("未找到 RSP 帧起始符".into());
                    }
                }
            }
            let mut raw = vec![];
            loop {
                let c = self.byte()?;
                if c == b'#' {
                    break;
                }
                raw.push(c);
                if raw.len() > 1024 * 1024 {
                    return Err("RSP 帧过长".into());
                }
            }
            let sum = [self.byte()?, self.byte()?];
            if unhex(&sum).ok().as_deref() == Some(&[checksum(&raw)]) {
                if self.ack {
                    self.send(b"+")?
                }
                return decode(&raw);
            }
            if !self.ack {
                break;
            }
            self.send(b"-")?
        }
        Err("RSP 校验失败".into())
    }
    fn command(&mut self, p: &[u8]) -> R<Vec<u8>> {
        self.packet(p)?;
        for _ in 0..256 {
            let v = self.body()?;
            if v.starts_with(b"O") && v != b"OK" || matches!(v.first(), Some(b'S' | b'T')) {
                continue;
            }
            return Ok(v);
        }
        Err("RSP 回复异常".into())
    }
}
struct GdbServerBackend {
    rsp: GdbRspClient,
    _child: Option<launch::Managed>,
    binary: bool,
    xml: bool,
}
pub(super) fn connect(s: TcpStream, child: Option<launch::Managed>) -> R<Driver> {
    let mut rsp = GdbRspClient {
        io: BufReader::new(s),
        ack: true,
        started: false,
        size: 1024,
    };
    let caps = rsp.command(b"qSupported:swbreak+;hwbreak+;xmlRegisters=arm")?;
    let caps = String::from_utf8_lossy(&caps);
    for c in caps.split(';') {
        if let Some(n) = c
            .strip_prefix("PacketSize=")
            .and_then(|v| usize::from_str_radix(v, 16).ok())
        {
            rsp.size = n.clamp(64, 16384)
        }
    }
    if caps.contains("QStartNoAckMode+") && rsp.command(b"QStartNoAckMode")? == b"OK" {
        rsp.ack = false
    }
    Ok(Box::new(GdbServerBackend {
        rsp,
        _child: child,
        binary: true,
        xml: caps.contains("qXfer:features:read+"),
    }))
}
impl Drop for GdbServerBackend {
    fn drop(&mut self) {
        let _ = self
            .rsp
            .io
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(300)));
        let _ = self.rsp.command(b"D");
    }
}
impl GdbServerBackend {
    fn monitor(&mut self, cmd: &str) -> R<()> {
        let r = self
            .rsp
            .command(format!("qRcmd,{}", hex(cmd.as_bytes())).as_bytes())?;
        if r == b"OK" {
            Ok(())
        } else {
            Err(format!("monitor {cmd} 失败"))
        }
    }
    fn xml_regs(
        &mut self,
        file: &str,
        next: &mut usize,
        map: &mut Vec<(String, usize)>,
        depth: u8,
    ) -> R<()> {
        if depth > 4 || map.len() > 512 {
            return Err("GDB XML 嵌套过深".into());
        }
        let mut data = vec![];
        loop {
            let cmd = format!(
                "qXfer:features:read:{file}:{:x},{:x}",
                data.len(),
                self.rsp.size - 1
            );
            let answer = self.rsp.command(cmd.as_bytes())?;
            if !matches!(answer.first(), Some(b'm' | b'l'))
                || answer.len() < 2
                || data.len() > 262144
            {
                return Err("无效的 GDB XML".into());
            }
            data.extend_from_slice(&answer[1..]);
            if answer[0] == b'l' {
                break;
            }
        }
        let xml = std::str::from_utf8(&data).map_err(err)?;
        let doc = roxmltree::Document::parse_with_options(
            xml,
            roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        )
        .map_err(err)?;
        for n in doc.descendants().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "include" => {
                    if let Some(f) = n.attribute("href").filter(|f| {
                        f.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    }) {
                        self.xml_regs(f, next, map, depth + 1)?
                    }
                }
                "reg" => {
                    let i = n
                        .attribute("regnum")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(*next);
                    *next = i.saturating_add(1);
                    let name = n.attribute("name").unwrap_or("");
                    if let Some(k) = REG_NAMES.iter().find(|k| k.eq_ignore_ascii_case(name)) {
                        map.push((k.to_string(), i))
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }
}
impl Backend for GdbServerBackend {
    fn read(&mut self, mut a: u32, b: &mut [u8]) -> R<()> {
        for chunk in b.chunks_mut((self.rsp.size - 16) / 2) {
            let v = self
                .rsp
                .command(format!("m{a:x},{:x}", chunk.len()).as_bytes())?;
            if v.len() != chunk.len() * 2 {
                return Err(format!(
                    "GDB 读取 0x{a:x} 失败 · {}",
                    String::from_utf8_lossy(&v)
                ));
            }
            chunk.copy_from_slice(&unhex(&v)?);
            a = a.wrapping_add(chunk.len() as u32)
        }
        Ok(())
    }
    fn write(&mut self, mut a: u32, b: &[u8]) -> R<()> {
        for chunk in b.chunks((self.rsp.size - 24) / 2) {
            let tail = format!("{a:x},{:x}:", chunk.len());
            if self.binary {
                let mut x = format!("X{tail}").into_bytes();
                for &v in chunk {
                    if b"#$}*".contains(&v) {
                        x.extend([b'}', v ^ 32])
                    } else {
                        x.push(v)
                    }
                }
                let r = self.rsp.command(&x)?;
                if r.is_empty() {
                    self.binary = false
                } else if r != b"OK" {
                    return Err(format!("GDB X 写入 0x{a:x} 失败"));
                }
            }
            if !self.binary
                && self
                    .rsp
                    .command(format!("M{tail}{}", hex(chunk)).as_bytes())?
                    != b"OK"
            {
                return Err(format!("GDB M 写入 0x{a:x} 失败"));
            }
            a = a.wrapping_add(chunk.len() as u32)
        }
        Ok(())
    }
    fn halt(&mut self) -> R<()> {
        if self.put(DHCSR, 0xa05f0003).is_ok() {
            for _ in 0..5 {
                if self.word(DHCSR).is_ok_and(|v| v & 0x20000 != 0) {
                    return Ok(());
                }
            }
        }
        self.rsp.send(&[3])?;
        if matches!(self.rsp.body()?.first(), Some(b'T' | b'S')) {
            Ok(())
        } else {
            self.monitor("halt")
        }
    }
    fn resume(&mut self) -> R<()> {
        self.put(DHCSR, 0xa05f0001)
            .or_else(|_| self.rsp.packet(b"c"))
    }
    fn reset(&mut self, h: bool) -> R<()> {
        self.monitor(if h { "reset halt" } else { "reset run" })
            .or_else(|_| {
                self.monitor("reset")?;
                if h {
                    self.halt()
                } else {
                    self.resume()
                }
            })
    }
    fn registers(&mut self) -> R<Regs> {
        let mut regs = vec![];
        let mut ids = vec![];
        if self.xml {
            let _ = self.xml_regs("target.xml", &mut 0, &mut ids, 0);
        }
        if ids.is_empty() {
            let g = self.rsp.command(b"g")?;
            for (i, name) in REG_NAMES.iter().enumerate() {
                let idx = if i == 16 && g.len() >= 26 * 8 { 25 } else { i };
                if i < 17 {
                    if let Some(v) = g.get(idx * 8..idx * 8 + 8).and_then(|x| unhex(x).ok()) {
                        regs.push((name.to_string(), u32::from_le_bytes(v.try_into().unwrap())));
                        continue;
                    }
                }
                ids.push((name.to_string(), idx))
            }
        }
        for (name, i) in ids {
            let v = self.rsp.command(format!("p{i:x}").as_bytes())?;
            if let Some(bytes) = unhex(&v).ok().filter(|b| b.len() == 4) {
                regs.push((name, u32::from_le_bytes(bytes.try_into().unwrap())))
            }
        }
        for (i, name) in REG_NAMES.iter().enumerate() {
            if !regs.iter().any(|(n, _)| n == name) {
                if let Ok(v) = self.core_reg(i as u32) {
                    regs.push((name.to_string(), v))
                }
            }
        }
        if regs.is_empty() {
            Err("无法读取内核寄存器".into())
        } else {
            Ok(regs)
        }
    }
}
