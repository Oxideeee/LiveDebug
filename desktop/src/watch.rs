//! Build and validate the entire watch list before opening USB.
use serde_json::Value;

pub struct Region {
    pub address: u32,
    pub bytes: Vec<u8>,
    pub bit_offset: u8,
    pub bit_size: u8,
    pub enum_map: Option<Value>,
    name: String,
    dtype: String,
    width: usize,
}
pub struct Plan {
    pub device: String,
    pub regions: Vec<Region>,
    pub names: Vec<String>,
}

impl Plan {
    pub fn project(snapshot: &str) -> Result<Self, String> {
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
        };
        let symbols = data["symbols"].as_array().ok_or("missing ELF symbols")?;
        for w in profile["watch"].as_array().ok_or("missing watch list")? {
            let name = w["name"].as_str().ok_or("missing watch name")?;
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
            if matches.next().is_some() || w["manual"] == true || w["is_struct"] == true {
                return Err(format!("{name}: ambiguous or unsupported watch"));
            }
            let addr = u32::from_str_radix(
                s["addr"]
                    .as_str()
                    .ok_or("invalid address")?
                    .trim_start_matches("0x"),
                16,
            )
            .map_err(|e| e.to_string())?;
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
                || (!s["dtype"].is_null() && s["dtype"] != dtype)
                || w_bit_size_mismatch
                || w_bit_offset_mismatch
            {
                return Err(format!("{name}: saved layout differs from current ELF"));
            }
            if w["addr"].as_u64() != Some(addr as u64) {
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
            )?;
        }
        if plan.names.is_empty() {
            return Err("empty watch list".into());
        }
        Ok(plan)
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
        self.push_region(name, address, dtype, count, size, 0, 0, None)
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
            || count > 64
            || self.names.len() + count as usize > 64
            || count * width != size
            || address.checked_add(size as u32 - 1).is_none()
        {
            return Err(format!("{name}: invalid layout or more than 64 channels"));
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
            name: name.into(),
            dtype: dtype.into(),
            width: width as usize,
        });
        Ok(())
    }
    pub fn sample(
        &mut self,
        mut read: impl FnMut(u32, &mut [u8]) -> Result<(), String>,
    ) -> Result<Vec<f64>, String> {
        let mut frame = Vec::with_capacity(self.names.len());
        for region in &mut self.regions {
            read(region.address, &mut region.bytes)?;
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
    pub fn demo(mut self) -> crate::recording::Recording {
        use crate::{recording::Recording, stream::Stream};
        let types: Vec<_> = self
            .regions
            .iter()
            .map(|r| (r.width, r.dtype.clone(), r.bit_offset, r.bit_size))
            .collect();
        let names = self.names.iter().map(|n| format!("[模拟] {n}")).collect();
        Recording::streaming(
            names,
            Stream::spawn(move |t| {
                let mut formats = types.iter();
                let mut index = 0;
                self.sample(|_, bytes| {
                    let (width, dtype, bit_offset, bit_size) = formats.next().unwrap();
                    if *bit_size > 0 {
                        let span = 1u64 << (*bit_size).min(5);
                        let raw = ((t * 2. + index as f64).floor() as u64) % span;
                        index += 1;
                        let packed = (raw << *bit_offset) as u32;
                        bytes.copy_from_slice(&packed.to_le_bytes()[..*width]);
                        return Ok(());
                    }
                    for cell in bytes.chunks_exact_mut(*width) {
                        let value = (t * 6. + index as f64).sin();
                        index += 1;
                        match dtype.as_str() {
                            "f32" => cell.copy_from_slice(&(value as f32).to_le_bytes()),
                            "f64" => cell.copy_from_slice(&value.to_le_bytes()),
                            _ => cell.copy_from_slice(
                                &(((value + 1.) * 60.) as u32).to_le_bytes()[..*width],
                            ),
                        }
                    }
                    Ok(())
                })
            }),
        )
    }
    #[cfg(feature = "probe-rs")]
    pub fn raw(device: String, addresses: Vec<u32>) -> Result<Self, String> {
        let mut plan = Self {
            device,
            regions: vec![],
            names: vec![],
        };
        for a in addresses {
            if a % 4 != 0 {
                return Err("unaligned address".into());
            }
            plan.push(&format!("0x{a:08X}"), a, "u32", 1, 4)?;
        }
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
    #[cfg(feature = "probe-rs")]
    #[test]
    fn sram_bounds_apply_to_whole_region() {
        let mut p = Plan::raw("STM32F407IG".into(), vec![0x2001fffc]).unwrap();
        assert!(p.validate_swd().is_ok());
        p.push("v", 0x2001fffe, "i16", 2, 4).unwrap();
        assert!(p.validate_swd().is_err());
    }
}
