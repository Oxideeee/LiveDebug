//! Build and validate the entire watch list before opening USB.
use serde_json::Value;

pub const MAX_WATCH_ITEM_CHANNELS: u64 = 64;
pub const MAX_WATCH_CHANNELS: usize = 1024;

#[derive(Clone)]
pub struct Region {
    pub address: u32,
    pub bytes: Vec<u8>,
    pub bit_offset: u8,
    pub bit_size: u8,
    pub enum_map: Option<Value>,
    pub ptr_root: u32,
    pub deref_offsets: Vec<u32>,
    name: String,
    dtype: String,
    width: usize,
}
#[derive(Clone)]
pub struct Plan {
    pub device: String,
    pub regions: Vec<Region>,
    pub names: Vec<String>,
    coalesce_gap: u32,
    coalesce_span: u32,
    cached_blocks: Vec<ReadBlock>,
    scratch: Vec<u8>,
}

pub fn is_valid_pointer_addr(addr: u32) -> bool {
    matches!(
        addr,
        0x0800_0000..=0x0FFF_FFFF
            | 0x1000_0000..=0x1003_FFFF
            | 0x2000_0000..=0x240F_FFFF
            | 0x3000_0000..=0x3803_FFFF
            | 0x6000_0000..=0x9FFF_FFFF
            | 0xC000_0000..=0xDFFF_FFFF
    )
}

#[derive(Clone)]
pub struct ReadBlock {
    pub start: u32,
    pub len: usize,
    pub members: Vec<(usize, usize)>, // (region_idx, byte_offset_in_block)
}

pub fn coalesce_read_blocks(regions: &[Region], max_gap: u32, max_span: u32) -> Vec<ReadBlock> {
    let mut items: Vec<(u32, u32, usize)> = regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.deref_offsets.is_empty() && !r.bytes.is_empty())
        .map(|(i, r)| {
            let start = r.address & !3;
            let raw_end = r.address.saturating_add(r.bytes.len() as u32);
            let aligned_end = raw_end.saturating_add(3) & !3;
            (start, aligned_end, i)
        })
        .collect();
    items.sort_by_key(|&(start, end, _)| (start, end));
    let mut blocks: Vec<ReadBlock> = Vec::new();
    for (start, end, idx) in items {
        let can_merge = blocks.last().is_some_and(|b| {
            let b_end = b.start.saturating_add(b.len as u32);
            let merged_end = b_end.max(end);
            start <= b_end.saturating_add(max_gap)
                && merged_end.saturating_sub(b.start) <= max_span
        });
        if can_merge {
            let b = blocks.last_mut().unwrap();
            let b_end = b.start.saturating_add(b.len as u32).max(end);
            b.len = (b_end - b.start) as usize;
            let off = (regions[idx].address - b.start) as usize;
            b.members.push((idx, off));
        } else {
            let off = (regions[idx].address - start) as usize;
            blocks.push(ReadBlock {
                start,
                len: (end - start) as usize,
                members: vec![(idx, off)],
            });
        }
    }
    blocks
}

