use super::*;
use probe_rs::{
    config::Registry,
    probe::{list::Lister, DebugProbeSelector, WireProtocol},
    MemoryInterface, Permissions, Session,
};
struct Native(Session);
pub(super) fn open(kind: &str, target: &str, device: &str, speed: u32) -> R<Driver> {
    let selector = target
        .contains(':')
        .then(|| target.parse::<DebugProbeSelector>())
        .transpose()
        .map_err(err)?;
    let probes = Lister::new().list_all();
    let mut found = probes.iter().filter(|p| {
        let family = discovery::classify(
            &format!("{:04x}", p.vendor_id),
            &format!("{:04x}", p.product_id),
            &format!("{} {}", p.identifier, p.probe_type()),
        );
        (kind == "probe-rs" || family == Some(kind))
            && selector.as_ref().map_or_else(
                || target.is_empty() || p.serial_number.as_deref() == Some(target),
                |s| s.matches_probe(p),
            )
    });
    let info = found.next().ok_or("未找到匹配的 USB 探针")?;
    if found.next().is_some() {
        return Err("请指定唯一的探针序列号".into());
    }
    let registry = Registry::from_builtin_families();
    let chip = discovery::resolve_probe_rs_chip(device)
        .iter()
        .find_map(|c| registry.get_target_by_name(c).ok())
        .ok_or_else(|| format!("probe-rs 不支持芯片 {device}"))?;
    let mut probe = info.open().map_err(err)?;
    probe.select_protocol(WireProtocol::Swd).map_err(err)?;
    probe.set_speed(speed).map_err(err)?;
    Ok(Box::new(Native(
        probe
            .attach_with_registry(chip, Permissions::default(), &registry)
            .map_err(err)?,
    )))
}
impl Backend for Native {
    fn read(&mut self, a: u32, b: &mut [u8]) -> R<()> {
        self.0.core(0).map_err(err)?.read(a.into(), b).map_err(err)
    }
    fn write(&mut self, a: u32, b: &[u8]) -> R<()> {
        self.0.core(0).map_err(err)?.write(a.into(), b).map_err(err)
    }
    fn halt(&mut self) -> R<()> {
        self.0
            .core(0)
            .map_err(err)?
            .halt(Duration::from_secs(1))
            .map(drop)
            .map_err(err)
    }
    fn resume(&mut self) -> R<()> {
        self.0.core(0).map_err(err)?.run().map_err(err)
    }
    fn reset(&mut self, h: bool) -> R<()> {
        let mut core = self.0.core(0).map_err(err)?;
        if h {
            core.reset_and_halt(Duration::from_secs(1))
                .map(drop)
                .map_err(err)
        } else {
            core.reset().map_err(err)
        }
    }
}
