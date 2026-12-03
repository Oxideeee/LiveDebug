"""Core non-GUI domain logic: config, themes, DWARF expansion, history, and 3D math."""

from __future__ import annotations

import csv
import json
import math
import os
import re
from collections.abc import Sequence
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
    "win_bg": "#BAC2D0",          # Dimmed soft M3 slate-ash surface (easy on eyes)
    "fg": "#181D27",              # M3 onSurface
    "entry_bg": "#B0B9C9",        # M3 surfaceContainerHigh
    "plot_bg": "#C5CCD9",         # Low-glare soft canvas background
    "plot_fg": "#181D27",
    "grid": "#B1BACB",
    "btn_bg": "#A6B1C4",          # M3 surfaceContainerHighest
    "btn_active": "#98A4BA",
    "accent": "#2855AC",          # M3 primary
    "primary": "#2855AC",         # M3 primary (filled button bg)
    "primary_active": "#1E448F",
    "on_primary": "#FFFFFF",      # M3 onPrimary
    "primary_container": "#A2B7E4",
    "on_primary_container": "#082254",
    "head_bg": "#B4BDCD",         # M3 surfaceContainer
    "side_bg": "#B4BDCD",
    "tab_bg": "#AAB4C6",
    "sel_bg": "#A2B7E4",
    "status_bg": "#ADB7C8",
    "hover": "#9EAAC0",
    "muted": "#3F485A",
    "border": "#8894AA",
    "ok": "#136D32",
    "warn": "#8A5000",
    "danger": "#AE231B",
    "axis": "#535C6E",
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
        _build_ui_theme("indigo", "light", "#B6BECE", "#C2C9D8", "#AEBACF", "#1A2334", "#4338CA", "#A3B0DE"),
    ),
    "teal": (
        "水鸭青润 · Teal",
        _build_ui_theme("teal", "light", "#B0C7C4", "#BCD0CD", "#A6C0BD", "#112C29", "#0F766E", "#96C7BF"),
    ),
    "ocean": (
        "海空澄蓝 · Ocean",
        _build_ui_theme("ocean", "light", "#B1C4D3", "#BCCEDB", "#A7BCCC", "#0C3F5E", "#0284C7", "#9CC2DE"),
    ),
    "paper": (
        "暖纸阅读 · Paper",
        _build_ui_theme("paper", "light", "#C3B9A5", "#CCC3AF", "#B8AE9A", "#38302C", "#7C6A58", "#B2A087"),
    ),
    "lavender": (
        "薰衣淡紫 · Lavender",
        _build_ui_theme("lavender", "light", "#BEB7CF", "#C7C0D8", "#B4ACCB", "#26163B", "#6D28D9", "#B2A4D8"),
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
    "animations", "wave_line_width", "wave_style", "wave_subplots", "wave_normalize",
    "workspace_windows", "presets", "active_preset",
    "default_poll_ms", "default_speed_khz", "default_wave_hz", "csv_precision",
    "csv_mode", "jlink_hss",
)

HIST_LIMIT = 20000
HIST_LIMIT_MIN = 2000
HIST_LIMIT_MAX = 2000000
ARCH_BUCKET = 4
ARCH_MAX = 16000
_MIP_BLOCK = 64