impl Plan {
    pub fn project(snapshot: &str) -> Result<Self, String> {
        let plan = Self::project_allow_empty(snapshot)?;
        if plan.names.is_empty() {
            return Err("empty watch list".into());
        }
        Ok(plan)
    }
    pub fn project_allow_empty(snapshot: &str) -> Result<Self, String> {
        let data: Value = serde_json::from_str(snapshot).map_err(|e| e.to_string())?;
        let profile = &data["profile"];
        let device = profile["target"]["device"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let mut plan = Self {
            device,
            regions: vec![],
            names: vec![],
            coalesce_gap: 64,
            coalesce_span: 256,
            cached_blocks: vec![],
            scratch: vec![],
        };
        let symbols = data["symbols"].as_array().ok_or("missing ELF symbols")?;
        for w in profile["watch"].as_array().ok_or("missing watch list")? {
            let name = w["name"].as_str().ok_or("missing watch name")?;
            let is_manual = w["manual"] == true || name.starts_with('@');
            if is_manual {
                let addr = w["addr"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or_else(|| format!("{name}: invalid manual address"))?;
                let dtype = w["dtype"].as_str().ok_or("missing type")?;
                let count = w["count"].as_u64().unwrap_or(1);
                let width = match dtype {
                    "u8" | "i8" => 1,
                    "u16" | "i16" => 2,
                    "u32" | "i32" | "f32" => 4,
                    "f64" => 8,
                    _ => return Err(format!("{name}: unsupported type")),
                };
                plan.push_region(name, addr, dtype, count, count.saturating_mul(width), 0, 0, None, 0, vec![])?;
                continue;
            }
            let mut matches = symbols
                .iter()
                .filter(|s| crate::project::matches_watch(s, w));
            let s = matches.next().ok_or_else(|| {
                if w.get("elf_declaration").is_some() {
                    format!("{name}: declaration missing or moved in current ELF, reselect the variable")
                } else {
                    format!("{name}: missing from current ELF")
                }
            })?;
            if matches.next().is_some() {
                return Err(format!("{name}: ambiguous or unsupported watch"));
            }
            if w["is_struct"] == true || matches!(s["dtype"].as_str(), Some("struct" | "union" | "array")) {
                continue;
            }
            let is_dyn = s["is_dynamic_ptr"] == true || w["is_dynamic_ptr"] == true;
            let (addr, ptr_root, deref_offsets) = if is_dyn {
                let root_val = s["ptr_root"]
                    .as_str()
                    .and_then(|raw| u32::from_str_radix(raw.trim_start_matches("0x"), 16).ok())
                    .or_else(|| w["ptr_root"].as_u64().and_then(|v| u32::try_from(v).ok()))
                    .ok_or_else(|| format!("{name}: invalid pointer root"))?;
                let offs: Vec<u32> = s["deref_offsets"]
                    .as_array()
                    .or_else(|| w["deref_offsets"].as_array())
                    .ok_or_else(|| format!("{name}: missing pointer offsets"))?
                    .iter()
                    .map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| format!("{name}: invalid pointer offset"))?;
                if offs.is_empty() {
                    return Err(format!("{name}: empty pointer chain"));
                }
                (root_val, root_val, offs)
            } else {
                let a = u32::from_str_radix(
                    s["addr"]
                        .as_str()
                        .ok_or("invalid address")?
                        .trim_start_matches("0x"),
                    16,
                )
                .map_err(|e| e.to_string())?;
                (a, 0, vec![])
            };
            let dtype = w["dtype"].as_str().ok_or("missing type")?;
            let count = w["count"].as_u64().unwrap_or(1);
            let s_bit_size = s["bit_size"].as_u64().unwrap_or(0);
            let s_bit_offset = s["bit_offset"].as_u64().unwrap_or(0);
            let w_bit_size_mismatch = w
                .get("bit_size")
                .and_then(Value::as_u64)
                .is_some_and(|b| b != s_bit_size);
            let w_bit_offset_mismatch = s_bit_size > 0
                && w.get("bit_offset")
                    .and_then(Value::as_u64)
                    .is_some_and(|o| o != s_bit_offset);
            if w["size"] != s["size"]
                || (!s["dtype"].is_null() && s["dtype"] != "ptr" && s["dtype"] != dtype)
                || w_bit_size_mismatch
                || w_bit_offset_mismatch
            {
                return Err(format!("{name}: saved layout differs from current ELF"));
            }
            if !is_dyn && w["addr"].as_u64() != Some(addr as u64) {
                eprintln!(
                    "{name}: using current ELF address 0x{addr:08X} instead of saved address"
                );
            }
            let enum_map = s
                .get("enum_map")
                .or_else(|| w.get("enum_map"))
                .filter(|v| v.is_object())
                .cloned();
            plan.push_region(
                name,
                addr,
                dtype,
                count,
                s["size"].as_u64().unwrap_or_default(),
                s_bit_offset,
                s_bit_size,
                enum_map,
                ptr_root,
                deref_offsets,
            )?;
        }
        plan.rebuild_blocks();
        Ok(plan)
    }
    pub fn coalesce_limits(&self) -> (u32, usize) {
        (self.coalesce_gap, self.coalesce_span as usize)
    }
    pub fn set_coalesce_limits(&mut self, max_gap: u32, max_span: usize) {
        self.coalesce_gap = max_gap;
        self.coalesce_span = max_span.max(4) as u32;
        self.rebuild_blocks();
    }
    pub fn rebuild_blocks(&mut self) {
        self.cached_blocks =
            coalesce_read_blocks(&self.regions, self.coalesce_gap, self.coalesce_span);
        let max_len = self.cached_blocks.iter().map(|b| b.len).max().unwrap_or(0);
        if self.scratch.len() < max_len {
            self.scratch.resize(max_len, 0);
        }
    }
    pub fn has_dynamic(&self) -> bool {
        self.regions.iter().any(|r| !r.deref_offsets.is_empty())
    }
    pub fn hss_blocks(&self) -> &[ReadBlock] {
        &self.cached_blocks
    }
    /// Keep the SWD layout untouched for fallback.
    pub fn hss_plan(&self, limit: usize) -> Self {
        let mut plan = self.clone();
        if plan.cached_blocks.len() > limit {
            plan.cached_blocks = coalesce_read_blocks(&plan.regions, 256, 1024);
        }
        plan
    }
    pub fn unpack_hss_payload(&mut self, mut payload: &[u8]) -> Result<Vec<f64>, String> {
        if self.has_dynamic() {
            return Err("dynamic HSS plan".into());
        }
        let frame = self.sample_coalesced(|_, out| {
            let (block, rest) = payload
                .split_at_checked(out.len())
                .ok_or("short HSS record")?;
            out.copy_from_slice(block);
            payload = rest;
            Ok(())
        })?;
        if !payload.is_empty() {
            return Err("long HSS record".into());
        }
        Ok(frame)
    }
    pub fn swd_block_count(&self) -> u32 {
        if self.regions.is_empty() {
            return 0;
        }
        if !self.cached_blocks.is_empty() {
            return self.cached_blocks.len() as u32;
        }
        coalesce_read_blocks(&self.regions, self.coalesce_gap, self.coalesce_span).len() as u32
    }
    #[cfg(feature = "probe-rs")]
    fn push(
        &mut self,
        name: &str,
        address: u32,
        dtype: &str,
        count: u64,
        size: u64,
    ) -> Result<(), String> {
        self.push_region(name, address, dtype, count, size, 0, 0, None, 0, vec![])
    }
    #[allow(clippy::too_many_arguments)]
    fn push_region(
        &mut self,
        name: &str,
        address: u32,
        dtype: &str,
        count: u64,
        size: u64,
        bit_offset: u64,
        bit_size: u64,
        enum_map: Option<Value>,
        ptr_root: u32,
        deref_offsets: Vec<u32>,
    ) -> Result<(), String> {
        let width = match dtype {
            "u8" | "i8" => 1,
            "u16" | "i16" => 2,
            "u32" | "i32" | "f32" => 4,
            "f64" => 8,
            _ => return Err(format!("{name}: unsupported type")),
        };
        if bit_size > 0
            && (matches!(dtype, "f32" | "f64")
                || count != 1
                || size != width
                || bit_size > width * 8
                || bit_offset.saturating_add(bit_size) > width * 8)
        {
            return Err(format!("{name}: invalid bitfield layout"));
        }
        if count == 0
            || count > MAX_WATCH_ITEM_CHANNELS
            || count * width != size
            || address.checked_add(size as u32 - 1).is_none()
        {
            return Err(format!(
                "{name}: invalid layout or more than {MAX_WATCH_ITEM_CHANNELS} elements"
            ));
        }
        if self.names.len() + count as usize > MAX_WATCH_CHANNELS {
            return Err(format!(
                "{name}: more than {MAX_WATCH_CHANNELS} total channels"
            ));
        }
        for i in 0..count {
            let label = if count == 1 {
                name.to_owned()
            } else {
                format!("{name}[{i}]")
            };
            if self.names.contains(&label) {
                return Err(format!("duplicate channel: {label}"));
            }
            self.names.push(label);
        }
        self.regions.push(Region {
            address,
            bytes: vec![0; size as usize],
            bit_offset: bit_offset as u8,
            bit_size: bit_size as u8,
            enum_map,
            ptr_root,
            deref_offsets,
            name: name.into(),
            dtype: dtype.into(),
            width: width as usize,
        });
        Ok(())
    }
    /// Sample static watches using pre-coalesced 32-bit aligned contiguous blocks (#1) plus
    /// per-cycle dynamic pointer chasing, avoiding per-sample heap allocations at high rates.
    pub fn sample_coalesced(
        &mut self,
        mut read: impl FnMut(u32, &mut [u8]) -> Result<(), String>,
    ) -> Result<Vec<f64>, String> {
        if self.cached_blocks.is_empty()
            && self
                .regions
                .iter()
                .any(|r| r.deref_offsets.is_empty() && !r.bytes.is_empty())
        {
            self.rebuild_blocks();
        }
        for block in &self.cached_blocks {
            if self.scratch.len() < block.len {
                self.scratch.resize(block.len, 0);
            }
            let buf = &mut self.scratch[..block.len];
            read(block.start, buf)?;
            for &(idx, off) in &block.members {
                let len = self.regions[idx].bytes.len();
                self.regions[idx]
                    .bytes
                    .copy_from_slice(&buf[off..off + len]);
            }
        }
        let mut frame = Vec::with_capacity(self.names.len());
        for region in &mut self.regions {
            if !region.deref_offsets.is_empty() {
                let mut cur = region.ptr_root;
                let mut valid = true;
                for &off in &region.deref_offsets {
                    let mut pbuf = [0u8; 4];
                    if read(cur, &mut pbuf).is_err() {
                        valid = false;
                        break;
                    }
                    let ptr = u32::from_le_bytes(pbuf);
                    if !is_valid_pointer_addr(ptr) {
                        valid = false;
                        break;
                    }
                    let Some(next) = ptr.checked_add(off) else {
                        valid = false;
                        break;
                    };
                    cur = next;
                }
                if !valid {
                    let n_ch = if region.bit_size > 0 {
                        1
                    } else {
                        region.bytes.len() / region.width
                    };
                    for _ in 0..n_ch {
                        frame.push(f64::NAN);
                    }
                    continue;
                }
                read(cur, &mut region.bytes)?;
            }
            Self::decode_region(region, &mut frame)?;
        }
        Ok(frame)
    }
    fn decode_region(region: &Region, frame: &mut Vec<f64>) -> Result<(), String> {
        if region.bit_size > 0 {
            let raw: u64 = match region.width {
                1 => region.bytes[0] as u64,
                2 => u16::from_le_bytes(region.bytes[..2].try_into().unwrap()) as u64,
                4 => u32::from_le_bytes(region.bytes[..4].try_into().unwrap()) as u64,
                _ => unreachable!(),
            };
            let shift = u32::from(region.bit_offset);
            let bits = u32::from(region.bit_size);
            let mask = if bits >= 64 {
                u64::MAX
            } else {
                (1u64 << bits) - 1
            };
            let unsigned = (raw >> shift) & mask;
            let value = if region.dtype.starts_with('i')
                && bits < 64
                && (unsigned & (1u64 << (bits - 1))) != 0
            {
                (unsigned | (!0u64 << bits)) as i64 as f64
            } else {
                unsigned as f64
            };
            frame.push(value);
            return Ok(());
        }
        for b in region.bytes.chunks_exact(region.width) {
            let value = match region.dtype.as_str() {
                "u8" => b[0] as f64,
                "i8" => b[0] as i8 as f64,
                "u16" => u16::from_le_bytes(b.try_into().unwrap()) as f64,
                "i16" => i16::from_le_bytes(b.try_into().unwrap()) as f64,
                "u32" => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                "i32" => i32::from_le_bytes(b.try_into().unwrap()) as f64,
                "f32" => f32::from_le_bytes(b.try_into().unwrap()) as f64,
                "f64" => f64::from_le_bytes(b.try_into().unwrap()),
                _ => unreachable!(),
            };
            if !value.is_finite() {
                return Err(format!("{}: non-finite sample", region.name));
            }
            frame.push(value);
        }
        Ok(())
    }
    #[cfg(any(test, feature = "probe-rs"))]
    pub fn sample(
        &mut self,
        mut read: impl FnMut(u32, &mut [u8]) -> Result<(), String>,
    ) -> Result<Vec<f64>, String> {
        let mut frame = Vec::with_capacity(self.names.len());
        for region in &mut self.regions {
            let target_addr = if !region.deref_offsets.is_empty() {
                let mut cur = region.ptr_root;
                let mut valid = true;
                for &off in &region.deref_offsets {
                    let mut pbuf = [0u8; 4];
                    if read(cur, &mut pbuf).is_err() {
                        valid = false;
                        break;
                    }
                    let ptr = u32::from_le_bytes(pbuf);
                    if !is_valid_pointer_addr(ptr) {
                        valid = false;
                        break;
                    }
                    let Some(next) = ptr.checked_add(off) else {
                        valid = false;
                        break;
                    };
                    cur = next;
                }
                if !valid {
                    let n_ch = if region.bit_size > 0 {
                        1
                    } else {
                        region.bytes.len() / region.width
                    };
                    for _ in 0..n_ch {
                        frame.push(f64::NAN);
                    }
                    continue;
                }
                cur
            } else {
                region.address
            };
            read(target_addr, &mut region.bytes)?;
            if region.bit_size > 0 {
                let raw: u64 = match region.width {
                    1 => region.bytes[0] as u64,
                    2 => u16::from_le_bytes(region.bytes[..2].try_into().unwrap()) as u64,
                    4 => u32::from_le_bytes(region.bytes[..4].try_into().unwrap()) as u64,
                    _ => unreachable!(),
                };
                let shift = u32::from(region.bit_offset);
                let bits = u32::from(region.bit_size);
                let mask = if bits >= 64 {
                    u64::MAX
                } else {
                    (1u64 << bits) - 1
                };
                let unsigned = (raw >> shift) & mask;
                let value = if region.dtype.starts_with('i')
                    && bits < 64
                    && (unsigned & (1u64 << (bits - 1))) != 0
                {
                    (unsigned | (!0u64 << bits)) as i64 as f64
                } else {
                    unsigned as f64
                };
                frame.push(value);
                continue;
            }
            for b in region.bytes.chunks_exact(region.width) {
                let value = match region.dtype.as_str() {
                    "u8" => b[0] as f64,
                    "i8" => b[0] as i8 as f64,
                    "u16" => u16::from_le_bytes(b.try_into().unwrap()) as f64,
                    "i16" => i16::from_le_bytes(b.try_into().unwrap()) as f64,
                    "u32" => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                    "i32" => i32::from_le_bytes(b.try_into().unwrap()) as f64,
                    "f32" => f32::from_le_bytes(b.try_into().unwrap()) as f64,
                    "f64" => f64::from_le_bytes(b.try_into().unwrap()),
                    _ => unreachable!(),
                };
                if !value.is_finite() {
                    return Err(format!("{}: non-finite sample", region.name));
                }
                frame.push(value);
            }
        }
        Ok(frame)
    }
    pub fn sample_demo_frame(&mut self, t: f64) -> Result<Vec<f64>, String> {
        if self.regions.is_empty() {
            return Ok(vec![]);
        }
        let mut frame = Vec::with_capacity(self.names.len());
        let mut index = 0usize;
        for region in &mut self.regions {
            if region.bit_size > 0 {
                let span = 1u64 << region.bit_size.min(5);
                let raw = ((t * 2. + index as f64).floor() as u64) % span;
                index += 1;
                let packed = (raw << region.bit_offset) as u32;
                let w = region.width;
                region.bytes[..w].copy_from_slice(&packed.to_le_bytes()[..w]);
            } else {
                let w = region.width;
                for cell in region.bytes.chunks_exact_mut(w) {
                    let value = (t * 6. + index as f64).sin();
                    index += 1;
                    match region.dtype.as_str() {
                        "f32" => cell.copy_from_slice(&(value as f32).to_le_bytes()),
                        "f64" => cell.copy_from_slice(&value.to_le_bytes()),
                        _ => cell.copy_from_slice(
                            &(((value + 1.) * 60.) as u32).to_le_bytes()[..w],
                        ),
                    }
                }
            }
            Self::decode_region(region, &mut frame)?;
        }
        Ok(frame)
    }
    pub fn demo(mut self) -> crate::recording::Recording {
        use crate::{recording::Recording, stream::Stream};
        let names = self.names.iter().map(|n| format!("[模拟] {n}")).collect();
        Recording::streaming(names, Stream::spawn(move |t| self.sample_demo_frame(t)))
    }
    #[cfg(feature = "probe-rs")]
    pub fn raw(device: String, addresses: Vec<u32>) -> Result<Self, String> {
        let mut plan = Self {
            device,
            regions: vec![],
            names: vec![],
            coalesce_gap: 64,
            coalesce_span: 256,
            cached_blocks: vec![],
            scratch: vec![],
        };
        for a in addresses {
            if a % 4 != 0 {
                return Err("unaligned address".into());
            }
            plan.push(&format!("0x{a:08X}"), a, "u32", 1, 4)?;
        }
        plan.rebuild_blocks();
        Ok(plan)
    }
    pub fn validate_swd(&self) -> Result<(), String> {
        if !self.device.eq_ignore_ascii_case("STM32F407IG")
            || self.regions.is_empty()
            || self.regions.iter().any(|r| {
                r.address < 0x20000000 || r.address as u64 + r.bytes.len() as u64 > 0x20020000
            })
        {
            return Err("expected STM32F407IG main SRAM".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn relocated_array_is_one_exact_read() {
        let mut snapshot = json!({"profile":{"target":{"device":"STM32F407IG"},"watch":[{"name":"q","addr":1,"size":8,"count":2,"dtype":"f32"}]},"symbols":[{"name":"q","size":8,"addr":"0x20000004","dtype":"f32"}]});
        let mut p = Plan::project(&snapshot.to_string()).unwrap();
        assert_eq!(p.names, ["q[0]", "q[1]"]);
        let values = p
            .sample(|addr, b| {
                assert_eq!(addr, 0x20000004);
                b.copy_from_slice(&[1.5f32.to_le_bytes(), (-2f32).to_le_bytes()].concat());
                Ok(())
            })
            .unwrap();
        assert_eq!(values, [1.5, -2.]);
        snapshot["profile"]["watch"][0]["dtype"] = json!("u32");
        assert!(Plan::project(&snapshot.to_string()).is_err());
    }

    #[test]
    fn bitfields_unpack_with_sign_extension_and_detect_drift() {
        let mut snapshot = json!({
            "profile": {
                "target": {"device": "STM32F407IG"},
                "watch": [
                    {"name": "ctrl.en", "addr": 0x20000010u64, "size": 4, "count": 1, "dtype": "u32"},
                    {"name": "ctrl.mode", "addr": 0x20000010u64, "size": 4, "count": 1, "dtype": "u32", "bit_offset": 1, "bit_size": 3},
                    {"name": "ctrl.trim", "addr": 0x20000010u64, "size": 4, "count": 1, "dtype": "i32", "bit_offset": 4, "bit_size": 4},
                    {"name": "ctrl.flag", "addr": 0x20000010u64, "size": 4, "count": 1, "dtype": "i32", "bit_offset": 8, "bit_size": 1}
                ]
            },
            "symbols": [
                {"name": "ctrl.en", "size": 4, "addr": "0x20000010", "dtype": "u32", "bit_offset": 0, "bit_size": 1},
                {"name": "ctrl.mode", "size": 4, "addr": "0x20000010", "dtype": "u32", "bit_offset": 1, "bit_size": 3, "enum_map": {"0": "IDLE", "2": "RUN"}},
                {"name": "ctrl.trim", "size": 4, "addr": "0x20000010", "dtype": "i32", "bit_offset": 4, "bit_size": 4},
                {"name": "ctrl.flag", "size": 4, "addr": "0x20000010", "dtype": "i32", "bit_offset": 8, "bit_size": 1}
            ]
        });
        let mut plan = Plan::project(&snapshot.to_string()).unwrap();
        assert_eq!(plan.regions[1].enum_map.as_ref().unwrap()["2"], "RUN");
        // en=1 (bit 0), mode=2 (bits 1..3 => 0b010 << 1 = 0x4), trim=-3 (0b1101 << 4 = 0xD0), flag=-1 (1 << 8 = 0x100)
        let word: u32 = 1 | (2 << 1) | (0b1101 << 4) | (1 << 8);
        let values = plan
            .sample(|addr, b| {
                assert_eq!(addr, 0x20000010);
                b.copy_from_slice(&word.to_le_bytes());
                Ok(())
            })
            .unwrap();
        assert_eq!(values, [1., 2., -3., -1.]);
        // Saved bit_offset drift must fail preflight validation
        snapshot["profile"]["watch"][1]["bit_offset"] = json!(2);
        assert!(Plan::project(&snapshot.to_string()).is_err());
    }

    #[test]
    fn manual_watch_and_pointer_chasing_handle_valid_and_null_chains() {
        let snapshot = json!({
            "profile": {
                "target": {"device": "STM32F407IG"},
                "watch": [
                    {"name": "@0x20000100", "addr": 0x20000100u64, "size": 4, "count": 1, "dtype": "f32", "manual": true},
                    {"name": "p_node->val", "addr": 0, "size": 4, "count": 1, "dtype": "i32", "is_dynamic_ptr": true, "ptr_root": 0x20000020u64, "deref_offsets": [4]}
                ]
            },
            "symbols": [
                {"name": "p_node->val", "addr": "0x00000000", "size": 4, "dtype": "i32", "is_dynamic_ptr": true, "ptr_root": "0x20000020", "deref_offsets": [4]}
            ]
        });
        let mut plan = Plan::project(&snapshot.to_string()).unwrap();
        assert!(plan.validate_swd().is_ok());
        // Valid pointer chain: *(0x20000020) -> 0x20000200, then +4 -> 0x20000204 holds -42
        let vals = plan
            .sample(|addr, out| {
                match addr {
                    0x2000_0100 => out.copy_from_slice(&3.5f32.to_le_bytes()),
                    0x2000_0020 => out.copy_from_slice(&0x2000_0200u32.to_le_bytes()),
                    0x2000_0204 => out.copy_from_slice(&(-42i32).to_le_bytes()),
                    _ => return Err(format!("bad addr 0x{addr:08X}")),
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(vals, [3.5, -42.]);
        // NULL pointer gracefully yields NaN instead of failing the whole frame
        let vals_null = plan
            .sample(|addr, out| {
                match addr {
                    0x2000_0100 => out.copy_from_slice(&1.25f32.to_le_bytes()),
                    0x2000_0020 => out.copy_from_slice(&0u32.to_le_bytes()),
                    _ => return Err(format!("should not deref 0x{addr:08X}")),
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(vals_null[0], 1.25);
        assert!(vals_null[1].is_nan());
    }
    #[test]
    fn coalesces_nearby_static_regions_into_aligned_reads() {
        let snapshot = json!({
            "profile": {
                "target": {"device": "STM32F407IG"},
                "watch": [
                    {"name": "a", "addr": 0x20000001u64, "size": 1, "count": 1, "dtype": "u8", "manual": true},
                    {"name": "b", "addr": 0x20000008u64, "size": 4, "count": 1, "dtype": "f32", "manual": true},
                    {"name": "far", "addr": 0x20000200u64, "size": 2, "count": 1, "dtype": "u16", "manual": true}
                ]
            },
            "symbols": []
        });
        let mut plan = Plan::project(&snapshot.to_string()).unwrap();
        let mut calls = Vec::new();
        let vals = plan
            .sample_coalesced(|addr, out| {
                assert_eq!(addr % 4, 0);
                assert_eq!(out.len() % 4, 0);
                calls.push((addr, out.len()));
                if addr == 0x2000_0000 {
                    out[1] = 77;
                    out[8..12].copy_from_slice(&2.25f32.to_le_bytes());
                } else if addr == 0x2000_0200 {
                    out[0..2].copy_from_slice(&1234u16.to_le_bytes());
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(calls, vec![(0x2000_0000, 12), (0x2000_0200, 4)]);
        assert_eq!(vals, [77., 2.25, 1234.]);
    }
    #[test]
    fn allows_30_homogeneous_matrices_and_enforces_total_channel_cap() {
        let mut watches = Vec::new();
        for i in 0..30u64 {
            watches.push(json!({
                "name": format!("FixedJoint[{i}].m"),
                "addr": 0x2000_0000u64 + i * 64,
                "size": 64,
                "count": 16,
                "dtype": "f32",
                "manual": true
            }));
        }
        let snapshot = json!({
            "profile": {
                "target": {"device": "STM32H723VG"},
                "watch": watches
            },
            "symbols": []
        });
        let plan = Plan::project(&snapshot.to_string()).unwrap();
        assert_eq!(plan.names.len(), 30 * 16);
        assert_eq!(plan.names[0], "FixedJoint[0].m[0]");
        assert_eq!(plan.names[30 * 16 - 1], "FixedJoint[29].m[15]");

        let mut too_many = Vec::new();
        for i in 0..((MAX_WATCH_CHANNELS / 16) + 1) {
            too_many.push(json!({
                "name": format!("M[{i}]"),
                "addr": 0x2000_0000u64 + (i as u64) * 64,
                "size": 64,
                "count": 16,
                "dtype": "f32",
                "manual": true
            }));
        }
        let over = json!({
            "profile": {
                "target": {"device": "STM32H723VG"},
                "watch": too_many
            },
            "symbols": []
        });
        let err = Plan::project(&over.to_string())
            .err()
            .expect("expected channel cap error");
        assert!(err.contains(&MAX_WATCH_CHANNELS.to_string()), "{err}");
    }
    #[cfg(feature = "probe-rs")]
    #[test]
    fn sram_bounds_apply_to_whole_region() {
        let mut p = Plan::raw("STM32F407IG".into(), vec![0x2001fffc]).unwrap();
        assert!(p.validate_swd().is_ok());
        p.push("v", 0x2001fffe, "i16", 2, 4).unwrap();
        assert!(p.validate_swd().is_err());
    }
}
