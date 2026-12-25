//! ARM Cortex-M HardFault / BusFault / MemManage / UsageFault decoder and ELF symbol correlator.
use crate::mcp::Code;
use serde_json::{json, Map, Value};
use std::path::Path;

pub const MOCK_SCENARIOS: &[(&str, &str)] = &[
    (
        "bfsr_preciserr",
        "BusFault · 精确数据总线访问错误 (PRECISERR + BFAR)",
    ),
    ("ufsr_divzero", "UsageFault · 整数除零异常 (DIVBYZERO)"),
    (
        "mmfsr_daccviol",
        "MemManage · MPU/只读区数据违例 (DACCVIOL + MMAR)",
    ),
    ("ufsr_undefinstr", "UsageFault · 未定义指令 / 跳飞 (UNDEFINSTR)"),
    (
        "impreciserr",
        "BusFault · 异步写缓冲不精确错误 (IMPRECISERR)",
    ),
    ("healthy", "正常运行状态 (无活跃 Fault)"),
];

struct BitDef {
    mask: u32,
    name: &'static str,
    title: &'static str,
    detail: &'static str,
}

const HFSR_BITS: &[BitDef] = &[
    BitDef {
        mask: 1 << 31,
        name: "DEBUGEVT",
        title: "调试事件引发 HardFault",
        detail: "由调试断点、观察点或向量捕获触发。",
    },
    BitDef {
        mask: 1 << 30,
        name: "FORCED",
        title: "异常强制升级为 HardFault",
        detail: "原属 MemManage / BusFault / UsageFault，因对应异常未使能或优先级受阻而升级为 HardFault，请重点查看下方 CFSR 细节。",
    },
    BitDef {
        mask: 1 << 1,
        name: "VECTTBL",
        title: "中断向量表取址总线错误",
        detail: "读取中断向量表时总线错误；常见于 SCB->VTOR 未对齐或 Bootloader 跳转未重置 VTOR。",
    },
];

const MMFSR_BITS: &[BitDef] = &[
    BitDef {
        mask: 1 << 0,
        name: "IACCVIOL",
        title: "指令访问违例",
        detail: "试图从禁止执行的内存区域取指（常见：空函数指针回调或栈被踩坏跳入 SRAM/NULL）。",
    },
    BitDef {
        mask: 1 << 1,
        name: "DACCVIOL",
        title: "数据访问违例",
        detail: "试图写入只读区域或违反 MPU 访问权限（请结合 MMFAR 检查目标地址）。",
    },
    BitDef {
        mask: 1 << 3,
        name: "MUNSTKERR",
        title: "异常返回出栈 MemManage 错误",
        detail: "退出异常时访问栈区触发 MPU 违例，常见于栈溢出或改坏 PSP/MSP。",
    },
    BitDef {
        mask: 1 << 4,
        name: "MSTKERR",
        title: "异常入栈 MemManage 错误",
        detail: "进入异常硬件压栈时发生 MPU 违例，高度怀疑 SP 栈指针溢出。",
    },
    BitDef {
        mask: 1 << 5,
        name: "MLSPERR",
        title: "FPU 惰性压栈 MemManage 错误",
        detail: "保存浮点上下文（S0–S15）时触发内存保护违例。",
    },
];

const BFSR_BITS: &[BitDef] = &[
    BitDef {
        mask: 1 << 0,
        name: "IBUSERR",
        title: "指令预取总线错误",
        detail: "从非法总线地址取指；常见于函数指针指向未映射区或 PC 被栈越界破坏。",
    },
    BitDef {
        mask: 1 << 1,
        name: "PRECISERR",
        title: "精确数据总线访问错误",
        detail: "同步精确总线错误，Stacked PC 即为直接出错指令；常见原因：外设未开 RCC 时钟或空/野指针解引用。",
    },
    BitDef {
        mask: 1 << 2,
        name: "IMPRECISERR",
        title: "不精确写缓冲总线错误",
        detail: "写缓冲异步延迟提交报错，出错指令常位于 Stacked PC 之前且 BFAR 无效；可置位 SCnSCB->ACTLR.DISDEFWBUF 精确定位。",
    },
    BitDef {
        mask: 1 << 3,
        name: "UNSTKERR",
        title: "异常返回出栈总线错误",
        detail: "异常返回恢复寄存器时访问无效 SRAM 地址。",
    },
    BitDef {
        mask: 1 << 4,
        name: "STKERR",
        title: "异常入栈总线错误",
        detail: "进入异常压栈时访问非法 SRAM，强烈提示 MSP/PSP 栈指针已溢出越出物理 RAM 边界。",
    },
    BitDef {
        mask: 1 << 5,
        name: "LSPERR",
        title: "FPU 惰性压栈总线错误",
        detail: "硬件惰性保存浮点上下文时发生总线访问错误。",
    },
];

