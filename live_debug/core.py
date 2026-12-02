"""Core non-GUI domain logic: config, themes, DWARF expansion, history, and 3D math."""

from __future__ import annotations

import json
import math
import os
import re
from bisect import bisect_left
from collections import deque
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

from .backend import _SIZES, Var

PALETTE = [
    "#A8C7FA", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2",
    "#FDD663", "#F2B8B5", "#80CBC4", "#C5E1A5", "#F48FB1",
]

MODE_Q1 = "四元数 (wxyz)"
MODE_Q4 = "四元数 (W·X·Y·Z)"
MODE_E1 = "欧拉角 (RYP)"
MODE_E3 = "欧拉角 (R·Y·P)"
MODE_R9 = "旋转矩阵 (3×3)"
MODE_M4 = "齐次矩阵 (4×4)"

_MODE_ALIASES = {
    "四元数 (单变量 wxyz)": MODE_Q1,
    "四元数 (WXYZ 分量)": MODE_Q4,
    "欧拉角 (单变量 RYP)": MODE_E1,
    "欧拉角 (ROLL·YAW·PITCH)": MODE_E3,
    "旋转矩阵 (9 个 f32)": MODE_R9,
    "4×4 齐次矩阵 HTM (16 个 f32)": MODE_M4,
}

# Material Design 3 (M3) Tonal Color System — Rich Slate-Indigo & Soft Eye-Care Light
LIGHT_THEME = {
    "theme": "light",
    "theme_id": "light",
    "win_bg": "#DDE2EE",          # Soft M3 slate-blue surface (non-glaring)
    "fg": "#181C26",              # M3 onSurface
    "entry_bg": "#CFD6E6",        # M3 surfaceContainerHigh
    "plot_bg": "#E4E8F1",         # Soft eye-care canvas (not blinding #FFFFFF)
    "plot_fg": "#181C26",
    "grid": "#CCD3E2",
    "btn_bg": "#C5CEE0",          # M3 surfaceContainerHighest
    "btn_active": "#B6C1D8",
    "accent": "#2B5BB5",          # M3 primary
    "primary": "#2B5BB5",         # M3 primary (filled button bg)
    "primary_active": "#1F4B9E",
    "on_primary": "#FFFFFF",      # M3 onPrimary
    "primary_container": "#BACDF7",
    "on_primary_container": "#082254",
    "head_bg": "#D5DBE8",         # M3 surfaceContainer
    "side_bg": "#D5DBE8",
    "tab_bg": "#CBD2E2",
    "sel_bg": "#BACDF7",
    "status_bg": "#D0D7E6",
    "hover": "#C2CBE0",
    "muted": "#4A5264",
    "border": "#A8B2C8",
    "ok": "#157336",
    "warn": "#945600",
    "danger": "#B3261E",
    "axis": "#5F687B",
    "trail_color": "#b6bcc5",
}

DARK_THEME = {
    "theme": "dark",
    "theme_id": "dark",
    "win_bg": "#10131A",          # Rich M3 deep space blue-slate
    "fg": "#E6EAF4",              # M3 onSurface
    "entry_bg": "#23293A",        # M3 surfaceContainerHigh
    "plot_bg": "#131722",         # M3 surfaceContainerLow
    "plot_fg": "#E6EAF4",
    "grid": "#212737",
    "btn_bg": "#2B3348",          # M3 surfaceContainerHighest
    "btn_active": "#36405A",
    "accent": "#8AB4F8",          # M3 primary (tone 80)
    "primary": "#8AB4F8",         # M3 primary
    "primary_active": "#A6C6FA",
    "on_primary": "#062B66",      # M3 onPrimary
    "primary_container": "#264170",
    "on_primary_container": "#DCE8FF",
    "head_bg": "#191E2B",         # M3 surfaceContainer
    "side_bg": "#191E2B",
    "tab_bg": "#23293A",
    "sel_bg": "#264170",
    "status_bg": "#161B26",
    "hover": "#2E364B",
    "muted": "#A4AEC4",
    "border": "#3E4761",
    "ok": "#7AD49B",
    "warn": "#FAD46B",
    "danger": "#F29D9A",
    "axis": "#8792AA",
    "trail_color": "#b6bcc5",
}