_VAL_NP_DTYPE = {
    "u8": np.uint8,
    "i8": np.int8,
    "u16": np.uint16,
    "i16": np.int16,
    "u32": np.uint32,
    "i32": np.int32,
    "u64": np.uint64,
    "i64": np.int64,
    "f32": np.float32,
    "f64": np.float64,
}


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
                          or (k in ("pose_objects", "workspace_windows") and isinstance(data[k], list))
                          or (k == "presets" and isinstance(data[k], dict))):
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
        "wave_subplots": 1,
        "wave_normalize": False,
        "workspace_windows": [],
        "presets": {},
        "active_preset": "",
        "default_poll_ms": 4.0,
        "default_speed_khz": 4000,
        "default_wave_hz": 200,
        "csv_precision": 9,
        "csv_mode": "raw",
        "jlink_hss": True,
        "pose_follow_idx": -1,
        "pose_follow_rot": False,
        "hud_x": -1,
        "hud_y": -1,
    })
    saved = load_config()
    if int(saved.get("cfg_version", 1)) < 7:
        keep = ("theme", "theme_id", "font_family", "font_size", "log_size", "hist_seconds",
                "archive", "last_dir", "last_dir_elf", "last_dir_model",
                "last_dir_csv", "pose_objects", "workspace_windows", "presets", "active_preset",
                "trail_seconds",
                "animations", "wave_line_width", "wave_style",
                "default_poll_ms", "default_speed_khz", "default_wave_hz", "csv_precision",
                "csv_mode", "jlink_hss")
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
        elif k in ("archive", "animations", "pose_follow_rot", "jlink_hss", "wave_normalize"):
            v = bool(v)
        elif k == "wave_subplots":
            try:
                v = max(1, min(4, int(v)))
            except (TypeError, ValueError):
                continue
        elif k == "csv_mode":
            v = str(v) if v in ("raw", "resample") else "raw"
        elif k == "default_poll_ms":
            try:
                v = max(0.1, min(5000.0, float(v)))
            except (TypeError, ValueError):
                continue
        elif k == "wave_line_width":
            try:
                v = max(1.0, min(4.0, float(v)))
            except (TypeError, ValueError):
                continue
        elif k in ("default_speed_khz", "default_wave_hz",
                   "csv_precision", "pose_follow_idx", "hud_x", "hud_y"):
            try:
                v = int(v)
                if k == "csv_precision":
                    v = max(1, min(15, v))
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
    """Format Y-axis tick label keeping enough decimals for small spans over large offsets."""
    if abs(v) < 1e-12:
        return "0"
    sp = abs(float(span))
    if abs(v) >= 1e7:
        return f"{v:.6g}"
    if sp >= 100.0:
        return f"{v:.0f}"
    if sp >= 10.0:
        return f"{v:.1f}"
    if sp >= 1.0:
        return f"{v:.2f}"
    if sp >= 0.1:
        return f"{v:.3f}"
    if sp >= 0.01:
        return f"{v:.4f}"
    dec = min(9, max(4, int(math.ceil(-math.log10(max(sp, 1e-12)))) + 1))
    if dec >= 9 and abs(v) < 1e-4:
        return f"{v:.6g}"
    s = f"{v:.{dec}f}"
    return s


def _fmt_probe_val(v: float, span: float) -> str:
    """Format crosshair / pinned marker value preserving fine changes on large offsets."""
    if not math.isfinite(v):
        return str(v)
    if abs(v) < 1e-15:
        return "0"
    sp = abs(float(span))
    if sp > 0.0 and abs(v) < 1e9 and sp < abs(v) * 1e-3:
        dec = min(9, max(4, int(math.ceil(-math.log10(max(sp, 1e-12)))) + 2))
        s = f"{v:.{dec}f}".rstrip("0").rstrip(".")
        return "0" if s in ("", "-", "-0") else s
    return f"{v:.8g}"


def _csv_num(v, precision: int = 9) -> str:
    """Format scalar for CSV without precision loss on 64-bit ints or small floats."""
    if isinstance(v, (int, np.integer)) and not isinstance(v, bool):
        return str(int(v))
    fv = float(v)
    if not math.isfinite(fv):
        return str(fv)
    p = max(1, min(15, int(precision)))
    if fv != 0.0 and abs(fv) < 10.0 ** (-min(p, 9)):
        return f"{fv:.{p}g}"
    s = f"{fv:.{p}f}".rstrip("0").rstrip(".")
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


class _FloatArrayView(Sequence):
    """Lightweight read-only Sequence view over active float slice in WatchItem."""

    def __init__(self, item: "WatchItem", attr: str) -> None:
        self._item = item
        self._attr = attr

    def __len__(self) -> int:
        return self._item._len

    def __bool__(self) -> bool:
        return self._item._len > 0

    def __getitem__(self, idx):
        it = self._item
        arr = getattr(it, self._attr)
        s = arr[it._start : it._start + it._len]
        if isinstance(idx, slice):
            return [float(x) for x in s[idx]]
        return float(s[idx])


class _HistoryView(Sequence):
    """Lightweight lazy Sequence view yielding (timestamp, values_list) tuples."""

    def __init__(self, item: "WatchItem") -> None:
        self._item = item

    def __len__(self) -> int:
        return self._item._len

    def __bool__(self) -> bool:
        return self._item._len > 0

    def __getitem__(self, idx):
        it = self._item
        n = it._len
        if isinstance(idx, slice):
            return [(float(it._t_buf[it._start + i]), it.row_values(i))
                    for i in range(*idx.indices(n))]
        if idx < 0:
            idx += n
        if idx < 0 or idx >= n:
            raise IndexError("history index out of range")
        return (float(it._t_buf[it._start + idx]), it.row_values(idx))


