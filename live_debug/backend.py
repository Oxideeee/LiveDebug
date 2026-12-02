"""Memory backends: Mock (offline) and J-Link (pylink)."""

from __future__ import annotations

import math
import struct
import time
from dataclasses import dataclass, field
from typing import Protocol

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


def format_values(values, compact: bool = False) -> str:
    if not values:
        return ""
    if len(values) == 1:
        v = values[0]
        if isinstance(v, float):
            return f"{v:.6g}"
        return str(v)
    fmt = lambda v: f"{v:.6g}" if isinstance(v, float) else str(v)  # noqa: E731
    if compact and len(values) > 3:
        # 监视表紧凑预览：前 3 个分量 + …（历史数据窗口/CSV 仍为全量）
        return "[" + ", ".join(fmt(v) for v in values[:3]) + ", …]"
    return "[" + ", ".join(fmt(v) for v in values) + "]"


class Backend(Protocol):
    def connect(self, mode: str = "attach") -> bool: ...
    def disconnect(self) -> None: ...
    def read(self, addr: int, size: int) -> bytes: ...
    def write(self, addr: int, data: bytes) -> None: ...
    def tick(self) -> None: ...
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
        self._t0 = time.monotonic()
        return True

    def disconnect(self) -> None:
        self._connected = False

    def tick(self) -> None:
        t = time.monotonic() - self._t0
        quat = self._vars.get("imu_quat")
        if quat is not None:
            # rotate about Z with a little wobble on X/Y
            a = 0.5 * t
            qw = math.cos(a)
            qx = 0.3 * math.sin(0.7 * t)
            qy = 0.2 * math.cos(0.9 * t)
            qz = math.sin(a)
            norm = math.sqrt(qw * qw + qx * qx + qy * qy + qz * qz)
            self.write(quat.addr, pack_value(quat, [qw / norm, qx / norm, qy / norm, qz / norm]))

        joint = self._vars.get("joint_q")
        if joint is not None:
            base = [0.0, 0.7854, 1.0472, 0.0, 1.3090, 0.0]
            q = [base[i] + 0.15 * math.sin(0.8 * t + i) for i in range(6)]
            self.write(joint.addr, pack_value(joint, q))

        jdq = self._vars.get("joint_dq")
        if jdq is not None:
            dq = [0.12 * math.cos(0.8 * t + i) for i in range(6)]
            self.write(jdq.addr, pack_value(jdq, dq))

        tp = self._vars.get("target_pos")
        if tp is not None:
            self.write(tp.addr, pack_value(tp, [0.55, 0.1 * math.sin(t), 0.60]))

        eu = self._vars.get("euler_xyz")
        if eu is not None:
            e = [20.0 * math.sin(0.6 * t), 15.0 * math.cos(0.8 * t), 25.0 * math.sin(0.4 * t)]
            self.write(eu.addr, pack_value(eu, e))
        for nm, val in (("rpy_x", 20.0 * math.sin(0.6 * t)),
                        ("rpy_y", 15.0 * math.cos(0.8 * t)),
                        ("rpy_z", 25.0 * math.sin(0.4 * t))):
            rv = self._vars.get(nm)
            if rv is not None:
                self.write(rv.addr, pack_value(rv, [val]))
        for nm, val in (("pos_x", 0.4 * math.sin(0.5 * t)),
                        ("pos_y", 0.3 * math.cos(0.7 * t)),
                        ("pos_z", 0.2 * math.sin(0.9 * t))):
            pv = self._vars.get(nm)
            if pv is not None:
                self.write(pv.addr, pack_value(pv, [val]))

        counter = self._vars.get("counter")
        if counter is not None:
            self.write(counter.addr, pack_value(counter, [int(t * 100) % (2**32 - 1)]))

    def read(self, addr: int, size: int) -> bytes:
        buf = self._mem.get(addr)
        if buf is None:
            # allow unaligned single reads by scanning
            for a, b in self._mem.items():
                if a <= addr < a + len(b):
                    off = addr - a
                    return bytes(b[off : off + size])
            return b"\x00" * size
        return bytes(buf[:size])

    def write(self, addr: int, data: bytes) -> None:
        buf = self._mem.get(addr)
        if buf is None:
            buf = bytearray(len(data))
            self._mem[addr] = buf
        buf[: len(data)] = data


class JLinkBackend:
    """J-Link backend using the ``pylink`` package (pylink-square)."""

    def __init__(self, device: str = "STM32F407IG", speed_khz: int = 4000, tif: str = "SWD") -> None:
        self.device = device
        self.speed_khz = speed_khz
        self.tif = tif
        self._jlink = None
        self._connected = False
        self._probe = ""

    @property
    def connected(self) -> bool:
        return self._connected

    @property
    def probe_info(self) -> str:
        return self._probe

    def connect(self, mode: str = "attach") -> bool:
        """mode: download = 连接后复位运行；attach = 只连接，不复位目标。"""
        import pylink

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
            raise RuntimeError(
                f"J-Link 探针正常（{self._probe}），但连不上目标芯片。\n"
                f"填写的器件名: {self.device}\n{vt_txt}\n"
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
        if self._jlink is not None:
            try:
                self._jlink.close()
            finally:
                self._connected = False
                self._jlink = None

    def tick(self) -> None:
        pass

    def read(self, addr: int, size: int) -> bytes:
        if self._jlink is None:
            raise RuntimeError("J-Link not connected")
        data = self._jlink.memory_read(addr, size)
        return bytes(data)

    def write(self, addr: int, data: bytes) -> None:
        if self._jlink is None:
            raise RuntimeError("J-Link not connected")
        self._jlink.memory_write(addr, list(data))
