//! On-demand snapshots. Keep the attached profile separate from unsaved UI edits.
use super::Recording;
use serde_json::{json, Value};
use std::{path::Path, sync::mpsc};

#[derive(Default)]
pub(super) struct Session {
    device: String,
    link: String,
    result: Option<mpsc::Receiver<String>>,
}

impl Session {
    pub(super) fn new(device: &str, mode: &str, speed: u32) -> Self {
        let driver = mode.split(':').next().unwrap_or_default();
        let link = match driver {
            "jlink" | "stlink" | "cmsis-dap" => format!("{driver} · 请求 {speed} kHz"),
            _ => driver.into(),
        };
        Self {
            device: device.to_owned(),
            link,
            result: None,
        }
    }
}

impl Recording {
    pub fn inspect_target(&mut self, source: &str, elf: &str) -> Result<(), String> {
        let port = self.ai_port().ok_or("请先连接硬件探针")?;
        if !self.probe_startup().is_empty() {
            return Err("探针尚未就绪".into());
        }
        if self.inspection.result.is_some() {
            return Err("目标检查尚未结束".into());
        }
        let state = if self.paused() {
            "已暂停 MCU"
        } else if self.ai_running() {
            "采集中"
        } else {
            "采集已停止"
        };
        let device = self.inspection.device.clone();
        let link = self.inspection.link.clone();
        let source = source.to_owned();
        let elf = elf.trim().to_owned();
        let (tx, rx) = mpsc::channel();
        // A weak port serializes USB operations with the sampler. Disconnect drops
        // this session's receiver and the old worker can't post to a new session.
        std::thread::Builder::new()
            .name("target-inspection".into())
            .spawn(move || {
                let mut info = json!({"device": device, "link": link, "state":state});
                let result = inspect(&mut info, &source, &elf, |addr, n| port.read_mem(addr, n));
                info["check"] = result.unwrap_or_else(|e| json!({"status":"unknown", "message":e}));
                let _ = tx.send(info.to_string());
            })
            .map_err(|e| e.to_string())?;
        self.inspection.result = Some(rx);
        Ok(())
    }

    pub fn take_inspection(&mut self) -> String {
        let Some(rx) = &self.inspection.result else {
            return json!({"check":{"status":"unknown","message":"检查已失效，请重新连接后再试"}})
                .to_string();
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return String::new(),
            Err(mpsc::TryRecvError::Disconnected) => {
                json!({"check":{"status":"unknown","message":"检查任务意外终止"}}).to_string()
            }
        };
        self.inspection.result = None;
        result
    }
}

fn exact<const N: usize>(
    read: &mut impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
    addr: u32,
) -> Result<[u8; N], String> {
    read(addr, N)?
        .try_into()
        .map_err(|_| format!("{addr:#010x} 读取不完整"))
}