@dataclass
class WatchItem:
    """Watched variable backed by contiguous NumPy storage + L1 min/max pyramid."""

    var: Var
    maxlen: int | None = None
    last_raw: bytes = b""
    color: str = "#8AB4F8"
    visible: bool = True
    is_sub: bool = False
    subplot_idx: int = 0
    normalized: bool = False
    child_iids: set = field(default_factory=set)
    _pend: list | None = None
    _arch: list = field(default_factory=list)
    _ylo: float = 0.0
    _yhi: float = 0.0
    _yinit: bool = False
    last_vals: list = field(default_factory=list)

    def __post_init__(self) -> None:
        cap = max(64, int(self.maxlen) * 2) if self.maxlen is not None else 1024
        self._cap = cap
        self._start = 0
        self._len = 0
        self._t_buf = np.empty(cap, dtype=np.float64)
        self._y_buf = np.empty(cap, dtype=np.float64)
        self._v_buf: np.ndarray | None = None
        self._v_ncols = 0
        self._v_is_int = self.var.dtype in ("u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64")
        self._v_dtype = _VAL_NP_DTYPE.get(self.var.dtype, np.float64)
        # Incremental 64-sample L1 pyramid for fast million-point rendering
        self._mip_cap = 64
        self._mip_n = 0
        self._mip_covered = 0
        self._mip_valid = True
        self._mip_t0 = np.empty(self._mip_cap, dtype=np.float64)
        self._mip_t1 = np.empty(self._mip_cap, dtype=np.float64)
        self._mip_min = np.empty(self._mip_cap, dtype=np.float64)
        self._mip_max = np.empty(self._mip_cap, dtype=np.float64)
        self._mip_last = np.empty(self._mip_cap, dtype=np.float64)
        self._history_proxy = _HistoryView(self)
        self._times_proxy = _FloatArrayView(self, "_t_buf")
        self._disp_proxy = _FloatArrayView(self, "_y_buf")

    @property
    def history(self) -> _HistoryView:
        return self._history_proxy

    @property
    def _times(self) -> _FloatArrayView:
        return self._times_proxy

    @property
    def _disp(self) -> _FloatArrayView:
        return self._disp_proxy

    @property
    def sample_count(self) -> int:
        return self._len

    def times_view(self) -> np.ndarray:
        return self._t_buf[self._start : self._start + self._len]

    def disp_view(self) -> np.ndarray:
        return self._y_buf[self._start : self._start + self._len]

    def values_view(self) -> np.ndarray | None:
        if self._v_buf is None:
            return None
        return self._v_buf[self._start : self._start + self._len]

    def row_values(self, idx: int) -> list:
        if idx < 0:
            idx += self._len
        if idx < 0 or idx >= self._len:
            raise IndexError("sample index out of range")
        if self._v_buf is None:
            return [float(self._y_buf[self._start + idx])] if self.var.count == 1 else []
        row = self._v_buf[self._start + idx]
        if self._v_is_int:
            return [int(x) for x in row]
        return [float(x) for x in row]

    def _ensure_val_buf(self, ncols: int, first_vals: list) -> None:
        if ncols <= 0:
            return
        if self._v_buf is None:
            # Fallback to float64 if incoming mock/test values are floats for an int Var
            if self._v_is_int and any(isinstance(v, float) for v in first_vals):
                self._v_is_int = False
                self._v_dtype = np.float64
            self._v_ncols = ncols
            self._v_buf = np.empty((self._cap, ncols), dtype=self._v_dtype)
        elif ncols != self._v_ncols:
            # Dimension changed dynamically; upgrade to wider float64 buffer
            new_c = max(self._v_ncols, ncols)
            nb = np.zeros((self._cap, new_c), dtype=np.float64)
            nb[: self._start + self._len, : self._v_ncols] = self._v_buf[: self._start + self._len]
            self._v_buf = nb
            self._v_ncols = new_c
            self._v_is_int = False
            self._v_dtype = np.float64

    def _grow(self) -> None:
        new_cap = self._cap * 2
        nt = np.empty(new_cap, dtype=np.float64)
        ny = np.empty(new_cap, dtype=np.float64)
        nt[: self._len] = self._t_buf[self._start : self._start + self._len]
        ny[: self._len] = self._y_buf[self._start : self._start + self._len]
        if self._v_buf is not None:
            nv = np.empty((new_cap, self._v_ncols), dtype=self._v_dtype)
            nv[: self._len] = self._v_buf[self._start : self._start + self._len]
            self._v_buf = nv
        self._t_buf = nt
        self._y_buf = ny
        self._start = 0
        self._cap = new_cap

    def _compact_front(self) -> None:
        if self._start == 0:
            self._grow()
            return
        n = self._len
        s = self._start
        self._t_buf[:n] = self._t_buf[s : s + n]
        self._y_buf[:n] = self._y_buf[s : s + n]
        if self._v_buf is not None:
            self._v_buf[:n] = self._v_buf[s : s + n]
        self._start = 0
        self._mip_valid = False

    def _append_mip_block(self, t0: float, t1: float, ymn: float, ymx: float, yl: float) -> None:
        if self._mip_n >= self._mip_cap:
            nc = self._mip_cap * 2
            for attr in ("_mip_t0", "_mip_t1", "_mip_min", "_mip_max", "_mip_last"):
                old = getattr(self, attr)
                arr = np.empty(nc, dtype=np.float64)
                arr[: self._mip_n] = old[: self._mip_n]
                setattr(self, attr, arr)
            self._mip_cap = nc
        idx = self._mip_n
        self._mip_t0[idx] = t0
        self._mip_t1[idx] = t1
        self._mip_min[idx] = ymn
        self._mip_max[idx] = ymx
        self._mip_last[idx] = yl
        self._mip_n = idx + 1

    def ensure_mipmap(self) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, int]:
        """Return (t0, t1, min, max, last, block_count) for 64-sample L1 pyramid."""
        n_full = self._len // _MIP_BLOCK
        if not self._mip_valid or self._mip_n > n_full:
            self._mip_n = 0
            self._mip_covered = 0
            self._mip_valid = True
        if n_full > self._mip_n:
            need = n_full
            if need > self._mip_cap:
                nc = max(64, 1 << (need - 1).bit_length())
                for attr in ("_mip_t0", "_mip_t1", "_mip_min", "_mip_max", "_mip_last"):
                    old = getattr(self, attr)
                    arr = np.empty(nc, dtype=np.float64)
                    if self._mip_n > 0:
                        arr[: self._mip_n] = old[: self._mip_n]
                    setattr(self, attr, arr)
                self._mip_cap = nc
            k_start = self._mip_n
            k_cnt = n_full - k_start
            s0 = self._start + k_start * _MIP_BLOCK
            s1 = self._start + n_full * _MIP_BLOCK
            tb = self._t_buf[s0:s1].reshape(k_cnt, _MIP_BLOCK)
            yb = self._y_buf[s0:s1].reshape(k_cnt, _MIP_BLOCK)
            self._mip_t0[k_start:n_full] = tb[:, 0]
            self._mip_t1[k_start:n_full] = tb[:, -1]
            self._mip_min[k_start:n_full] = yb.min(axis=1)
            self._mip_max[k_start:n_full] = yb.max(axis=1)
            self._mip_last[k_start:n_full] = yb[:, -1]
            self._mip_n = n_full
            self._mip_covered = n_full * _MIP_BLOCK
        k = self._mip_n
        return (
            self._mip_t0[:k],
            self._mip_t1[:k],
            self._mip_min[:k],
            self._mip_max[:k],
            self._mip_last[:k],
            k,
        )

    def append_sample(self, t: float, vals: list, raw: bytes) -> None:
        """Append one sample and archive overflow buckets if bounded."""
        t = float(t)
        if self._len > 0:
            last_t = float(self._t_buf[self._start + self._len - 1])
            if t < last_t:
                t = last_t
        yv = _display_y(vals, self.var.count)
        if self.maxlen is not None and self._len >= self.maxlen:
            old_t = float(self._t_buf[self._start])
            old_y = float(self._y_buf[self._start])
            self._start += 1
            self._len -= 1
            self._mip_valid = False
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

        if self._start + self._len >= self._cap:
            if self.maxlen is None:
                self._grow()
            else:
                self._compact_front()

        w_idx = self._start + self._len
        self._t_buf[w_idx] = t
        self._y_buf[w_idx] = yv
        if vals:
            self._ensure_val_buf(len(vals), vals)
            if self._v_buf is not None:
                try:
                    self._v_buf[w_idx, : len(vals)] = vals
                except (OverflowError, TypeError, ValueError):
                    self._v_is_int = False
                    self._v_dtype = np.float64
                    nb = np.empty((self._cap, self._v_ncols), dtype=np.float64)
                    nb[: w_idx] = self._v_buf[: w_idx]
                    self._v_buf = nb
                    self._v_buf[w_idx, : len(vals)] = vals
            self.last_vals = list(vals)
        elif self._v_buf is not None:
            self._v_buf[w_idx, :] = 0

        self._len += 1
        if self._mip_valid and self._start == 0 and (self._len - self._mip_covered) >= _MIP_BLOCK:
            b0 = self._mip_covered
            b1 = b0 + _MIP_BLOCK
            tb = self._t_buf[b0:b1]
            yb = self._y_buf[b0:b1]
            self._append_mip_block(
                float(tb[0]),
                float(tb[-1]),
                float(yb.min()),
                float(yb.max()),
                float(yb[-1]),
            )
            self._mip_covered = b1

        if math.isfinite(yv):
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
        self._start = 0
        self._len = 0
        self._v_buf = None
        self._v_ncols = 0
        self.last_vals = []
        self._pend = None
        self._arch.clear()
        self._mip_n = 0
        self._mip_covered = 0
        self._mip_valid = True
        self._yinit = False
        self._ylo = self._yhi = 0.0


