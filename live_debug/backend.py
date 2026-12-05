"""Memory backends: Mock (offline), J-Link SWD block-coalescing, and J-Link HSS."""

from __future__ import annotations

import ctypes
import math
import random
import struct
import threading
import time
from dataclasses import dataclass, field
from typing import Protocol, Sequence

_FMT = {
    "u8": "B",
    "i8": "b",
    "u16": "H",
    "i16": "h",
    "u32": "I",
    "i32": "i",
    "u64": "Q",
    "i64": "q",
    "f32": "f",
    "f64": "d",
}
_SIZES = {
    "u8": 1,
    "i8": 1,
    "u16": 2,
    "i16": 2,
    "u32": 4,
    "i32": 4,
    "u64": 8,
    "i64": 8,
    "f32": 4,
    "f64": 8,
}


@dataclass
class Var:
    name: str
    addr: int
    size: int
    dtype: str = "f32"
    count: int = 1
    is_struct: bool = False
    layout: object | None = None  # TypeNode for expandable array/struct

    @property
    def elem_size(self) -> int:
        return _SIZES.get(self.dtype, 1)

    @property
    def total_bytes(self) -> int:
        if self.is_struct or self.dtype not in _SIZES:
            return self.size
        return self.elem_size * self.count


def pack_value(var: Var, values) -> bytes:
    """Pack a scalar or sequence of numbers into bytes."""
    if not isinstance(values, (list, tuple)):
        values = [values]
    fmt = "<" + _FMT[var.dtype] * len(values)
    return struct.pack(fmt, *values)