def _mix_hex(a: str, b: str, t: float) -> str:
    ha, hb = a.lstrip("#"), b.lstrip("#")
    ra, ga, ba = int(ha[0:2], 16), int(ha[2:4], 16), int(ha[4:6], 16)
    rb, gb, bb = int(hb[0:2], 16), int(hb[2:4], 16), int(hb[4:6], 16)
    r = int(round(ra * (1.0 - t) + rb * t))
    g = int(round(ga * (1.0 - t) + gb * t))
    bl = int(round(ba * (1.0 - t) + bb * t))
    return f"#{r:02X}{g:02X}{bl:02X}"


def _build_ui_theme(
    theme_id: str,
    polarity: str,
    win_bg: str,
    plot_bg: str,
    surface: str,
    fg: str,
    primary: str,
    container: str,
) -> dict:
    """Construct complete M3-compatible theme dictionary from a ysdaima.com/palettes/ui/ palette."""
    is_dark = polarity == "dark"
    return {
        "theme": polarity,
        "theme_id": theme_id,
        "win_bg": win_bg,
        "fg": fg,
        "entry_bg": _mix_hex(surface, fg if is_dark else win_bg, 0.08 if is_dark else 0.18),
        "plot_bg": plot_bg,
        "plot_fg": fg,
        "grid": _mix_hex(plot_bg, fg, 0.11 if is_dark else 0.13),
        "btn_bg": _mix_hex(surface, fg if is_dark else "#8E9AAF", 0.13 if is_dark else 0.18),
        "btn_active": _mix_hex(surface, primary, 0.28),
        "accent": primary,
        "primary": primary,
        "primary_active": _mix_hex(primary, "#FFFFFF" if is_dark else "#000000", 0.18),
        "on_primary": "#0A101C" if is_dark else "#FFFFFF",
        "primary_container": container,
        "on_primary_container": _mix_hex(fg, "#FFFFFF", 0.35) if is_dark else _mix_hex(fg, "#000000", 0.25),
        "head_bg": surface,
        "side_bg": surface,
        "tab_bg": _mix_hex(surface, win_bg, 0.25),
        "sel_bg": container,
        "status_bg": _mix_hex(win_bg, surface, 0.65),
        "hover": _mix_hex(surface, primary, 0.18),
        "muted": _mix_hex(fg, plot_bg, 0.35 if is_dark else 0.32),
        "border": _mix_hex(surface, fg, 0.24 if is_dark else 0.22),
        "ok": "#4ADE80" if is_dark else "#15803D",
        "warn": "#FBBF24" if is_dark else "#B45309",
        "danger": "#F87171" if is_dark else "#DC2626",
        "axis": _mix_hex(fg, plot_bg, 0.42),
        "trail_color": "#b6bcc5",
    }


# Curated themes (defaults + palettes sourced from https://www.ysdaima.com/palettes/ui/)
THEME_PRESETS: dict[str, tuple[str, dict]] = {
    "dark": ("深邃暮蓝 · Dark", DARK_THEME),
    "neon": (
        "赛博霓虹 · Neon",
        _build_ui_theme("neon", "dark", "#0F172A", "#131C31", "#1E293B", "#E2E8F0", "#38BDF8", "#1E4268"),
    ),
    "cyber": (
        "深灰青脉 · Cyber",
        _build_ui_theme("cyber", "dark", "#0B0C10", "#10161E", "#1F2833", "#E8F0F2", "#66FCF1", "#1F4F52"),
    ),
    "ide": (
        "代码极客 · VS Dark",
        _build_ui_theme("ide", "dark", "#18191B", "#1E1E1E", "#252526", "#E2E4E9", "#3794FF", "#1E466E"),
    ),
    "crypto": (
        "电光暗紫 · Violet",
        _build_ui_theme("crypto", "dark", "#09090B", "#111116", "#18181B", "#F4F4F5", "#A78BFA", "#4C1D95"),
    ),
    "forest": (
        "暗林护眼 · Forest",
        _build_ui_theme("forest", "dark", "#062013", "#0A2B1B", "#123D26", "#DCFCE7", "#4ADE80", "#166534"),
    ),
    "light": ("柔雾晴空 · Light", LIGHT_THEME),
    "indigo": (
        "靛蓝仪表 · Indigo",
        _build_ui_theme("indigo", "light", "#DCE2F4", "#E5E9F7", "#D4DCF1", "#1E293B", "#4F46E5", "#C7D2FE"),
    ),
    "teal": (
        "水鸭青润 · Teal",
        _build_ui_theme("teal", "light", "#D5EBE8", "#E0F1EF", "#CAE4E1", "#13312E", "#0F766E", "#AEE6DE"),
    ),
    "ocean": (
        "海空澄蓝 · Ocean",
        _build_ui_theme("ocean", "light", "#D5E8F5", "#E0EFF9", "#C9E0F0", "#0C4A6E", "#0284C7", "#B8E1FA"),
    ),
    "paper": (
        "暖纸阅读 · Paper",
        _build_ui_theme("paper", "light", "#E7DEC8", "#EFE7D6", "#DDD1BA", "#453C38", "#8D7B68", "#D4C0A5"),
    ),
    "lavender": (
        "薰衣淡紫 · Lavender",
        _build_ui_theme("lavender", "light", "#E3DDF5", "#EBE6FA", "#D8D0EE", "#2E1A47", "#7C3AED", "#DDD6FE"),
    ),
}