const UFSR_BITS: &[BitDef] = &[
    BitDef {
        mask: 1 << 0,
        name: "UNDEFINSTR",
        title: "未定义指令",
        detail: "CPU 执行到非法指令编码；常见于 PC 跳入数据区或使用了内核未启用的指令集。",
    },
    BitDef {
        mask: 1 << 1,
        name: "INVSTATE",
        title: "非法 Thumb 状态 (EPSR.T=0)",
        detail: "Cortex-M 仅支持 Thumb 状态（地址 bit0 必须为 1）；常见于函数指针最低位被清 0。",
    },
    BitDef {
        mask: 1 << 2,
        name: "INVPC",
        title: "非法 PC / EXC_RETURN 值",
        detail: "异常返回时加载了无效的 EXC_RETURN 或损坏的栈内返回地址（常见局部数组越界踩栈）。",
    },
    BitDef {
        mask: 1 << 3,
        name: "NOCP",
        title: "协处理器未使能 (FPU 等)",
        detail: "执行了浮点指令但未在 SCB->CPACR 开启 CP10/CP11 全访问 (0xF << 20)。",
    },
    BitDef {
        mask: 1 << 8,
        name: "UNALIGNED",
        title: "非对齐内存访问",
        detail: "启用了 CCR.UNALIGN_TRP 且发生未对齐读取，或对未 4 字节对齐地址执行 LDM/STM/LDRD/STRD。",
    },
    BitDef {
        mask: 1 << 9,
        name: "DIVBYZERO",
        title: "整数除以零",
        detail: "启用了 CCR.DIV_0_TRP 且执行了除数为 0 的 SDIV/UDIV 运算。",
    },
];

fn vector_name(ipsr: u32) -> String {
    let n = ipsr & 0x1FF;
    match n {
        0 => "Thread 模式 (正常线程)".into(),
        1 => "Reset".into(),
        2 => "NMI".into(),
        3 => "HardFault".into(),
        4 => "MemManage".into(),
        5 => "BusFault".into(),
        6 => "UsageFault".into(),
        11 => "SVCall".into(),
        12 => "DebugMonitor".into(),
        14 => "PendSV".into(),
        15 => "SysTick".into(),
        16.. => format!("外部中断 IRQ#{} (异常号 {n})", n - 16),
        _ => format!("系统异常 #{n}"),
    }
}

fn address_hint(addr: u32) -> &'static str {
    if addr < 0x1000 {
        "接近 0x00000000（强烈怀疑 NULL 空指针 + 结构体成员偏移解引用）"
    } else if (0x0800_0000..0x1000_0000).contains(&addr) {
        "片上 Flash 只读代码区（常见误写只读 Flash 或 const 数据）"
    } else if (0x2000_0000..0x2410_0000).contains(&addr) {
        "片上 SRAM 区（检查数组越界、栈溢出或 MPU 保护区间）"
    } else if (0x4000_0000..0x6000_0000).contains(&addr) {
        "片上外设 MMIO 区（常见访问外设前未在 RCC 开启对应外设时钟）"
    } else if addr >= 0xE000_0000 {
        "Cortex-M 内核私有外设区 (PPB/SCB/NVIC)"
    } else {
        "未映射或保留地址区（野指针 / 未初始化指针 / 栈被破坏）"
    }
}

pub struct RawFaultContext {
    pub device: String,
    pub target_mode: String,
    pub core_regs: Map<String, Value>,
    pub scb_regs: Map<String, Value>,
    pub stacked_frame: Map<String, Value>,
    pub stack_source: String,
    pub stack_addr: Option<u32>,
    pub fpu_extended: bool,
}