def unpack_value(var: Var, data: bytes) -> list:
    n = min(len(data) // var.elem_size, var.count)
    if n == 0:
        return []
    fmt = "<" + _FMT[var.dtype] * n
    return list(struct.unpack(fmt, data[: n * var.elem_size]))


def format_values(values, compact: bool = False, float_sig: int = 7) -> str:
    if not values:
        return ""
    sig = max(4, min(15, int(float_sig)))
    fmt = lambda v: f"{v:.{sig}g}" if isinstance(v, float) else str(v)  # noqa: E731
    if len(values) == 1:
        return fmt(values[0])
    if compact and len(values) > 3:
        # 监视表紧凑预览：前 3 个分量 + …（历史数据窗口/CSV 仍为全量）
        return "[" + ", ".join(fmt(v) for v in values[:3]) + ", …]"
    return "[" + ", ".join(fmt(v) for v in values) + "]"


@dataclass
class ReadRegion:
    """Coalesced contiguous memory block read covering one or more variables."""

    addr: int
    size: int
    slices: list[tuple[Var, int]] = field(default_factory=list)


def _is_side_effect_free_mem(addr: int, size: int) -> bool:
    """Return True when bridging small gaps inside [addr, addr + size) cannot trigger MMIO side effects."""
    end = addr + max(0, size)
    # ARM Cortex-M Flash/ITCM/DTCM/CCM (0x0000_0000..0x1FFF_FFFF) & SRAM (0x2000_0000..0x3FFF_FFFF)
    # and external RAM (0x6000_0000..0x9FFF_FFFF) have side-effect-free reads.
    # Peripheral (0x4000_0000..0x5FFF_FFFF) & System/PPB (0xE000_0000..0xFFFF_FFFF) must NEVER bridge gaps.
    return (0 <= addr and end <= 0x4000_0000) or (0x6000_0000 <= addr and end <= 0xA000_0000)


def coalesce_read_regions(
    vars_list: Sequence[Var],
    max_gap: int = 32,
    max_block_bytes: int = 1024,
) -> list[ReadRegion]:
    """Merge nearby/overlapping Var reads into contiguous ReadRegions.

    Zero-gap (overlapping or strictly adjacent) ranges merge everywhere; small nonzero gaps
    only merge inside side-effect-free RAM/Flash within the same 4 KiB page.
    """
    valid = [v for v in vars_list if v.total_bytes > 0]
    if not valid:
        return []
    ordered = sorted(valid, key=lambda v: (v.addr, -v.total_bytes))
    regions: list[ReadRegion] = []
    cur = ReadRegion(addr=ordered[0].addr, size=ordered[0].total_bytes, slices=[(ordered[0], 0)])

    for var in ordered[1:]:
        cur_end = cur.addr + cur.size
        v_end = var.addr + var.total_bytes
        gap = var.addr - cur_end
        new_end = max(cur_end, v_end)
        new_size = new_end - cur.addr

        can_merge = False
        if new_size <= max_block_bytes:
            if gap <= 0:
                can_merge = True
            elif (
                gap <= max_gap
                and _is_side_effect_free_mem(cur.addr, new_size)
                and ((cur_end - 1) >> 12) == ((v_end - 1) >> 12)
            ):
                can_merge = True

        if can_merge:
            cur.size = new_size
            cur.slices.append((var, var.addr - cur.addr))
        else:
            regions.append(cur)
            cur = ReadRegion(addr=var.addr, size=var.total_bytes, slices=[(var, 0)])

    regions.append(cur)
    return regions


JLINK_HSS_FLAG_TIMESTAMP_US = 1


class _HssMemBlockDesc(ctypes.Structure):
    """Official SEGGER 16-byte JLINK_HSS_MEM_BLOCK_DESC layout."""

    _fields_ = [
        ("Addr", ctypes.c_uint32),
        ("NumBytes", ctypes.c_uint32),
        ("Flags", ctypes.c_uint32),
        ("Dummy", ctypes.c_uint32),
    ]


class _HssCaps(ctypes.Structure):
    """Official SEGGER 32-byte JLINK_HSS_CAPS layout."""

    _fields_ = [
        ("MaxBlocks", ctypes.c_uint32),
        ("MaxFreq", ctypes.c_uint32),
        ("Caps", ctypes.c_uint32),
        ("aDummy", ctypes.c_uint32 * 5),
    ]


def _hss_error_text(rc: int) -> str:
    return {
        -1: "J-Link HSS 未知错误",
        -2: "J-Link 探针侧缓冲分配失败",
        -3: "观测内存块数量超过探针 HSS 上限",
        -4: "当前探针或目标不支持 HSS 模式",
    }.get(int(rc), f"JLINK_HSS 返回错误码 {rc}")


class Backend(Protocol):
    def connect(self, mode: str = "attach") -> bool: ...
    def disconnect(self) -> None: ...
    def read(self, addr: int, size: int) -> bytes: ...
    def write(self, addr: int, data: bytes) -> None: ...
    def tick(self) -> None: ...
    def halt_core(self) -> tuple[bool, str]: ...
    def resume_core(self) -> bool: ...
    def is_halted(self) -> bool: ...
    @property
    def connected(self) -> bool: ...


class MockBackend:
    """Offline backend with a rotating quaternion and moving joints.

    Useful for developing the GUI without hardware.  Symbol addresses are
    fabricated small integers; symbols are registered via ``add_symbol``.
    """

    def __init__(self) -> None:
        self._mem: dict[int, bytearray] = {}
        self._vars: dict[str, Var] = {}
        self._t0 = time.monotonic()
        self._connected = False
        self._halted = False
        self._halt_t: float | None = None
        self._seed_symbols()

    def _seed_symbols(self) -> None:
        specs = [
            ("imu_quat", "f32", 4),
            ("joint_q", "f32", 6),
            ("joint_dq", "f32", 6),
            ("target_pos", "f32", 3),
            ("counter", "u32", 1),
            ("kp_pos", "f32", 1),
            ("euler_xyz", "f32", 3),
            ("rpy_x", "f32", 1),
            ("rpy_y", "f32", 1),
            ("rpy_z", "f32", 1),
            ("pos_x", "f32", 1),
            ("pos_y", "f32", 1),
            ("pos_z", "f32", 1),
        ]
        for i, (name, dtype, count) in enumerate(specs):
            self.add_symbol(name, 0x2000_0000 + i * 64, dtype, count)
        extra_wave_specs = [
            "sin_5hz",
            "sin_15hz",
            "cos_15hz",
            "sin_40hz",
            "mix_dual",
            "mix_triple",
            "am_mod",
            "square_wave",
            "triangle_wave",
            "sawtooth_wave",
            "pwm_pulse",
            "step_damped",
            "white_noise",
        ]
        for k, nm in enumerate(extra_wave_specs):
            self.add_symbol(nm, 0x2000_0440 + k * 64, "f32", 1)
        # a mock struct + nested array so tree expansion can be demoed offline
        self._seed_demo_struct()

    def _seed_demo_struct(self) -> None:
        from .elfsyms import TypeNode

        f32 = TypeNode("base", "float", 4, dtype="f32")
        u8 = TypeNode("base", "unsigned char", 1, dtype="u8")
        vec3 = TypeNode("array", "float[3]", 12, elem=f32, count=3)
        pid = TypeNode(
            "struct", "demo_pid", 32,
            members=[("Kp", 0, f32), ("Ki", 4, f32), ("Kd", 8, f32),
                     ("err", 12, f32), ("mode", 16, u8), ("out", 20, vec3)],
        )
        var = Var("demo_pid", 0x2000_03C0, 32, "struct", 1, is_struct=True, layout=pid)
        self._vars[var.name] = var
        self._mem[var.addr] = bytearray(var.size)
        self.write(var.addr, pack_value(Var("_", var.addr, 4, "f32", 1), [1.2]))
        self.write(var.addr + 4, pack_value(Var("_", var.addr + 4, 4, "f32", 1), [0.5]))
        self.write(var.addr + 8, pack_value(Var("_", var.addr + 8, 4, "f32", 1), [0.1]))
        self.write(var.addr + 12, pack_value(Var("_", var.addr + 12, 4, "f32", 1), [0.7]))
        self.write(var.addr + 16, pack_value(Var("_", var.addr + 16, 1, "u8", 1), [2]))
        self.write(var.addr + 20, pack_value(Var("_", var.addr + 20, 4, "f32", 3), [0.3, -0.2, 0.4]))

    def add_symbol(self, name: str, addr: int, dtype: str, count: int) -> None:
        var = Var(name, addr, count * _SIZES[dtype], dtype, count)
        self._vars[name] = var
        self._mem[addr] = bytearray(var.total_bytes)

    @property
    def symbols(self) -> dict[str, Var]:
        return self._vars

    @property
    def connected(self) -> bool:
        return self._connected

    def connect(self, mode: str = "attach") -> bool:
        self._connected = True
        self._halted = False
        self._halt_t = None
        self._t0 = time.monotonic()
        return True

    def disconnect(self) -> None:
        self._connected = False
        self._halted = False
        self._halt_t = None

    def reset_clock(self) -> None:
        self._t0 = time.monotonic()
        self._halted = False
        self._halt_t = None

    def halt_core(self) -> tuple[bool, str]:
        if not self._connected:
            raise RuntimeError("Mock 未连接")
        if not self._halted:
            self._halt_t = max(0.0, time.monotonic() - self._t0)
            self._halted = True
        return True, f"t={self._halt_t or 0.0:.3f}s"

    def resume_core(self) -> bool:
        if not self._connected:
            return False
        if self._halted:
            if self._halt_t is not None:
                self._t0 = time.monotonic() - self._halt_t
            self._halted = False
            self._halt_t = None
        return True

    def is_halted(self) -> bool:
        return bool(self._halted)

    def tick(self) -> None:
        if self._halted:
            return
        t = time.monotonic() - self._t0
        quat = self._vars.get("imu_quat")
        if quat is not None:
            a = 0.5 * t
            qw = math.cos(a)
            qx = 0.3 * math.sin(0.7 * t)
            qy = 0.2 * math.cos(0.9 * t)
            qz = math.sin(a)
            norm = math.sqrt(qw * qw + qx * qx + qy * qy + qz * qz)
            struct.pack_into("<4f", self._mem[quat.addr], 0, qw / norm, qx / norm, qy / norm, qz / norm)

        joint = self._vars.get("joint_q")
        if joint is not None:
            base = (0.0, 0.7854, 1.0472, 0.0, 1.3090, 0.0)
            struct.pack_into("<6f", self._mem[joint.addr], 0, *(base[i] + 0.15 * math.sin(0.8 * t + i) for i in range(6)))

        jdq = self._vars.get("joint_dq")
        if jdq is not None:
            struct.pack_into("<6f", self._mem[jdq.addr], 0, *(0.12 * math.cos(0.8 * t + i) for i in range(6)))

        tp = self._vars.get("target_pos")
        if tp is not None:
            struct.pack_into("<3f", self._mem[tp.addr], 0, 0.55, 0.1 * math.sin(t), 0.60)

        eu = self._vars.get("euler_xyz")
        if eu is not None:
            struct.pack_into("<3f", self._mem[eu.addr], 0, 20.0 * math.sin(0.6 * t), 15.0 * math.cos(0.8 * t), 25.0 * math.sin(0.4 * t))
        for nm, val in (("rpy_x", 20.0 * math.sin(0.6 * t)),
                        ("rpy_y", 15.0 * math.cos(0.8 * t)),
                        ("rpy_z", 25.0 * math.sin(0.4 * t)),
                        ("pos_x", 0.4 * math.sin(0.5 * t)),
                        ("pos_y", 0.3 * math.cos(0.7 * t)),
                        ("pos_z", 0.2 * math.sin(0.9 * t))):
            rv = self._vars.get(nm)
            if rv is not None:
                struct.pack_into("<f", self._mem[rv.addr], 0, val)

        counter = self._vars.get("counter")
        if counter is not None:
            struct.pack_into("<I", self._mem[counter.addr], 0, int(t * 100) % (2**32 - 1))

        # Multi-frequency sines, multi-tone superpositions & classic test waveforms
        tau = 2.0 * math.pi
        ph10 = (t * 10.0) % 1.0
        ph12 = (t * 12.0) % 1.0
        duty = 0.5 + 0.30 * math.sin(tau * 0.4 * t)
        t_step = t % 2.0
        step_resp = 1.0 - math.exp(-3.2 * t_step) * math.cos(tau * 6.0 * t_step)
        wave_vals = {
            "sin_5hz": math.sin(tau * 5.0 * t),
            "sin_15hz": math.sin(tau * 15.0 * t),
            "cos_15hz": math.cos(tau * 15.0 * t),
            "sin_40hz": math.sin(tau * 40.0 * t),
            "mix_dual": math.sin(tau * 8.0 * t) + 0.65 * math.sin(tau * 32.0 * t),
            "mix_triple": (
                math.sin(tau * 5.0 * t)
                + 0.72 * math.sin(tau * 20.0 * t)
                + 0.48 * math.sin(tau * 55.0 * t)
            ),
            "am_mod": 0.5 * (1.0 + 0.7 * math.cos(tau * 3.0 * t)) * math.sin(tau * 30.0 * t),
            "square_wave": 1.0 if ph10 < 0.5 else -1.0,
            "triangle_wave": (4.0 * ph10 - 1.0) if ph10 < 0.5 else (3.0 - 4.0 * ph10),
            "sawtooth_wave": 2.0 * ph10 - 1.0,
            "pwm_pulse": 1.0 if ph12 < duty else 0.0,
            "step_damped": step_resp,
            "white_noise": random.gauss(0.0, 0.35),
        }
        for nm, val in wave_vals.items():
            rv = self._vars.get(nm)
            if rv is not None:
                struct.pack_into("<f", self._mem[rv.addr], 0, val)

    def read(self, addr: int, size: int) -> bytes:
        buf = self._mem.get(addr)
        if buf is not None and len(buf) >= size:
            return bytes(buf[:size])
        for a, b in self._mem.items():
            if a <= addr and addr + size <= a + len(b):
                off = addr - a
                return bytes(b[off : off + size])
        # Coalesced ReadRegion may span multiple nearby seeded symbols
        out = bytearray(size)
        for a, b in self._mem.items():
            ov_lo = max(addr, a)
            ov_hi = min(addr + size, a + len(b))
            if ov_hi > ov_lo:
                out[ov_lo - addr : ov_hi - addr] = b[ov_lo - a : ov_hi - a]
        return bytes(out)

    def read_regions(self, regions: Sequence[ReadRegion]) -> dict[int, bytes]:
        return {id(r): self.read(r.addr, r.size) for r in regions}

    def write(self, addr: int, data: bytes) -> None:
        buf = self._mem.get(addr)
        if buf is None:
            buf = bytearray(len(data))
            self._mem[addr] = buf
        buf[: len(data)] = data


class JLinkBackend:
    """J-Link backend supporting coalesced SWD block reads and native JLINK_HSS."""

    def __init__(self, device: str = "STM32F407IG", speed_khz: int = 4000, tif: str = "SWD") -> None:
        self.device = device
        self.speed_khz = speed_khz
        self.tif = tif
        self._jlink = None
        self._connected = False
        self._probe = ""
        self._io_lock = threading.RLock()
        self._hss_active = False
        self._hss_blocks: list[tuple[int, int]] = []
        self._hss_stride = 0
        self._hss_remainder = b""
        self._hss_prev_ts_us: int | None = None
        self._hss_ts_accum_us = 0
        self._hss_t_anchor = 0.0
        self._hss_period_us = 500
        self._hss_last_progress_mono = 0.0
        self._hss_glitch_count = 0
        self._hss_read_buf = None
        self._hss_read_buf_size = 0
        self._hss_proto_dll_id: int | None = None

    @property
    def connected(self) -> bool:
        return self._connected

    @property
    def probe_info(self) -> str:
        return self._probe

    @property
    def hss_active(self) -> bool:
        return self._hss_active

    @property
    def hss_glitch_count(self) -> int:
        return self._hss_glitch_count

    def _emu_max_mem_block_unlocked(self) -> int | None:
        dll = self._raw_dll()
        fn = getattr(dll, "JLINKARM_EMU_GetMaxMemBlock", None) if dll is not None else None
        if callable(fn):
            try:
                if isinstance(dll, ctypes.CDLL):
                    fn.argtypes = []
                    fn.restype = ctypes.c_int
                val = int(fn())
                return val if val >= 0 else None
            except Exception:  # noqa: BLE001
                return None
        return None

    def connect(self, mode: str = "attach") -> bool:
        """mode: download = 连接后复位运行；attach = 只连接，不复位目标。"""
        import pylink

        with self._io_lock:
            self._jlink = pylink.JLink()
            try:
                self._jlink.open()
            except Exception as exc:
                raise RuntimeError(
                    "找不到 J-Link 探针：请确认 J-Link 已用 USB 线插入电脑，且已安装 "
                    "SEGGER J-Link 软件包（终端里 JLinkExe 能运行）。\n"
                    f"原始错误: {exc}"
                ) from exc

            try:
                self._probe = f"SN {self._jlink.serial_number}, HW V{self._jlink.hardware_version}"
            except Exception:
                self._probe = "已识别"

            try:
                tif = getattr(pylink.enums.JLinkInterfaces, self.tif.upper(), pylink.enums.JLinkInterfaces.SWD)
                self._jlink.set_tif(tif)
                self._jlink.set_speed(self.speed_khz)
                self._jlink.connect(self.device)
            except Exception as exc:
                try:
                    vt = float(self._jlink.hardware_status.VTarget)
                    vt_txt = f"目标板电压 VTref = {vt / 1000:.2f} V（说明 VTref 线已接、板子已上电）"
                except Exception:
                    vt_txt = "未读到目标板电压 VTref（VTref 线未接或板子没上电）"
                mem_hint = ""
                low_mem = False
                max_blk = self._emu_max_mem_block_unlocked()
                if (max_blk is not None and max_blk < 1024) or ("low on memory" in str(exc).lower()):
                    low_mem = True
                    mem_hint = (
                        f"⚠ J-Link 探针固件剩余堆内存过低 (GetMaxMemBlock={max_blk if max_blk is not None else '?'})，"
                        "请拔插 J-Link USB 线重启探针后再连接！\n"
                    )
                _ = low_mem
                raise RuntimeError(
                    f"J-Link 探针正常（{self._probe}），但连不上目标芯片。\n"
                    f"填写的器件名: {self.device}\n{vt_txt}\n{mem_hint}"
                    "请按顺序检查：\n"
                    "1) SWDIO 接 PA13、SWCLK 接 PA14、GND 共地，杜邦线接触良好；\n"
                    "2) 目标板已上电；\n"
                    "3) 器件名与芯片一致（本项目 .ioc 显示 STM32F407I(E-G)Hx，建议填 STM32F407IG）；\n"
                    "4) 固件若禁用了 SWD 引脚或芯片被复位卡死，按住板子复位键再点连接；\n"
                    "5) 用 JLinkExe 输入 connect 看完整报错（KB: https://kb.segger.com/J-Link_Troubleshooting）。\n"
                    f"原始错误: {exc}"
                ) from exc

            if mode == "download":
                try:
                    self._jlink.reset(halt=False)
                    if self._jlink.halted():
                        self._jlink.restart()
                except Exception as exc:
                    self.disconnect()
                    raise RuntimeError(f"J-Link 复位并运行目标芯片失败: {exc}") from exc

            self._connected = True
            return True

    def disconnect(self) -> None:
        with self._io_lock:
            self.hss_stop()
            if self._jlink is not None:
                try:
                    self._jlink.close()
                finally:
                    self._connected = False
                    self._jlink = None
                    self._hss_proto_dll_id = None

    def tick(self) -> None:
        pass

    def halt_core(self) -> tuple[bool, str]:
        """Halt the MCU core directly via J-Link (equivalent to STM32CubeIDE Suspend)."""
        with self._io_lock:
            if not self._connected or self._jlink is None:
                raise RuntimeError("J-Link 未连接")
            self.hss_stop()
            halt_fn = getattr(self._jlink, "halt", None)
            if callable(halt_fn):
                halt_fn()
            pc_info = ""
            reg_fn = getattr(self._jlink, "register_read", None)
            if callable(reg_fn):
                try:
                    pc = int(reg_fn(15))
                    pc_info = f"PC=0x{pc & 0xFFFFFFFF:08X}"
                except Exception:  # noqa: BLE001
                    pc_info = ""
            return True, pc_info

    def resume_core(self) -> bool:
        """Resume halted MCU core execution via J-Link Go/Restart."""
        with self._io_lock:
            if not self._connected or self._jlink is None:
                return False
            restart_fn = getattr(self._jlink, "restart", None)
            if callable(restart_fn):
                halted_fn = getattr(self._jlink, "halted", None)
                if not callable(halted_fn) or halted_fn():
                    restart_fn()
            return True

    def is_halted(self) -> bool:
        with self._io_lock:
            if not self._connected or self._jlink is None:
                return False
            halted_fn = getattr(self._jlink, "halted", None)
            if callable(halted_fn):
                try:
                    return bool(halted_fn())
                except Exception:  # noqa: BLE001
                    return False
            return False

    def _raw_dll(self):
        if self._jlink is None:
            return None
        dll = getattr(self._jlink, "_dll", None)
        if dll is None:
            return None
        if isinstance(dll, ctypes.CDLL) or getattr(self._jlink, "_hss_fake_dll", False):
            return dll
        return None

    def _ensure_hss_protos(self, dll) -> bool:
        for fn in ("JLINK_HSS_GetCaps", "JLINK_HSS_Start", "JLINK_HSS_Stop", "JLINK_HSS_Read"):
            if not callable(getattr(dll, fn, None)):
                return False
        if isinstance(dll, ctypes.CDLL) and self._hss_proto_dll_id != id(dll):
            dll.JLINK_HSS_GetCaps.argtypes = [ctypes.POINTER(_HssCaps)]
            dll.JLINK_HSS_GetCaps.restype = ctypes.c_int
            dll.JLINK_HSS_Start.argtypes = [
                ctypes.POINTER(_HssMemBlockDesc),
                ctypes.c_int,
                ctypes.c_int,
                ctypes.c_int,
            ]
            dll.JLINK_HSS_Start.restype = ctypes.c_int
            dll.JLINK_HSS_Stop.argtypes = []
            dll.JLINK_HSS_Stop.restype = ctypes.c_int
            dll.JLINK_HSS_Read.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
            dll.JLINK_HSS_Read.restype = ctypes.c_int
            self._hss_proto_dll_id = id(dll)
        return True

    def hss_get_caps(self) -> dict | None:
        """Query J-Link probe HSS capabilities; return None if unavailable."""
        with self._io_lock:
            dll = self._raw_dll()
            if dll is None or not self._ensure_hss_protos(dll):
                return None
            caps = _HssCaps()
            try:
                rc = int(dll.JLINK_HSS_GetCaps(ctypes.byref(caps)))
            except Exception:  # noqa: BLE001
                return None
            if rc < 0:
                return None
            max_blocks = int(caps.MaxBlocks)
            # Some older DLLs return 0 here; defer actual limit check to JLINK_HSS_Start
            return {
                "max_blocks": max_blocks if 1 <= max_blocks <= 128 else 16,
                "max_freq": int(caps.MaxFreq),
                "caps": int(caps.Caps),
            }

    def hss_start(self, blocks: Sequence[tuple[int, int]], period_us: int, t_anchor: float = 0.0) -> tuple[bool, str]:
        """Start J-Link hardware high-speed sampling with 16-byte descriptors."""
        if not blocks:
            return False, "无采样地址块"
        with self._io_lock:
            if not self._connected or self._jlink is None:
                return False, "J-Link 未连接"
            dll = self._raw_dll()
            if dll is None or not self._ensure_hss_protos(dll):
                return False, "当前驱动未暴露 JLINK_HSS 接口"
            self.hss_stop()
            max_mem = self._emu_max_mem_block_unlocked()
            if max_mem is not None and max_mem < 4096:
                return False, f"J-Link 探针可用内存不足 ({max_mem} B)，已改用 SWD 块合并轮询"
            n = len(blocks)
            descs = (_HssMemBlockDesc * n)()
            total_payload = 0
            norm_blocks: list[tuple[int, int]] = []
            for i, (addr, sz) in enumerate(blocks):
                descs[i].Addr = int(addr) & 0xFFFFFFFF
                descs[i].NumBytes = int(sz) & 0xFFFFFFFF
                descs[i].Flags = 0
                descs[i].Dummy = 0
                total_payload += int(sz)
                norm_blocks.append((int(addr), int(sz)))
            period = max(10, int(period_us))
            try:
                rc = int(dll.JLINK_HSS_Start(descs, n, period, JLINK_HSS_FLAG_TIMESTAMP_US))
            except Exception as exc:  # noqa: BLE001
                return False, f"JLINK_HSS_Start 异常: {exc}"
            if rc < 0:
                return False, _hss_error_text(rc)
            self._hss_blocks = norm_blocks
            self._hss_stride = 4 + total_payload
            self._hss_remainder = b""
            self._hss_prev_ts_us = None
            self._hss_ts_accum_us = 0
            self._hss_t_anchor = float(t_anchor)
            self._hss_period_us = period
            self._hss_last_progress_mono = time.monotonic()
            self._hss_glitch_count = 0
            need_buf = max(8192, self._hss_stride * 512)
            if self._hss_read_buf is None or self._hss_read_buf_size < need_buf:
                self._hss_read_buf = (ctypes.c_ubyte * need_buf)()
                self._hss_read_buf_size = need_buf
            self._hss_active = True
            return True, ""

    def hss_read(self) -> list[tuple[float, list[bytes]]]:
        """Drain buffered HSS samples into [(timestamp_sec, [block_bytes, ...]), ...]."""
        with self._io_lock:
            if not self._hss_active:
                return []
            dll = self._raw_dll()
            if dll is None:
                raise RuntimeError("J-Link HSS DLL unavailable")
            stride = self._hss_stride
            if stride <= 4:
                return []
            buf = self._hss_read_buf
            nbytes = int(dll.JLINK_HSS_Read(buf, self._hss_read_buf_size))
            if nbytes < 0:
                raise RuntimeError(_hss_error_text(nbytes))
            if nbytes == 0 and not self._hss_remainder:
                return []
            raw = self._hss_remainder + (bytes(buf[:nbytes]) if nbytes > 0 else b"")
            full_len = (len(raw) // stride) * stride
            self._hss_remainder = raw[full_len:]
            if full_len == 0:
                return []

            out: list[tuple[float, list[bytes]]] = []
            blocks = self._hss_blocks
            now_mono = time.monotonic()
            wall_step_us = int(max(0.0, now_mono - self._hss_last_progress_mono) * 1_000_000)
            wall_budget_us = max(60_000_000, wall_step_us + 5_000_000)
            step_fallback_us = max(1, int(self._hss_period_us))
            # Allow offline/burst unit batches up to 50ms, while catching probe firmware 53ms-498ms timer skips
            max_plausible_skip_us = max(50_000, step_fallback_us * 8, wall_step_us + 40_000)
            for off in range(0, full_len, stride):
                ts_u32 = struct.unpack_from("<I", raw, off)[0]
                if self._hss_prev_ts_us is None:
                    self._hss_prev_ts_us = ts_u32
                    self._hss_ts_accum_us = 0
                    self._hss_last_progress_mono = now_mono
                else:
                    raw_delta = (ts_u32 - self._hss_prev_ts_us) & 0xFFFFFFFF
                    if raw_delta >= 0x80000000 or raw_delta > wall_budget_us or raw_delta > max_plausible_skip_us:
                        # Backward jitter, counter reset, or probe timer skip ahead of wall clock: step smoothly
                        if raw_delta > max_plausible_skip_us and raw_delta < 0x80000000:
                            self._hss_glitch_count += 1
                        self._hss_ts_accum_us += step_fallback_us
                        self._hss_prev_ts_us = ts_u32
                        self._hss_last_progress_mono = now_mono
                    elif raw_delta == 0:
                        # Same-ms SW-HSS bursts resolve within a few ms; synthesize cadence only after prolonged stall
                        if (now_mono - self._hss_last_progress_mono) >= 0.05:
                            self._hss_ts_accum_us += step_fallback_us
                    else:
                        self._hss_ts_accum_us += raw_delta
                        self._hss_prev_ts_us = ts_u32
                        self._hss_last_progress_mono = now_mono
                t_sec = self._hss_t_anchor + self._hss_ts_accum_us * 1e-6
                pos = off + 4
                parts: list[bytes] = []
                for _addr, bsz in blocks:
                    parts.append(raw[pos : pos + bsz])
                    pos += bsz
                out.append((t_sec, parts))
            return out

    def hss_stop(self) -> None:
        with self._io_lock:
            was = self._hss_active
            self._hss_active = False
            self._hss_blocks = []
            self._hss_remainder = b""
            if was:
                dll = self._raw_dll()
                if dll is not None and callable(getattr(dll, "JLINK_HSS_Stop", None)):
                    try:
                        dll.JLINK_HSS_Stop()
                    except Exception:  # noqa: BLE001
                        pass

    def _read_unlocked(self, addr: int, size: int) -> bytes:
        if self._jlink is None:
            raise RuntimeError("J-Link not connected")
        if size <= 0:
            return b""
        dll = self._raw_dll()
        if isinstance(dll, ctypes.CDLL) and callable(getattr(dll, "JLINKARM_ReadMemEx", None)):
            if _is_side_effect_free_mem(addr, size):
                a0 = int(addr) & ~3
                end0 = (int(addr) + int(size) + 3) & ~3
                sz0 = end0 - a0
                if sz0 > 0 and _is_side_effect_free_mem(a0, sz0):
                    buf = (ctypes.c_ubyte * sz0)()
                    rc = int(dll.JLINKARM_ReadMemEx(a0, sz0, buf, 4))
                    if rc >= sz0:
                        off = int(addr) - a0
                        return bytes(buf[off : off + int(size)])
            buf = (ctypes.c_ubyte * size)()
            rc = int(dll.JLINKARM_ReadMemEx(int(addr), int(size), buf, 0))
            if rc >= size:
                return bytes(buf[:size])
            if rc > 0:
                return bytes(buf[:rc])
        data = self._jlink.memory_read(addr, size)
        return bytes(data)

    def read(self, addr: int, size: int) -> bytes:
        with self._io_lock:
            return self._read_unlocked(addr, size)

    def read_regions(self, regions: Sequence[ReadRegion]) -> dict[int, bytes]:
        """Read a batch of coalesced ReadRegions under a single lock acquisition."""
        with self._io_lock:
            return {id(r): self._read_unlocked(r.addr, r.size) for r in regions}

    def write(self, addr: int, data: bytes) -> None:
        with self._io_lock:
            if self._jlink is None:
                raise RuntimeError("J-Link not connected")
            self._jlink.memory_write(addr, list(data))