_CFG_KEYS = (
    "theme", "theme_id", "font_family", "font_size", "log_size",
    "cfg_version", "hist_seconds", "archive", "last_dir",
    "last_dir_elf", "last_dir_model", "last_dir_csv",
    "win_bg", "fg", "entry_bg", "plot_bg", "plot_fg", "grid",
    "btn_bg", "btn_active", "accent", "primary", "primary_active",
    "on_primary", "primary_container", "on_primary_container",
    "head_bg", "side_bg", "tab_bg", "sel_bg", "status_bg", "hover",
    "muted", "border", "ok", "warn", "danger",
    "axis", "trail_color", "trail_seconds", "pose_objects", "pose_follow_idx", "pose_follow_rot",
    "hud_x", "hud_y",
    "animations", "wave_line_width", "wave_style", "default_poll_ms",
    "default_speed_khz", "default_wave_hz", "csv_precision",
)

HIST_LIMIT = 20000
HIST_LIMIT_MIN = 2000
HIST_LIMIT_MAX = 150000
ARCH_BUCKET = 4
ARCH_MAX = 8000


def _config_path() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(base) / "live_debug" / "config.json"


def load_config() -> dict:
    """Load persisted user configuration; return {} when missing or invalid."""
    try:
        data = json.loads(_config_path().read_text(encoding="utf-8"))
    except Exception:  # noqa: BLE001
        return {}
    out = {}
    for k in _CFG_KEYS:
        if k in data and (isinstance(data[k], (str, int, float, bool))
                          or (k == "pose_objects" and isinstance(data[k], list))):
            out[k] = data[k]
    return out


def save_config(cfg: dict) -> None:
    """Persist user configuration to ~/.config/live_debug/config.json."""
    try:
        p = _config_path()
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(
            json.dumps({k: cfg.get(k) for k in _CFG_KEYS}, ensure_ascii=False, indent=2),
            encoding="utf-8",
        )
    except Exception:  # noqa: BLE001
        pass