def decimate_watch_item(
    item: WatchItem,
    lo: float,
    hi: float,
    width_px: int,
    render_style: str = "阶跃",
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, float, float]:
    """O(log N) binary window slice + vectorized NumPy / L1-pyramid min-max decimation.

    Returns ``(t_pts, ymin_pts, ymax_pts, ylast_pts, win_ylo, win_yhi)``.
    """
    max_buckets = max(200, int(width_px))
    ts = item.times_view()
    ys = item.disp_view()
    n = len(ts)

    # Include archived prefix buckets only when viewport reaches before exact tail
    arch_t = arch_min = arch_max = arch_last = None
    if item._arch and (n == 0 or lo <= float(ts[0])):
        a = np.asarray(item._arch, dtype=np.float64)
        a0 = max(0, int(np.searchsorted(a[:, 0], lo, side="left")) - 1)
        a1 = min(len(a), int(np.searchsorted(a[:, 0], hi, side="right")) + 1)
        if a1 > a0:
            sl = a[a0:a1]
            arch_t = sl[:, 0]
            arch_min = sl[:, 1]
            arch_max = sl[:, 2]
            arch_last = sl[:, 3]

    win_ylo = None
    win_yhi = None

    if n > 0:
        s0 = max(0, int(np.searchsorted(ts, lo, side="left")) - 1)
        s1 = min(n, int(np.searchsorted(ts, hi, side="right")) + 1)
        if s1 <= s0:
            s0 = max(0, min(n - 1, s0))
            s1 = s0 + 1
        m = s1 - s0
        if m > max_buckets * 128 and n >= _MIP_BLOCK * 2:
            # Million-point path: query 64-sample L1 pyramid for middle aligned region
            mt0, mt1, mmin, mmax, mlast, k = item.ensure_mipmap()
            b0 = (s0 + _MIP_BLOCK - 1) // _MIP_BLOCK
            b1 = min(k, s1 // _MIP_BLOCK)
            if b1 > b0 + 4:
                head_end = b0 * _MIP_BLOCK
                tail_start = b1 * _MIP_BLOCK
                t_parts = [ts[s0:head_end], mt1[b0:b1], ts[tail_start:s1]]
                mn_parts = [ys[s0:head_end], mmin[b0:b1], ys[tail_start:s1]]
                mx_parts = [ys[s0:head_end], mmax[b0:b1], ys[tail_start:s1]]
                ls_parts = [ys[s0:head_end], mlast[b0:b1], ys[tail_start:s1]]
                t_sub = np.concatenate(t_parts)
                mn_sub = np.concatenate(mn_parts)
                mx_sub = np.concatenate(mx_parts)
                ls_sub = np.concatenate(ls_parts)
            else:
                t_sub = ts[s0:s1]
                mn_sub = mx_sub = ls_sub = ys[s0:s1]
        else:
            t_sub = ts[s0:s1]
            mn_sub = mx_sub = ls_sub = ys[s0:s1]

        win_ylo = float(np.min(mn_sub))
        win_yhi = float(np.max(mx_sub))
    else:
        t_sub = np.empty(0, dtype=np.float64)
        mn_sub = mx_sub = ls_sub = t_sub

    if arch_t is not None and len(arch_t) > 0:
        a_lo, a_hi = float(np.min(arch_min)), float(np.max(arch_max))
        win_ylo = a_lo if win_ylo is None else min(win_ylo, a_lo)
        win_yhi = a_hi if win_yhi is None else max(win_yhi, a_hi)
        t_sub = np.concatenate((arch_t, t_sub)) if len(t_sub) else arch_t
        mn_sub = np.concatenate((arch_min, mn_sub)) if len(mn_sub) else arch_min
        mx_sub = np.concatenate((arch_max, mx_sub)) if len(mx_sub) else arch_max
        ls_sub = np.concatenate((arch_last, ls_sub)) if len(ls_sub) else arch_last

    if len(t_sub) == 0:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, empty, empty, 0.0, 0.0

    if win_ylo is None or not math.isfinite(win_ylo):
        win_ylo = 0.0
    if win_yhi is None or not math.isfinite(win_yhi):
        win_yhi = 0.0

    if len(t_sub) <= max_buckets * 2:
        return t_sub, mn_sub, mx_sub, ls_sub, win_ylo, win_yhi

    span = max(1e-12, hi - lo)
    px = np.clip(np.floor((t_sub - lo) / span * max_buckets).astype(np.int64), 0, max_buckets - 1)
    breaks = np.flatnonzero(px[1:] != px[:-1]) + 1
    starts = np.concatenate(([0], breaks))
    ends = np.concatenate((breaks, [len(px)]))

    out_min = np.minimum.reduceat(mn_sub, starts)
    out_max = np.maximum.reduceat(mx_sub, starts)
    out_last = ls_sub[ends - 1]
    out_t = t_sub[ends - 1]

    if render_style == "折线":
        # Expand min/max envelope points per bucket in chronological order so dense peaks stay visible
        has_span = (ends - starts) > 1
        n_b = len(starts)
        t_list = np.empty(n_b * 2, dtype=np.float64)
        y_list = np.empty(n_b * 2, dtype=np.float64)
        idx_min = np.empty(n_b, dtype=np.int64)
        idx_max = np.empty(n_b, dtype=np.int64)
        # Fast vectorized min/max intra-bucket index approximation via min/max values for multi-sample buckets
        out_i = 0
        for b in range(n_b):
            a, e = int(starts[b]), int(ends[b])
            if not has_span[b]:
                t_list[out_i] = float(t_sub[a])
                y_list[out_i] = float(ls_sub[a])
                out_i += 1
            else:
                k_mn = a + int(np.argmin(mn_sub[a:e]))
                k_mx = a + int(np.argmax(mx_sub[a:e]))
                if k_mn == k_mx:
                    t_list[out_i] = float(t_sub[e - 1])
                    y_list[out_i] = float(ls_sub[e - 1])
                    out_i += 1
                elif k_mn < k_mx:
                    t_list[out_i] = float(t_sub[k_mn])
                    y_list[out_i] = float(mn_sub[k_mn])
                    t_list[out_i + 1] = float(t_sub[k_mx])
                    y_list[out_i + 1] = float(mx_sub[k_mx])
                    out_i += 2
                else:
                    t_list[out_i] = float(t_sub[k_mx])
                    y_list[out_i] = float(mx_sub[k_mx])
                    t_list[out_i + 1] = float(t_sub[k_mn])
                    y_list[out_i + 1] = float(mn_sub[k_mn])
                    out_i += 2
        del idx_min, idx_max
        t_res = t_list[:out_i]
        y_res = y_list[:out_i]
        return t_res, y_res, y_res, y_res, win_ylo, win_yhi

    return out_t, out_min, out_max, out_last, win_ylo, win_yhi


def sample_near(item: WatchItem, t: float) -> float | None:
    """Return display value nearest to timestamp t."""
    ts = item.times_view()
    disp = item.disp_view()
    n = len(ts)
    if n > 0:
        i = int(np.searchsorted(ts, t, side="left"))
        if i >= n:
            return float(disp[-1])
        if i == 0:
            return float(disp[0])
        if (t - float(ts[i - 1])) <= (float(ts[i]) - t):
            return float(disp[i - 1])
        return float(disp[i])
    if item._arch:
        for b in item._arch:
            if b[0] >= t:
                return float(b[3])
        return float(item._arch[-1][3])
    return None


def sample_at(item: WatchItem, t: float, render_style: str = "阶跃") -> float | None:
    """Return display value at timestamp t for cursor intersection."""
    ts = item.times_view()
    disp = item.disp_view()
    n = len(ts)
    if n > 0:
        i = int(np.searchsorted(ts, t, side="left"))
        if render_style == "阶跃":
            if i == 0:
                return float(disp[0])
            return float(disp[i - 1])
        if render_style == "折线":
            if i == 0:
                return float(disp[0])
            if i >= n:
                return float(disp[-1])
            dt = float(ts[i] - ts[i - 1])
            if dt <= 1e-12:
                return float(disp[i])
            alpha = (t - float(ts[i - 1])) / dt
            return float(disp[i - 1] + (disp[i] - disp[i - 1]) * alpha)
        return sample_near(item, t)
    return sample_near(item, t)


def fmt_dt_interval(dt_sec: float) -> tuple[str, str]:
    """Format cursor time delta (signed) and equivalent frequency 1/|dt|."""
    abs_dt = abs(float(dt_sec))
    sign = "-" if dt_sec < -1e-12 else ("+" if dt_sec > 1e-12 else "")
    if abs_dt < 1e-6:
        dt_str = f"{sign}{abs_dt * 1e9:.1f} ns" if abs_dt >= 1e-9 else "0.00 ms"
    elif abs_dt < 1e-3:
        dt_str = f"{sign}{abs_dt * 1e6:.1f} µs"
    elif abs_dt < 1.0:
        dt_str = f"{sign}{abs_dt * 1e3:.2f} ms"
    else:
        dt_str = f"{sign}{abs_dt:.4f} s"
    if abs_dt <= 1e-9:
        freq_str = "∞ Hz"
    else:
        f_hz = 1.0 / abs_dt
        if f_hz >= 1000.0:
            freq_str = f"{f_hz / 1000.0:.2f} kHz"
        elif f_hz >= 10.0:
            freq_str = f"{f_hz:.2f} Hz"
        else:
            freq_str = f"{f_hz:.3f} Hz"
    return dt_str, freq_str


def compute_interval_stats(
    item: WatchItem,
    t_a: float,
    t_b: float,
    render_style: str = "阶跃",
) -> dict[str, float | int | None] | None:
    """Compute cursor values at t_a/t_b, B - A difference, and interval Mean/RMS/Min/Max/Pk-Pk."""
    val_a = sample_at(item, t_a, render_style)
    val_b = sample_at(item, t_b, render_style)
    delta = (
        float(val_b - val_a)
        if (val_a is not None and val_b is not None and np.isfinite(val_a) and np.isfinite(val_b))
        else None
    )

    t0, t1 = (float(t_a), float(t_b)) if t_a <= t_b else (float(t_b), float(t_a))
    ts = item.times_view()
    disp = item.disp_view()
    vals = np.empty(0, dtype=np.float64)
    if len(ts) > 0:
        i0 = int(np.searchsorted(ts, t0, side="left"))
        i1 = int(np.searchsorted(ts, t1, side="right"))
        if i1 > i0:
            sub = disp[i0:i1]
            ok = np.isfinite(sub)
            if ok.any():
                vals = sub[ok]

    filled = False
    if len(vals) > 0:
        vmin = float(vals.min())
        vmax = float(vals.max())
        mean_v = float(vals.mean())
        rms_v = float(np.sqrt(np.mean(vals * vals)))
        n_pts = int(len(vals))
        filled = True
    elif item._arch:
        buckets = [b for b in item._arch if t0 <= b[0] <= t1]
        if buckets:
            vmin = float(min(b[1] for b in buckets))
            vmax = float(max(b[2] for b in buckets))
            l_arr = np.array([b[3] for b in buckets], dtype=np.float64)
            mean_v = float(l_arr.mean())
            rms_v = float(np.sqrt(np.mean(l_arr * l_arr)))
            n_pts = len(buckets)
            filled = True
    if not filled:
        pts = [v for v in (val_a, val_b) if v is not None and np.isfinite(v)]
        if not pts:
            return None
        p_arr = np.array(pts, dtype=np.float64)
        vmin = float(p_arr.min())
        vmax = float(p_arr.max())
        mean_v = float(p_arr.mean())
        rms_v = float(np.sqrt(np.mean(p_arr * p_arr)))
        n_pts = len(pts)

    return {
        "n": n_pts,
        "val_a": val_a,
        "val_b": val_b,
        "delta": delta,
        "mean": mean_v,
        "rms": rms_v,
        "min": vmin,
        "max": vmax,
        "p2p": float(vmax - vmin),
    }


def hist_rate(item: WatchItem, display_hz: float | None = None) -> tuple[float, float]:
    """Compute actual capture rate (and fallback/display rate when requested)."""
    ts = item.times_view()
    if len(ts) >= 2 and float(ts[-1]) > float(ts[0]):
        actual = (len(ts) - 1) / float(ts[-1] - ts[0])
    else:
        actual = 0.0
    if display_hz is None:
        return (actual if actual > 0 else 200.0), actual
    disp = min(10000.0, max(1.0, float(display_hz)))
    return (actual if actual > 0 else disp), actual


def export_watch_csv(
    path: str | Path,
    items: list[WatchItem],
    mode: str = "raw",
    precision: int = 9,
    resample_hz: float | None = None,
) -> tuple[int, str]:
    """Export watched variables to CSV losslessly ('raw') or uniformly ('resample')."""
    items = [w for w in items if not w.var.is_struct]
    if not items:
        return 0, "无导出项"

    cols: list[str] = []
    for it in items:
        cols += _csv_columns(it)

    if mode == "resample":
        base = max(items, key=lambda w: w.sample_count)
        ts_base = base.times_view()
        if len(ts_base) < 2:
            mode = "raw"
        else:
            eff_hz, actual_hz = hist_rate(base, resample_hz)
            f = resample_hz if resample_hz is not None and resample_hz > 0 else max(1.0, actual_hz or eff_hz)
            ts0 = float(ts_base[0])
            ts1 = float(ts_base[-1])
            n = int((ts1 - ts0) * f) + 1
            grid_t = ts0 + np.arange(n, dtype=np.float64) / f
            idx_arrays = []
            vs_arrays = []
            for it in items:
                ts_i = it.times_view()
                if len(ts_i) == 0:
                    idx_arrays.append(None)
                    vs_arrays.append(None)
                else:
                    idxs = np.clip(np.searchsorted(ts_i, grid_t, side="right") - 1, 0, len(ts_i) - 1)
                    idx_arrays.append(idxs)
                    vs_arrays.append(it.values_view())
            prec = max(1, min(15, int(precision)))
            t_fmt = "{:.6f}" if f <= 2000.0 else "{:.7f}"
            with open(path, "w", newline="", encoding="utf-8") as fp:
                wr = csv.writer(fp)
                wr.writerow(["Index", "Time"] + cols)
                for k in range(n):
                    row = [k, t_fmt.format(float(grid_t[k]))]
                    for m_i, it in enumerate(items):
                        idxs = idx_arrays[m_i]
                        vs = vs_arrays[m_i]
                        if idxs is None:
                            row += [""] * it.var.count
                        elif vs is None:
                            vals = it.row_values(int(idxs[k]))
                            row += [_csv_num(v, prec) for v in vals]
                        else:
                            r = vs[int(idxs[k])]
                            if it._v_is_int:
                                row += [str(int(v)) for v in r]
                            else:
                                row += [_csv_num(float(v), prec) for v in r]
                    wr.writerow(row)
            return n, f"等间隔 {f:.1f} Hz"

    # Lossless 'raw' export: exact recorded timestamps & full values (plus archived prefix if present)
    prec = max(1, min(15, int(precision)))
    rows_written = 0

    with open(path, "w", newline="", encoding="utf-8") as fp:
        wr = csv.writer(fp)
        wr.writerow(["Index", "Time"] + cols)

        # Archived prefix rows (only when user enabled archive compression & buffer overflowed)
        arch_sources = [it._arch for it in items]
        if any(arch_sources):
            arch_cursors = [0] * len(items)
            arch_lens = [len(a) for a in arch_sources]
            last_arch: list[list[str]] = [[""] * it.var.count for it in items]
            while True:
                t_min = None
                for i, cur in enumerate(arch_cursors):
                    if cur < arch_lens[i]:
                        t_val = float(arch_sources[i][cur][0])
                        if t_min is None or t_val < t_min:
                            t_min = t_val
                if t_min is None:
                    break
                for i, cur in enumerate(arch_cursors):
                    while arch_cursors[i] < arch_lens[i] and float(arch_sources[i][arch_cursors[i]][0]) <= t_min + 1e-9:
                        yl = float(arch_sources[i][arch_cursors[i]][3])
                        if items[i].var.count == 1:
                            last_arch[i] = [_csv_num(yl, prec)]
                        else:
                            last_arch[i] = [_csv_num(yl, prec)] + [""] * (items[i].var.count - 1)
                        arch_cursors[i] += 1
                row = [rows_written, f"{t_min:.6f}"]
                for cell in last_arch:
                    row += cell
                wr.writerow(row)
                rows_written += 1

        # Exact unarchived samples
        ts_list = [it.times_view() for it in items]
        vs_list = [it.values_view() for it in items]
        ns = [len(ts) for ts in ts_list]
        if not any(ns):
            return rows_written, "原始无损"

        # Detect sub-millisecond capture so timestamp formatting keeps full resolution
        max_dt_prec = "{:.6f}"
        for ts in ts_list:
            if len(ts) >= 2:
                span = float(ts[-1] - ts[0])
                if span > 0 and (len(ts) - 1) / span > 1500.0:
                    max_dt_prec = "{:.7f}"
                    break

        if len(items) == 1:
            ts0 = ts_list[0]
            vs0 = vs_list[0]
            it0 = items[0]
            n0 = ns[0]
            is_int0 = it0._v_is_int
            for k in range(n0):
                t_val = float(ts0[k])
                if vs0 is not None:
                    r = vs0[k]
                    val_cells = [str(int(v)) for v in r] if is_int0 else [_csv_num(float(v), prec) for v in r]
                else:
                    val_cells = [_csv_num(v, prec) for v in it0.row_values(k)]
                wr.writerow([rows_written, max_dt_prec.format(t_val)] + val_cells)
                rows_written += 1
        else:
            cursors = [0] * len(items)
            last_cells: list[list[str]] = [[""] * it.var.count for it in items]
            while True:
                t_min = None
                for i in range(len(items)):
                    c = cursors[i]
                    if c < ns[i]:
                        tv = float(ts_list[i][c])
                        if t_min is None or tv < t_min:
                            t_min = tv
                if t_min is None:
                    break
                for i, it in enumerate(items):
                    c = cursors[i]
                    ts_i = ts_list[i]
                    while c < ns[i] and float(ts_i[c]) <= t_min + 1e-9:
                        vs_i = vs_list[i]
                        if vs_i is not None:
                            r = vs_i[c]
                            last_cells[i] = (
                                [str(int(v)) for v in r] if it._v_is_int else [_csv_num(float(v), prec) for v in r]
                            )
                        else:
                            last_cells[i] = [_csv_num(v, prec) for v in it.row_values(c)]
                        c += 1
                    cursors[i] = c
                row = [rows_written, max_dt_prec.format(t_min)]
                for cells in last_cells:
                    row += cells
                wr.writerow(row)
                rows_written += 1

    return rows_written, "原始无损"