// RM0090 DBGMCU_IDCODE + electronic signature. Never infer a memory map from
// the ELF alone or use a value edited after connection.
fn inspect(
    info: &mut Value,
    source: &str,
    elf: &str,
    mut read: impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
) -> Result<Value, String> {
    let device = info["device"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !["STM32F405", "STM32F407", "STM32F415", "STM32F417"]
        .iter()
        .any(|d| device.starts_with(d))
        || info["link"] == "multi"
    {
        return Err("当前目标或路由暂无可靠的只读地址表".into());
    }
    let id = u32::from_le_bytes(exact(&mut read, 0xe0042000)?);
    info["id"] = json!(format!("0x{:03X} · Rev 0x{:04X}", id & 0xfff, id >> 16));
    if id & 0xfff != 0x413 {
        return Err("Device ID 与连接配置不符，已跳过固件读取".into());
    }
    let cpuid = u32::from_le_bytes(exact(&mut read, 0xe000ed00)?);
    info["core"] = json!(match (cpuid >> 4) & 0xfff {
        0xc24 => "Cortex-M4".to_string(),
        _ => format!("CPUID {cpuid:#010X}"),
    });
    let kb = u16::from_le_bytes(exact(&mut read, 0x1fff7a22)?);
    if !matches!(kb, 512 | 1024) {
        return Err("无法确认 Flash 容量，已跳过固件读取".into());
    }
    info["flash"] = json!(format!("{kb} KiB"));
    info["uid"] = json!(exact::<12>(&mut read, 0x1fff7a10)
        .map(|bytes| bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| format!("{:08X}", u32::from_le_bytes(*word)))
            .collect::<Vec<_>>()
            .join(" "))
        .unwrap_or_else(|e| format!("读取失败 · {e}")));
    if elf.is_empty() {
        return Err("请先选择 ELF".into());
    }
    let base = Path::new(source).parent().unwrap_or_else(|| Path::new("."));
    let path = crate::project::resolve(base, elf);
    let before = crate::project::elf_signature(source, elf);
    if before.is_empty() || !path.is_file() {
        return Err("无法访问 ELF 文件".into());
    }
    let limit = 0x08000000 + u32::from(kb) * 1024;
    let result = crate::firmware::verify(&path, |addr, n| {
        if addr < 0x08000000 || addr >= limit || n > (limit - addr) as usize {
            return Err("片段超出目标 Flash 容量".into());
        }
        read(addr, n)
    });
    if before != crate::project::elf_signature(source, elf) {
        return Err("检查期间 ELF 已改变，请重新检查".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{ProbeOp, Stream};
    use std::time::{Duration, Instant};

    #[test]
    fn unknown_target_never_reads_flash_or_signature() {
        let mut info = json!({"device":"RP2040"});
        assert!(inspect(&mut info, "", "", |_, _| unreachable!()).is_err());
        info["device"] = json!("STM32F407IG");
        for id in [vec![0; 4], vec![0x13, 4]] {
            assert!(inspect(&mut info, "", "", |addr, n| {
                assert_eq!((addr, n), (0xe0042000, 4));
                Ok(id.clone())
            })
            .is_err());
        }
    }

    #[test]
    fn identity_without_elf_reports_unknown_and_does_not_guess_size() {
        for kb in [0u16, 512, 1024, 2048] {
            let mut info = json!({"device":"stm32f407ig"});
            let error = inspect(&mut info, "", "", |addr, _| {
                Ok(match addr {
                    0xe0042000 => 0x10016413u32.to_le_bytes().to_vec(),
                    0xe000ed00 => 0x410fc241u32.to_le_bytes().to_vec(),
                    0x1fff7a22 => kb.to_le_bytes().to_vec(),
                    0x1fff7a10 => (0..12).collect(),
                    _ => unreachable!(),
                })
            })
            .unwrap_err();
            assert_eq!(info["core"], "Cortex-M4");
            if matches!(kb, 512 | 1024) {
                assert_eq!(info["uid"], "03020100 07060504 0B0A0908");
                assert!(error.contains("ELF"));
            } else {
                assert!(error.contains("容量"));
                assert!(info["uid"].is_null());
            }
        }
    }

    #[test]
    fn delayed_inspection_does_not_survive_disconnect() {
        let (release, gate) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let stream = Stream::hardware_paced_with_start(
            |_| unreachable!(),
            move |op| {
                let ProbeOp::ReadMem { addr, reply, .. } = op else {
                    unreachable!()
                };
                tx.send(addr).unwrap();
                gate.recv_timeout(Duration::from_secs(3)).unwrap();
                let _ = reply.send(Ok(vec![0; 4]));
            },
            1.,
            false,
        );
        let mut rec = Recording::streaming(vec![], stream);
        rec.inspection = Session::new("STM32F407IG", "jlink:", 4000);
        rec.inspect_target("", "").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 0xe0042000);
        assert!(rec.inspect_target("", "").is_err());
        assert!(rec.take_inspection().is_empty());
        rec.disconnect_from_ui();
        release.send(()).unwrap();
        assert!(rec.take_inspection().contains("已失效"));
        assert!(rec.inspect_target("", "").is_err());
        let deadline = Instant::now() + Duration::from_secs(3);
        while rec.disconnect_pending() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(rec.finish_disconnect().is_empty());
    }

    #[test]
    #[ignore = "requires a single J-Link, running STM32F407IG and LIVEDEBUG_TEST_ELF"]
    fn live_target_readonly() {
        let elf = std::env::var("LIVEDEBUG_TEST_ELF").unwrap();
        let profile = json!({"profile":{"target":{"device":"STM32F407IG"},"watch":[
            {"manual":true,"addr":0x20000000,"name":"@ram","dtype":"u32"}
        ]},"symbols":[]});
        let mut rec = Recording::default();
        rec.set_prefer_hss(false);
        rec.connect_in_place("jlink:", &profile.to_string(), 4000, 0.5, true, true)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while rec.probe_startup() == "pending" && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        rec.inspect_target("", &elf).unwrap();
        let mut result = String::new();
        let start = Instant::now();
        while Instant::now() < deadline {
            let error = rec.pump();
            assert!(error.is_empty(), "{error}");
            if result.is_empty() {
                result = rec.take_inspection();
            }
            if !result.is_empty() && start.elapsed() >= Duration::from_secs(1) {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let hz = rec.rate();
        let q = rec.quality_summary();
        rec.disconnect_in_place();
        eprintln!(
            "SWD timing {} · late {} · dropped {}",
            q["interval_stats"], q["late_intervals"], q["queue_drops"]
        );
        assert_eq!(q["source"], "host");
        assert_eq!(q["period_ms"], 0.5);
        assert!(q["interval_stats"]["intervals"].as_u64().unwrap() > 0);
        let v: Value = serde_json::from_str(&result).unwrap();
        eprintln!(
            "ID {} Flash {} check {} · {:.1} Hz",
            v["id"], v["flash"], v["check"], hz
        );
        assert!(hz > 0.);
        assert!(matches!(
            v["check"]["status"].as_str(),
            Some("match" | "mismatch")
        ));
    }
}