def build_initial_config(available_families: set[str] | None = None,
                         default_family: str = "Noto Sans CJK SC") -> dict:
    """Build merged runtime configuration with cfg_version migration."""
    fams = available_families or set()
    if fams and default_family not in fams:
        for cand in ("Noto Sans CJK SC", "Inter", "Ubuntu", "DejaVu Sans"):
            if cand in fams:
                default_family = cand
                break
    cfg = dict(DARK_THEME)
    cfg.update({
        "font_family": default_family,
        "font_size": 10,
        "log_size": 9,
        "cfg_version": 7,
        "hist_seconds": 80.0,
        "archive": False,
        "animations": True,
        "wave_line_width": 1.8,
        "wave_style": "阶跃",
        "default_poll_ms": 4,
        "default_speed_khz": 4000,
        "default_wave_hz": 200,
        "csv_precision": 6,
        "pose_follow_idx": -1,
        "pose_follow_rot": False,
        "hud_x": -1,
        "hud_y": -1,
    })
    saved = load_config()
    if int(saved.get("cfg_version", 1)) < 7:
        keep = ("theme", "theme_id", "font_family", "font_size", "log_size", "hist_seconds",
                "archive", "last_dir", "last_dir_elf", "last_dir_model",
                "last_dir_csv", "pose_objects", "trail_seconds",
                "animations", "wave_line_width", "wave_style",
                "default_poll_ms", "default_speed_khz", "default_wave_hz", "csv_precision")
        for k in list(saved):
            if k not in keep:
                del saved[k]
        if saved.get("theme") not in ("dark", "light"):
            saved["theme"] = "dark"
        saved["cfg_version"] = 7
    tid = saved.get("theme_id")
    if tid in THEME_PRESETS:
        cfg.update(THEME_PRESETS[tid][1])
    elif saved.get("theme") == "light":
        cfg.update(LIGHT_THEME)
    for k, v in saved.items():
        if k == "font_family" and fams and v not in fams:
            continue
        if k == "font_size":
            v = max(8, min(24, int(v)))
        elif k == "log_size":
            v = max(8, min(20, int(v)))
        elif k == "hist_seconds":
            try:
                v = max(10.0, min(600.0, float(v)))
            except (TypeError, ValueError):
                continue
        elif k in ("archive", "animations", "pose_follow_rot"):
            v = bool(v)
        elif k == "wave_line_width":
            try:
                v = max(1.0, min(4.0, float(v)))
            except (TypeError, ValueError):
                continue
        elif k in ("default_poll_ms", "default_speed_khz", "default_wave_hz",
                   "csv_precision", "pose_follow_idx", "hud_x", "hud_y"):
            try:
                v = int(v)
            except (TypeError, ValueError):
                continue
        cfg[k] = v
    return cfg


def _parse_range(s: str, default: float = 1.4) -> tuple[float, float]:
    """Parse axis range text like '-2 2' or '3' into (lo, hi)."""
    try:
        parts = [float(x) for x in s.replace(",", " ").split()]
    except ValueError:
        return (-default, default)
    if len(parts) == 1:
        a = abs(parts[0])
        return (-a, a)
    if len(parts) >= 2:
        lo, hi = parts[0], parts[1]
        if hi <= lo:
            return (-default, default)
        return (lo, hi)
    return (-default, default)


def _fnum(s: str, default: float) -> float:
    """Parse a float string safely with fallback."""
    try:
        return float(str(s).strip())
    except (TypeError, ValueError):
        return default


def quat_to_matrix(q) -> np.ndarray:
    """Convert wxyz quaternion (scalar-first) into a 3x3 rotation matrix."""
    w, x, y, z = (float(v) for v in q[:4])
    n = math.sqrt(w * w + x * x + y * y + z * z)
    if n < 1e-12:
        return np.eye(3)
    w, x, y, z = w / n, x / n, y / n, z / n
    return np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])


def euler_ryp_to_matrix(roll_yaw_pitch) -> np.ndarray:
    """Convert [roll, yaw, pitch] (deg) to R = Rz(yaw) * Ry(pitch) * Rx(roll)."""
    roll, yaw, pitch = (float(v) for v in roll_yaw_pitch[:3])
    cr, sr = math.cos(math.radians(roll)), math.sin(math.radians(roll))
    cp, sp = math.cos(math.radians(pitch)), math.sin(math.radians(pitch))
    cy, sy = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    rx = np.array([[1, 0, 0], [0, cr, -sr], [0, sr, cr]])
    ry = np.array([[cp, 0, sp], [0, 1, 0], [-sp, 0, cp]])
    rz = np.array([[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]])
    return rz @ ry @ rx


def type_label(var: Var) -> str:
    """Short human-readable type string for a Var."""
    if var.is_struct:
        node = var.layout
        kind = node.kind if node is not None else "struct"
        return "union" if kind == "union" else "struct"
    if var.count > 1:
        return f"{var.dtype}[{var.count}]"
    return var.dtype


def expandable(var: Var) -> bool:
    """Return True if var has struct/union members or array elements."""
    node = var.layout
    if node is not None:
        if node.kind in ("struct", "union"):
            return bool(node.members)
        if node.kind == "array":
            return node.count > 0 and node.elem is not None
    return (not var.is_struct) and var.count > 1 and var.dtype in _SIZES