fn resolve_code_addr(index: Option<&Code>, addr: u32) -> Value {
    let clean = addr & !1;
    let Some(idx) = index else {
        return json!({"addr": format!("0x{addr:08X}"), "display": format!("0x{clean:08X}")});
    };
    let mut loc = idx.resolve(addr as u64);
    let display = loc["formatted"]
        .as_str()
        .or_else(|| loc["display"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("0x{clean:08X}"));
    loc["display"] = json!(display);
    loc
}

pub fn decode_context(ctx: &RawFaultContext, code_index: Option<&Code>) -> Value {
    let reg = |map: &Map<String, Value>, k: &str| -> u32 {
        map.get(k).and_then(Value::as_u64).unwrap_or(0) as u32
    };
    let hfsr = reg(&ctx.scb_regs, "HFSR");
    let cfsr = reg(&ctx.scb_regs, "CFSR");
    let mmfsr = cfsr & 0xFF;
    let bfsr = (cfsr >> 8) & 0xFF;
    let ufsr = (cfsr >> 16) & 0xFFFF;
    let mmfar = reg(&ctx.scb_regs, "MMFAR");
    let bfar = reg(&ctx.scb_regs, "BFAR");
    let xpsr = reg(&ctx.core_regs, "xPSR");
    let pc = reg(&ctx.core_regs, "PC");
    let lr = reg(&ctx.core_regs, "LR");
    let ipsr = xpsr & 0x1FF;

    let mut findings = Vec::new();
    let mut scan = |reg_name: &str, val: u32, defs: &[BitDef]| {
        for d in defs {
            if (val & d.mask) != 0 {
                findings.push(json!({
                    "register": reg_name,
                    "bit_name": d.name,
                    "title": d.title,
                    "detail": d.detail,
                }));
            }
        }
    };
    scan("HFSR", hfsr, HFSR_BITS);
    scan("MMFSR", mmfsr, MMFSR_BITS);
    scan("BFSR", bfsr, BFSR_BITS);
    scan("UFSR", ufsr, UFSR_BITS);

    let in_fault = !findings.is_empty() || matches!(ipsr, 3..=6);
    let mmar_valid = (mmfsr & (1 << 7)) != 0;
    let bfar_valid = (bfsr & (1 << 7)) != 0;
    let (fault_addr_label, fault_addr, fault_addr_hint) = if bfar_valid {
        ("BFAR", Some(bfar), address_hint(bfar))
    } else if mmar_valid {
        ("MMFAR", Some(mmfar), address_hint(mmfar))
    } else {
        ("", None, "")
    };

    let stacked_pc = ctx
        .stacked_frame
        .get("PC")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let stacked_lr = ctx
        .stacked_frame
        .get("LR")
        .and_then(Value::as_u64)
        .map(|v| v as u32);

    let summary = if !in_fault {
        "未检测到活跃 HardFault / BusFault / MemManage / UsageFault，目标状态正常。".into()
    } else if let Some(first) = findings.iter().find(|f| f["bit_name"] != "FORCED").or_else(|| findings.first()) {
        format!(
            "检测到硬件异常：{} · {} ({})",
            first["register"].as_str().unwrap_or(""),
            first["title"].as_str().unwrap_or(""),
            first["bit_name"].as_str().unwrap_or("")
        )
    } else {
        format!("当前处于异常上下文：{}", vector_name(ipsr))
    };

    json!({
        "ok": true,
        "device": ctx.device,
        "target_mode": ctx.target_mode,
        "in_fault": in_fault,
        "summary": summary,
        "vect_name": vector_name(ipsr),
        "findings": findings,
        "fault_addr_label": fault_addr_label,
        "fault_addr": fault_addr.map(|a| format!("0x{a:08X}")),
        "fault_addr_hint": fault_addr_hint,
        "stack_source": ctx.stack_source,
        "stack_addr": ctx.stack_addr.map(|a| format!("0x{a:08X}")),
        "fpu_extended": ctx.fpu_extended,
        "core_regs": ctx.core_regs,
        "scb_regs": ctx.scb_regs,
        "stacked_frame": ctx.stacked_frame,
        "pc_loc": resolve_code_addr(code_index, pc),
        "lr_loc": resolve_code_addr(code_index, lr),
        "stacked_pc_loc": stacked_pc.map(|a| resolve_code_addr(code_index, a)),
        "stacked_lr_loc": stacked_lr.map(|a| resolve_code_addr(code_index, a)),
    })
}

pub fn mock_context(scenario: &str, device: &str) -> RawFaultContext {
    let mut core = Map::new();
    let mut scb = Map::new();
    let mut stacked = Map::new();
    let msp = 0x2001_FE00u32;
    let psp = 0x2001_F800u32;
    core.insert("MSP".into(), json!(msp));
    core.insert("PSP".into(), json!(psp));
    core.insert("PC".into(), json!(0x0800_0280u32));
    core.insert("LR".into(), json!(0xFFFF_FFF9u32));
    core.insert("SP".into(), json!(msp));
    core.insert("xPSR".into(), json!(0x0100_0003u32)); // HardFault

    let (hfsr, cfsr, bfar, mmfar, exc_lr, in_fault) = match scenario {
        "healthy" => (0u32, 0u32, 0u32, 0u32, 0x0800_0501u32, false),
        "ufsr_divzero" => (1 << 30, 1 << 25, 0, 0, 0xFFFF_FFF9, true),
        "mmfsr_daccviol" => (1 << 30, (1 << 1) | (1 << 7), 0, 0x0800_1200, 0xFFFF_FFFD, true),
        "ufsr_undefinstr" => (1 << 30, 1 << 16, 0, 0, 0xFFFF_FFF9, true),
        "impreciserr" => (1 << 30, 1 << 10, 0, 0, 0xFFFF_FFF9, true),
        _ => (1 << 30, (1 << 9) | (1 << 15), 0x4002_3800, 0, 0xFFFF_FFF9, true),
    };
    if !in_fault {
        core.insert("xPSR".into(), json!(0x0100_0000u32));
        core.insert("PC".into(), json!(0x0800_0624u32));
        core.insert("LR".into(), json!(exc_lr));
    } else {
        core.insert("LR".into(), json!(exc_lr));
        stacked.insert("R0".into(), json!(0x0000_0000u32));
        stacked.insert("R1".into(), json!(bfar.max(mmfar)));
        stacked.insert("R2".into(), json!(0x0000_0002u32));
        stacked.insert("R3".into(), json!(0x0000_0003u32));
        stacked.insert("R12".into(), json!(0x0000_0012u32));
        stacked.insert("LR".into(), json!(0x0800_0401u32));
        stacked.insert("PC".into(), json!(0x0800_0624u32));
        stacked.insert("xPSR".into(), json!(0x6100_0000u32));
    }
    scb.insert("HFSR".into(), json!(hfsr));
    scb.insert("CFSR".into(), json!(cfsr));
    scb.insert("MMFAR".into(), json!(mmfar));
    scb.insert("BFAR".into(), json!(bfar));
    scb.insert("SHCSR".into(), json!(0x0007_0000u32));

    let uses_psp = in_fault && (exc_lr & 0x4) != 0;
    let fpu_ext = in_fault && (exc_lr & 0x10) == 0;
    RawFaultContext {
        device: if device.is_empty() {
            "STM32F407IG".into()
        } else {
            device.into()
        },
        target_mode: "Mock 故障模拟".into(),
        core_regs: core,
        scb_regs: scb,
        stacked_frame: stacked,
        stack_source: if !in_fault {
            "N/A".into()
        } else if uses_psp {
            "PSP (线程栈)".into()
        } else {
            "MSP (主栈)".into()
        },
        stack_addr: in_fault.then_some(if uses_psp { psp } else { msp }),
        fpu_extended: fpu_ext,
    }
}

pub fn diagnose_demo(source: &str, elf_raw: &str, device: &str, scenario: &str) -> String {
    let code_idx = (!elf_raw.trim().is_empty()).then(|| {
        let base = Path::new(source).parent().unwrap_or_else(|| Path::new("."));
        let elf = crate::project::resolve(base, elf_raw.trim());
        let bytes = std::fs::read(&elf).ok()?;
        let file = object::File::parse(bytes.as_slice()).ok()?;
        let mut idx = Code::default();
        idx.load(&file);
        Some(idx)
    }).flatten();
    let ctx = mock_context(scenario, device);
    let mut report = decode_context(&ctx, code_idx.as_ref());
    report["scenarios"] = json!(MOCK_SCENARIOS
        .iter()
        .map(|(k, l)| json!({"id": k, "label": l}))
        .collect::<Vec<_>>());
    report.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_all_mock_fault_scenarios_accurately() {
        let r: Value =
            serde_json::from_str(&diagnose_demo("", "", "STM32F407IG", "bfsr_preciserr")).unwrap();
        assert_eq!(r["in_fault"], true);
        assert_eq!(r["fault_addr_label"], "BFAR");
        assert_eq!(r["fault_addr"], "0x40023800");
        assert!(r["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["bit_name"] == "PRECISERR"));

        let div: Value =
            serde_json::from_str(&diagnose_demo("", "", "STM32F407IG", "ufsr_divzero")).unwrap();
        assert!(div["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["bit_name"] == "DIVBYZERO"));

        let mm: Value =
            serde_json::from_str(&diagnose_demo("", "", "STM32F407IG", "mmfsr_daccviol")).unwrap();
        assert_eq!(mm["fault_addr_label"], "MMFAR");
        assert_eq!(mm["stack_source"], "PSP (线程栈)");

        let ok: Value =
            serde_json::from_str(&diagnose_demo("", "", "STM32F407IG", "healthy")).unwrap();
        assert_eq!(ok["in_fault"], false);
        assert!(ok["findings"].as_array().unwrap().is_empty());
    }
}