def children_of(var: Var, limit: int = 512) -> list[Var]:
    """Expand a Var into child Vars (struct members / array elements)."""
    node = var.layout
    if node is not None:
        if node.kind in ("struct", "union") and node.members:
            out = []
            for mname, off, mt in node.members[:limit]:
                is_s = mt.kind in ("struct", "union")
                if mt.kind == "base":
                    dtype, count = mt.dtype, mt.count
                elif mt.kind == "array":
                    dtype = mt.elem.dtype if mt.elem is not None and mt.elem.kind == "base" else "u8"
                    count = mt.count
                else:
                    dtype, count = "u8", max(1, mt.size)
                out.append(Var(
                    f"{var.name}.{mname}", var.addr + off, mt.size, dtype, count,
                    is_struct=is_s,
                    layout=mt if mt.kind in ("array", "struct", "union") else None,
                ))
            return out
        if node.kind == "array" and node.elem is not None:
            e = node.elem
            es = e.size or 4
            out = []
            for i in range(min(node.count, limit)):
                is_s = e.kind in ("struct", "union")
                if e.kind == "base":
                    dtype, count = e.dtype, e.count
                elif e.kind == "array":
                    dtype = e.elem.dtype if e.elem is not None and e.elem.kind == "base" else "u8"
                    count = e.count
                else:
                    dtype, count = "u8", max(1, e.size)
                out.append(Var(
                    f"{var.name}[{i}]", var.addr + i * es, e.size, dtype, count,
                    is_struct=is_s,
                    layout=e if e.kind in ("array", "struct", "union") else None,
                ))
            return out
        return []
    if not var.is_struct and var.count > 1 and var.dtype in _SIZES:
        es = _SIZES[var.dtype]
        return [Var(f"{var.name}[{i}]", var.addr + i * es, es, var.dtype, 1)
                for i in range(min(var.count, limit))]
    return []


def resolve_var(name: str, symbols: list[Var], *node_maps: dict[str, Var]) -> Var | None:
    """Resolve a dotted/indexed symbol path such as 'QEKF_INS.q[0]' into a Var."""
    name = (name or "").strip()
    if not name:
        return None
    for mapping in node_maps:
        for v in mapping.values():
            if v.name == name:
                return v
    for v in symbols:
        if v.name == name:
            return v
    m = re.match(r"([^.\[]+)", name)
    if not m:
        return None
    root_name = m.group(1)
    cur = next((v for v in symbols if v.name == root_name), None)
    if cur is None:
        for mapping in node_maps:
            cur = next((v for v in mapping.values() if v.name == root_name), None)
            if cur is not None:
                break
    if cur is None:
        return None
    rest = name[m.end():]
    for tok in re.findall(r"\.([^.\[]+)|\[(\d+)\]", rest):
        if cur is None or cur.layout is None:
            return None
        try:
            kids = children_of(cur)
        except Exception:  # noqa: BLE001
            return None
        want = f"{cur.name}.{tok[0]}" if tok[0] else f"{cur.name}[{tok[1]}]"
        cur = next((c for c in kids if c.name == want), None)
    return cur


def _display_y(vals, count: int) -> float:
    if not vals:
        return 0.0
    if count == 1:
        return float(vals[0])
    s = 0.0
    for v in vals:
        f = float(v)
        s += f * f
    return math.sqrt(s)


def _fmt_y(v: float, span: float) -> str:
    if abs(v) >= 1000 or span >= 100:
        return f"{v:.0f}"
    if span >= 10:
        return f"{v:.1f}"
    if span >= 1:
        return f"{v:.2f}"
    return f"{v:.3g}"


def _csv_num(v: float, precision: int = 9) -> str:
    """Ozone DataSampling numeric format: integers without decimal point."""
    p = max(1, min(12, int(precision)))
    s = f"{v:.{p}f}".rstrip("0").rstrip(".")
    return "0" if s in ("", "-", "-0") else s


def _csv_columns(item) -> list[str]:
    """CSV column names for a scalar or vector/array WatchItem."""
    if item.var.count > 1:
        return [f"{item.var.name}[{j}]" for j in range(item.var.count)]
    return [item.var.name]


def _merge_arch(item) -> None:
    """Merge archive buckets pairwise when exceeding ARCH_MAX."""
    a = item._arch
    n = len(a)
    merged = []
    for i in range(0, n - 1, 2):
        b0, b1 = a[i], a[i + 1]
        merged.append((b1[0], min(b0[1], b1[1]), max(b0[2], b1[2]), b1[3]))
    if n % 2:
        merged.append(a[-1])
    item._arch = merged


@dataclass
class WatchItem:
    """Watched variable with exact/archived sample ring buffer."""

    var: Var
    maxlen: int | None = None
    history: deque = field(init=False, default=None)
    last_raw: bytes = b""
    color: str = "#8AB4F8"
    visible: bool = True
    is_sub: bool = False
    child_iids: set = field(default_factory=set)
    _disp: deque = field(init=False, default=None)
    _times: deque = field(init=False, default=None)
    _pend: list | None = None
    _arch: list = field(default_factory=list)
    _ylo: float = 0.0
    _yhi: float = 0.0
    _yinit: bool = False

    def __post_init__(self) -> None:
        self.history = deque(maxlen=self.maxlen)
        self._disp = deque(maxlen=self.maxlen)
        self._times = deque(maxlen=self.maxlen)

    def append_sample(self, t: float, vals: list, raw: bytes) -> None:
        """Append one sample and archive overflow buckets if bounded."""
        yv = _display_y(vals, self.var.count)
        hist = self.history
        if hist.maxlen is not None and len(hist) >= hist.maxlen:
            old_t = hist.popleft()[0]
            old_y = self._disp.popleft()
            self._times.popleft()
            p = self._pend
            if p is None:
                self._pend = [old_t, old_y, old_y, old_y, 1]
            else:
                p[0] = old_t
                if old_y < p[1]:
                    p[1] = old_y
                if old_y > p[2]:
                    p[2] = old_y
                p[3] = old_y
                p[4] += 1
                if p[4] >= ARCH_BUCKET:
                    self._arch.append((p[0], p[1], p[2], p[3]))
                    if len(self._arch) > ARCH_MAX:
                        _merge_arch(item=self)
                    self._pend = None
        hist.append((t, vals))
        self._disp.append(yv)
        self._times.append(t)
        if not self._yinit:
            self._ylo = self._yhi = yv
            self._yinit = True
        else:
            if yv < self._ylo:
                self._ylo = yv
            if yv > self._yhi:
                self._yhi = yv
        self.last_raw = raw

    def clear_samples(self) -> None:
        self.history.clear()
        self._disp.clear()
        self._times.clear()
        self._pend = None
        self._arch.clear()
        self._yinit = False
        self._ylo = self._yhi = 0.0


def sample_near(item: WatchItem, t: float) -> float | None:
    """Return display value nearest to timestamp t."""
    hs, disp, ts = item.history, item._disp, item._times
    if hs:
        i = bisect_left(ts, t)
        if i >= len(ts):
            return disp[-1]
        if i == 0:
            return disp[0]
        if (t - ts[i - 1]) <= (ts[i] - t):
            return disp[i - 1]
        return disp[i]
    if item._arch:
        for b in item._arch:
            if b[0] >= t:
                return b[3]
        return item._arch[-1][3]
    return None


def sample_at(item: WatchItem, t: float, render_style: str = "阶跃") -> float | None:
    """Return display value at timestamp t for cursor intersection."""
    hs, disp, ts = item.history, item._disp, item._times
    if hs:
        i = bisect_left(ts, t)
        if render_style == "阶跃":
            if i == 0:
                return disp[0]
            return disp[i - 1]
        if render_style == "折线":
            if i == 0:
                return disp[0]
            if i >= len(ts):
                return disp[-1]
            dt = ts[i] - ts[i - 1]
            if dt <= 1e-12:
                return disp[i]
            alpha = (t - ts[i - 1]) / dt
            return disp[i - 1] + (disp[i] - disp[i - 1]) * alpha
        return sample_near(item, t)
    return sample_near(item, t)


def hist_rate(item: WatchItem, display_hz: float) -> tuple[float, float]:
    """Compute effective export/history rate and actual capture rate."""
    disp = min(1000.0, max(1.0, float(display_hz)))
    ts = item._times
    if len(ts) >= 2 and ts[-1] > ts[0]:
        actual = (len(ts) - 1) / (ts[-1] - ts[0])
    else:
        actual = 0.0
    return (min(disp, actual) if actual > 0 else disp), actual
