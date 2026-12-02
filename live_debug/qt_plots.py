"""XY Phase Portrait & real-time FFT Spectrum component views with collapsible frosted drawers."""

from __future__ import annotations

import math
import time
from typing import Callable

import numpy as np
from PySide6.QtCore import QLineF, QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QFont, QFontMetricsF, QPainter, QPen, QPixmap
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QDoubleSpinBox,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from .core import WatchItem, _fmt_probe_val, _fmt_y
from .qt_theme import (
    RightDrawerController,
    choose_color_qt,
    hex_to_rgba,
    is_frosted_grab,
    paint_canvas_backdrop,
)


def align_xy_series(
    item_x: WatchItem,
    item_y: WatchItem,
    win_secs: float,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Interpolate Y onto X timestamps over their overlapping recent [tmax - win_secs, tmax] window."""
    tx = item_x.times_view()
    yx = item_x.disp_view()
    ty = item_y.times_view()
    yy = item_y.disp_view()
    if len(tx) < 2 or len(ty) < 2:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, empty

    t_end = min(float(tx[-1]), float(ty[-1]))
    t_start = max(float(tx[0]), float(ty[0]), t_end - max(0.05, float(win_secs)))
    if t_end <= t_start:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, empty

    i0 = int(np.searchsorted(tx, t_start, side="left"))
    i1 = int(np.searchsorted(tx, t_end, side="right"))
    tx_w = tx[i0:i1]
    yx_w = yx[i0:i1]
    if len(tx_w) < 2:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, empty

    j0 = max(0, int(np.searchsorted(ty, t_start, side="left")) - 1)
    j1 = min(len(ty), int(np.searchsorted(ty, t_end, side="right")) + 1)
    ty_w = ty[j0:j1]
    yy_w = yy[j0:j1]
    if len(ty_w) < 2:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, empty

    yy_interp = np.interp(tx_w, ty_w, yy_w)
    ok = np.isfinite(yx_w) & np.isfinite(yy_interp)
    return tx_w[ok], yx_w[ok], yy_interp[ok]


def compute_fft_spectrum(
    t_arr: np.ndarray,
    y_arr: np.ndarray,
    window_fn: str = "Hann",
    remove_dc: bool = True,
    db_scale: bool = False,
) -> tuple[np.ndarray, np.ndarray, float, float]:
    """Compute uniformly resampled single-sided FFT magnitude spectrum & dominant peak."""
    if len(t_arr) < 16 or len(t_arr) != len(y_arr):
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, 0.0, 0.0
    ok = np.isfinite(t_arr) & np.isfinite(y_arr)
    t_v = t_arr[ok]
    y_v = y_arr[ok]
    n = len(t_v)
    if n < 16:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, 0.0, 0.0
    span = float(t_v[-1] - t_v[0])
    if span <= 1e-6:
        empty = np.empty(0, dtype=np.float64)
        return empty, empty, 0.0, 0.0

    fs = (n - 1) / span
    n_grid = min(16384, max(64, n))
    t_uni = np.linspace(float(t_v[0]), float(t_v[-1]), n_grid)
    sig = np.interp(t_uni, t_v, y_v)
    if remove_dc:
        sig = sig - np.mean(sig)

    if window_fn == "Hamming":
        win = np.hamming(n_grid)
    elif window_fn == "矩形":
        win = np.ones(n_grid, dtype=np.float64)
    else:
        win = np.hanning(n_grid)
    w_sum = max(1e-9, float(np.sum(win)))
    spec = np.fft.rfft(sig * win)
    mags = np.abs(spec) * (2.0 / w_sum)
    if len(mags) > 0:
        mags[0] *= 0.5  # DC bin has no conjugate mirror
    freqs = np.fft.rfftfreq(n_grid, d=span / max(1, n_grid - 1))

    if db_scale:
        mags = 20.0 * np.log10(np.maximum(mags, 1e-9))

    if len(freqs) > 1:
        start_k = 1 if remove_dc and len(freqs) > 1 else 0
        pk_rel = int(np.argmax(mags[start_k:])) + start_k
        pk_f = float(freqs[pk_rel])
        pk_val = float(mags[pk_rel])
    else:
        pk_f, pk_val = 0.0, 0.0
    return freqs, mags, pk_f, pk_val


class XYPlotCanvasWidget(QWidget):
    """Anti-aliased 2D XY phase-trajectory canvas."""

    def __init__(
        self,
        get_watch: Callable[[], list[WatchItem]],
        get_cfg: Callable[[], dict],
        on_fps: Callable[[int], None] | None = None,
    ) -> None:
        super().__init__()
        self._get_watch = get_watch
        self._get_cfg = get_cfg
        self._on_fps = on_fps
        self.setAttribute(Qt.WA_OpaquePaintEvent, True)
        self.setFocusPolicy(Qt.ClickFocus)
        self.setMouseTracking(True)

        self.x_var = ""
        self.y_var = ""
        self.win_secs = 4.0
        self.equal_aspect = False
        self.lock_bounds = False
        self.xmin_c, self.xmax_c = -1.0, 1.0
        self.ymin_c, self.ymax_c = -1.0, 1.0
        self.color = "#8AB4F8"
        self.line_width = 2.0

        self._frame_pix: QPixmap | None = None
        self._frame_key: tuple[int, int, float] = (0, 0, 1.0)
        self._paint_gen = 0
        self._fps_t0 = time.monotonic()
        self._fps_n = 0

    def paintEvent(self, _event) -> None:  # noqa: N802
        w, h = self.width(), self.height()
        dpr = float(self.devicePixelRatioF()) if hasattr(self, "devicePixelRatioF") else 1.0
        pw, ph = max(1, int(round(w * dpr))), max(1, int(round(h * dpr)))
        f_key = (pw, ph, round(dpr, 2))
        if is_frosted_grab() and self._frame_pix is not None and self._frame_key == f_key:
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return
        if self._frame_pix is None or self._frame_key != f_key:
            self._frame_pix = QPixmap(pw, ph)
            self._frame_pix.setDevicePixelRatio(dpr)
            self._frame_key = f_key

        cfg = self._get_cfg()
        p = QPainter(self._frame_pix)
        p.setRenderHint(QPainter.Antialiasing, True)
        paint_canvas_backdrop(p, QRectF(0.0, 0.0, float(w), float(h)), cfg)
        if w < 80 or h < 80:
            p.end()
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return

        fg_col = QColor(cfg.get("plot_fg", "#E2E2E9"))
        muted_col = QColor(cfg.get("muted", "#C4C6D0"))
        grid_col = QColor(cfg.get("grid", "#23262F"))

        left, right, top, bot = 58, 18, 22, 30
        xw = max(10.0, float(w - left - right))
        yh = max(10.0, float(h - top - bot))

        by_name = {it.var.name: it for it in self._get_watch() if not it.var.is_struct}
        ix = by_name.get(self.x_var)
        iy = by_name.get(self.y_var)
        if ix is None or iy is None:
            p.setPen(QPen(grid_col, 1))
            p.drawRect(left, top, int(xw), int(yh))
            p.setPen(muted_col)
            p.drawText(left, top, int(xw), int(yh), Qt.AlignCenter, "右上角 ⚙ XY相图 选择 X / Y 变量")
            p.end()
            self._paint_gen += 1
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return

        _t, xs, ys = align_xy_series(ix, iy, self.win_secs)
        if len(xs) < 2:
            p.setPen(QPen(grid_col, 1))
            p.drawRect(left, top, int(xw), int(yh))
            p.setPen(muted_col)
            p.drawText(left, top, int(xw), int(yh), Qt.AlignCenter, f"等待同步采样: {self.x_var} vs {self.y_var}")
            p.end()
            self._paint_gen += 1
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return

        if self.lock_bounds:
            xlo, xhi = self.xmin_c, self.xmax_c
            ylo, yhi = self.ymin_c, self.ymax_c
            if xhi <= xlo:
                xhi = xlo + 1.0
            if yhi <= ylo:
                yhi = ylo + 1.0
        else:
            xlo, xhi = float(xs.min()), float(xs.max())
            ylo, yhi = float(ys.min()), float(ys.max())
            if xhi - xlo < 1e-9:
                xlo, xhi = xlo - 0.5, xhi + 0.5
            if yhi - ylo < 1e-9:
                ylo, yhi = ylo - 0.5, yhi + 0.5
            xpad = (xhi - xlo) * 0.08
            ypad = (yhi - ylo) * 0.08
            xlo -= xpad; xhi += xpad
            ylo -= ypad; yhi += ypad

        if self.equal_aspect:
            xmid = 0.5 * (xlo + xhi)
            ymid = 0.5 * (ylo + yhi)
            ratio = (xhi - xlo) / max(1e-12, yhi - ylo)
            box_r = xw / max(1.0, yh)
            if ratio < box_r:
                half_x = 0.5 * (yhi - ylo) * box_r
                xlo, xhi = xmid - half_x, xmid + half_x
            else:
                half_y = 0.5 * (xhi - xlo) / box_r
                ylo, yhi = ymid - half_y, ymid + half_y

        p.setPen(QPen(grid_col, 1))
        for i in range(5):
            yy = top + yh * i / 4
            p.drawLine(QPointF(left, yy), QPointF(w - right, yy))
            xx = left + xw * i / 4
            p.drawLine(QPointF(xx, top), QPointF(xx, h - bot))
        p.drawRect(left, top, int(xw), int(yh))

        if xlo < 0 < xhi:
            xz = left + (0.0 - xlo) / (xhi - xlo) * xw
            p.setPen(QPen(grid_col, 1, Qt.DashLine))
            p.drawLine(QPointF(xz, top), QPointF(xz, h - bot))
        if ylo < 0 < yhi:
            yz = top + (yhi - 0.0) / (yhi - ylo) * yh
            p.setPen(QPen(grid_col, 1, Qt.DashLine))
            p.drawLine(QPointF(left, yz), QPointF(w - right, yz))

        axis_font = QFont("JetBrains Mono", 8)
        p.setFont(axis_font)
        p.setPen(muted_col)
        yspan = yhi - ylo
        xspan = xhi - xlo
        for i in range(5):
            yv = yhi - yspan * i / 4
            p.drawText(2, int(top + yh * i / 4) - 7, left - 6, 14, Qt.AlignRight | Qt.AlignVCenter, _fmt_y(yv, yspan))
            xv = xlo + xspan * i / 4
            p.drawText(int(left + xw * i / 4) - 28, h - bot + 4, 56, 18, Qt.AlignCenter, _fmt_y(xv, xspan))

        px = left + (xs - xlo) / max(1e-12, xspan) * xw
        py = top + (yhi - ys) / max(1e-12, yspan) * yh

        p.save()
        p.setClipRect(left, top, int(xw), int(yh))
        base_col = QColor(self.color)
        if not base_col.isValid():
            base_col = QColor("#8AB4F8")
        # Draw trail with 4 alpha bands for directional motion clarity while batching segments
        n = len(px)
        bands = 4 if n >= 16 else 1
        step = max(1, (n - 1) // bands)
        for bi in range(bands):
            s0 = bi * step
            s1 = (bi + 1) * step + 1 if bi < bands - 1 else n
            if s1 - s0 < 2:
                continue
            bc = QColor(base_col)
            bc.setAlpha(int(65 + 190 * ((bi + 1) / bands)))
            p.setPen(QPen(bc, self.line_width, Qt.SolidLine, Qt.RoundCap))
            xl = px[s0:s1].tolist()
            yl = py[s0:s1].tolist()
            segs = [QLineF(xl[k], yl[k], xl[k + 1], yl[k + 1]) for k in range(len(xl) - 1)]
            if segs:
                p.drawLines(segs)

        hx, hy = float(px[-1]), float(py[-1])
        glow = QColor(base_col)
        glow.setAlpha(95)
        p.setBrush(glow)
        p.setPen(Qt.NoPen)
        p.drawEllipse(QPointF(hx, hy), 7.5, 7.5)
        p.setBrush(base_col)
        p.setPen(QPen(fg_col, 1.2))
        p.drawEllipse(QPointF(hx, hy), 4.0, 4.0)
        p.restore()

        p.setPen(muted_col)
        p.drawText(
            QPointF(left + 8, top + 14),
            f"X: {self.x_var} ({xs[-1]:.4g})   Y: {self.y_var} ({ys[-1]:.4g})",
        )
        p.end()
        self._paint_gen += 1
        sp = QPainter(self)
        sp.drawPixmap(0, 0, self._frame_pix)
        self._tick_fps()

    def _tick_fps(self) -> None:
        self._fps_n += 1
        t2 = time.monotonic()
        if t2 - self._fps_t0 >= 0.5:
            fps = int(self._fps_n / (t2 - self._fps_t0))
            self._fps_n = 0
            self._fps_t0 = t2
            if self._on_fps is not None:
                self._on_fps(fps)


class XYPlotView(QWidget):
    """XY Phase Portrait window component with collapsible right frosted drawer."""

    def __init__(
        self,
        get_watch: Callable[[], list[WatchItem]],
        get_cfg: Callable[[], dict],
        get_symbol_names: Callable[[], list[str]],
        on_ensure_watch: Callable[[str], None] | None = None,
        on_watch_meta: Callable[[], None] | None = None,
        on_fps: Callable[[int], None] | None = None,
        state: dict | None = None,
    ) -> None:
        super().__init__()
        self._get_watch = get_watch
        self._get_cfg = get_cfg
        self._get_symbol_names = get_symbol_names
        self._on_ensure_watch = on_ensure_watch
        self._on_watch_meta = on_watch_meta

        self.canvas = XYPlotCanvasWidget(get_watch, get_cfg, on_fps=on_fps)
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)
        root.addWidget(self.canvas)

        self._drawer_ctl = RightDrawerController(
            self, self.canvas, get_cfg, closed_label="⚙ XY", target_width=310,
        )
        self.drawer = self._drawer_ctl.drawer
        self.toggle_btn = self._drawer_ctl.toggle_btn
        self._build_drawer()
        if isinstance(state, dict):
            self.load_state(state)
        self.apply_theme()

    def watched_names(self) -> list[str]:
        out = []
        for n in (self.canvas.x_var, self.canvas.y_var):
            if n and n not in out:
                out.append(n)
        return out

    def dump_state(self) -> dict:
        return {
            "x_var": self.canvas.x_var,
            "y_var": self.canvas.y_var,
            "win_secs": self.canvas.win_secs,
            "equal_aspect": self.canvas.equal_aspect,
            "lock_bounds": self.canvas.lock_bounds,
            "color": self.canvas.color,
            "xmin": self.canvas.xmin_c,
            "xmax": self.canvas.xmax_c,
            "ymin": self.canvas.ymin_c,
            "ymax": self.canvas.ymax_c,
        }

    def load_state(self, st: dict) -> None:
        self.x_cb.blockSignals(True)
        self.y_cb.blockSignals(True)
        self.canvas.x_var = str(st.get("x_var", ""))
        self.canvas.y_var = str(st.get("y_var", ""))
        self.x_cb.setCurrentText(self.canvas.x_var)
        self.y_cb.setCurrentText(self.canvas.y_var)
        self.x_cb.blockSignals(False)
        self.y_cb.blockSignals(False)
        self.canvas.win_secs = float(st.get("win_secs", 4.0))
        self.win_spin.setValue(self.canvas.win_secs)
        self.canvas.equal_aspect = bool(st.get("equal_aspect", False))
        self.eq_chk.setChecked(self.canvas.equal_aspect)
        self.canvas.lock_bounds = bool(st.get("lock_bounds", False))
        self.lock_chk.setChecked(self.canvas.lock_bounds)
        self.canvas.color = str(st.get("color", "#8AB4F8"))
        self.canvas.xmin_c = float(st.get("xmin", -1.0))
        self.canvas.xmax_c = float(st.get("xmax", 1.0))
        self.canvas.ymin_c = float(st.get("ymin", -1.0))
        self.canvas.ymax_c = float(st.get("ymax", 1.0))
        self._sync_col_btn()
        self.canvas.update()

    def refresh_symbol_choices(self) -> None:
        names = sorted(set(self._get_symbol_names()) | {it.var.name for it in self._get_watch() if not it.var.is_struct})
        for cb in (self.x_cb, self.y_cb):
            cur = cb.currentText()
            cb.blockSignals(True)
            cb.clear()
            cb.addItems(names)
            cb.setCurrentText(cur)
            cb.blockSignals(False)

    def _build_drawer(self) -> None:
        outer = QVBoxLayout(self.drawer)
        outer.setContentsMargins(12, 12, 12, 12)
        outer.setSpacing(8)
        hdr = QHBoxLayout()
        lbl = QLabel("XY 相图配置")
        lbl.setStyleSheet("font-weight: 700; font-size: 10.5pt;")
        hdr.addWidget(lbl)
        hdr.addStretch(1)
        close_b = QPushButton("收起 ▸")
        close_b.setObjectName("ghost")
        close_b.clicked.connect(self._drawer_ctl.toggle)
        hdr.addWidget(close_b)
        outer.addLayout(hdr)

        form = QFormLayout()
        form.setSpacing(8)
        self.x_cb = QComboBox()
        self.x_cb.setEditable(True)
        self.y_cb = QComboBox()
        self.y_cb.setEditable(True)
        self.x_cb.currentTextChanged.connect(self._on_vars_changed)
        self.y_cb.currentTextChanged.connect(self._on_vars_changed)
        form.addRow("X 轴变量", self.x_cb)
        form.addRow("Y 轴变量", self.y_cb)

        self.win_spin = QDoubleSpinBox()
        self.win_spin.setRange(0.2, 600.0)
        self.win_spin.setValue(4.0)
        self.win_spin.setSuffix(" s")
        self.win_spin.valueChanged.connect(self._on_cfg_changed)
        form.addRow("轨迹时长", self.win_spin)

        self.eq_chk = QCheckBox("等比例 (1:1)")
        self.eq_chk.toggled.connect(self._on_cfg_changed)
        form.addRow("比例", self.eq_chk)

        self.lock_chk = QCheckBox("锁定坐标范围")
        self.lock_chk.toggled.connect(self._on_cfg_changed)
        form.addRow("范围", self.lock_chk)

        self.xlo_e, self.xhi_e = QLineEdit("-1"), QLineEdit("1")
        self.ylo_e, self.yhi_e = QLineEdit("-1"), QLineEdit("1")
        for ed in (self.xlo_e, self.xhi_e, self.ylo_e, self.yhi_e):
            ed.setFixedWidth(56)
            ed.returnPressed.connect(self._on_bounds_edited)
        xr = QHBoxLayout(); xr.addWidget(self.xlo_e); xr.addWidget(QLabel("~")); xr.addWidget(self.xhi_e); xr.addStretch(1)
        yr = QHBoxLayout(); yr.addWidget(self.ylo_e); yr.addWidget(QLabel("~")); yr.addWidget(self.yhi_e); yr.addStretch(1)
        xw_box, yw_box = QWidget(), QWidget()
        xw_box.setLayout(xr); yw_box.setLayout(yr)
        form.addRow("X 范围", xw_box)
        form.addRow("Y 范围", yw_box)

        self.col_btn = QPushButton("轨迹颜色")
        self.col_btn.clicked.connect(self._pick_color)
        form.addRow("颜色", self.col_btn)

        outer.addLayout(form)
        outer.addStretch(1)
        self.refresh_symbol_choices()
        self._sync_col_btn()

    def _sync_col_btn(self) -> None:
        self.col_btn.setStyleSheet(f"border-left: 6px solid {self.canvas.color};")

    def _pick_color(self) -> None:
        c = choose_color_qt(self.window(), self.canvas.color, "XY 相图轨迹颜色")
        if c:
            self.canvas.color = c
            self._sync_col_btn()
            self.canvas.update()

    def _on_vars_changed(self) -> None:
        self.canvas.x_var = self.x_cb.currentText().strip()
        self.canvas.y_var = self.y_cb.currentText().strip()
        if self._on_ensure_watch is not None:
            if self.canvas.x_var:
                self._on_ensure_watch(self.canvas.x_var)
            if self.canvas.y_var:
                self._on_ensure_watch(self.canvas.y_var)
        if self._on_watch_meta is not None:
            self._on_watch_meta()
        self.canvas.update()

    def _on_cfg_changed(self) -> None:
        self.canvas.win_secs = float(self.win_spin.value())
        self.canvas.equal_aspect = self.eq_chk.isChecked()
        self.canvas.lock_bounds = self.lock_chk.isChecked()
        self.canvas.update()

    def _on_bounds_edited(self) -> None:
        try:
            self.canvas.xmin_c = float(self.xlo_e.text())
            self.canvas.xmax_c = float(self.xhi_e.text())
            self.canvas.ymin_c = float(self.ylo_e.text())
            self.canvas.ymax_c = float(self.yhi_e.text())
        except ValueError:
            return
        self.canvas.lock_bounds = True
        self.lock_chk.setChecked(True)
        self.canvas.update()

    def apply_theme(self) -> None:
        self._drawer_ctl.sync_theme()
        self.canvas.update()

    def resizeEvent(self, event) -> None:  # noqa: N802
        super().resizeEvent(event)
        self._drawer_ctl.on_resize()


class FFTCanvasWidget(QWidget):
    """Real-time multi-channel FFT magnitude spectrum canvas."""

    def __init__(
        self,
        get_watch: Callable[[], list[WatchItem]],
        get_cfg: Callable[[], dict],
        on_fps: Callable[[int], None] | None = None,
    ) -> None:
        super().__init__()
        self._get_watch = get_watch
        self._get_cfg = get_cfg
        self._on_fps = on_fps
        self.setAttribute(Qt.WA_OpaquePaintEvent, True)
        self.setFocusPolicy(Qt.ClickFocus)
        self.setMouseTracking(True)

        self.selected_vars: list[str] = []
        self.win_secs = 2.0
        self.window_fn = "Hann"
        self.db_scale = False
        self.remove_dc = True
        self.show_peaks = True

        self._hover_x: float | None = None
        self._view_freq: tuple[float, float, int, int, int, int, float, float] | None = None
        self._frame_pix: QPixmap | None = None
        self._frame_key: tuple[int, int, float] = (0, 0, 1.0)
        self._paint_gen = 0
        self._fps_t0 = time.monotonic()
        self._fps_n = 0

    def mouseMoveEvent(self, event) -> None:  # noqa: N802
        self._hover_x = float(event.position().x())
        self.update()

    def leaveEvent(self, _event) -> None:  # noqa: N802
        self._hover_x = None
        self.update()

    def paintEvent(self, _event) -> None:  # noqa: N802
        w, h = self.width(), self.height()
        dpr = float(self.devicePixelRatioF()) if hasattr(self, "devicePixelRatioF") else 1.0
        pw, ph = max(1, int(round(w * dpr))), max(1, int(round(h * dpr)))
        f_key = (pw, ph, round(dpr, 2))
        if is_frosted_grab() and self._frame_pix is not None and self._frame_key == f_key:
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return
        if self._frame_pix is None or self._frame_key != f_key:
            self._frame_pix = QPixmap(pw, ph)
            self._frame_pix.setDevicePixelRatio(dpr)
            self._frame_key = f_key

        cfg = self._get_cfg()
        p = QPainter(self._frame_pix)
        p.setRenderHint(QPainter.Antialiasing, True)
        paint_canvas_backdrop(p, QRectF(0.0, 0.0, float(w), float(h)), cfg)
        if w < 80 or h < 80:
            p.end()
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return

        fg_col = QColor(cfg.get("plot_fg", "#E2E2E9"))
        muted_col = QColor(cfg.get("muted", "#C4C6D0"))
        grid_col = QColor(cfg.get("grid", "#23262F"))
        left, right, top, bot = 56, 18, 24, 30
        xw = max(10.0, float(w - left - right))
        yh = max(10.0, float(h - top - bot))

        all_items = [it for it in self._get_watch() if it.visible and not it.var.is_struct]
        if self.selected_vars:
            wanted = set(self.selected_vars)
            items = [it for it in all_items if it.var.name in wanted]
        else:
            items = all_items[:4]

        spectra: list[tuple[WatchItem, np.ndarray, np.ndarray, float, float]] = []
        for it in items:
            ts = it.times_view()
            ys = it.disp_view()
            if len(ts) < 16:
                continue
            t_hi = float(ts[-1])
            t_lo = t_hi - max(0.1, self.win_secs)
            i0 = int(np.searchsorted(ts, t_lo, side="left"))
            freqs, mags, pk_f, pk_val = compute_fft_spectrum(
                ts[i0:], ys[i0:], self.window_fn, self.remove_dc, self.db_scale,
            )
            if len(freqs) >= 2:
                spectra.append((it, freqs, mags, pk_f, pk_val))

        if not spectra:
            p.setPen(QPen(grid_col, 1))
            p.drawRect(left, top, int(xw), int(yh))
            p.setPen(muted_col)
            hint = "右上角 ⚙ 频谱 添加变量并开始采样 (≥16 点)" if items else "右上角 ⚙ 频谱 选择分析变量"
            p.drawText(left, top, int(xw), int(yh), Qt.AlignCenter, hint)
            p.end()
            self._paint_gen += 1
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            return

        fmax = max(float(sp[1][-1]) for sp in spectra)
        if fmax <= 1e-6:
            fmax = 1.0
        ymin = min(float(sp[2].min()) for sp in spectra)
        ymax = max(float(sp[2].max()) for sp in spectra)
        if not self.db_scale:
            ymin = min(0.0, ymin)
        if ymax - ymin < 1e-9:
            ymax = ymin + 1.0
        ypad = (ymax - ymin) * 0.1
        ymax += ypad
        if self.db_scale:
            ymin -= ypad * 0.5

        p.setPen(QPen(grid_col, 1))
        for i in range(5):
            yy = top + yh * i / 4
            p.drawLine(QPointF(left, yy), QPointF(w - right, yy))
        for i in range(6):
            xx = left + xw * i / 5
            p.drawLine(QPointF(xx, top), QPointF(xx, h - bot))
        p.drawRect(left, top, int(xw), int(yh))

        axis_font = QFont("JetBrains Mono", 8)
        p.setFont(axis_font)
        p.setPen(muted_col)
        yspan = ymax - ymin
        for i in range(5):
            yv = ymax - yspan * i / 4
            p.drawText(2, int(top + yh * i / 4) - 7, left - 6, 14, Qt.AlignRight | Qt.AlignVCenter, _fmt_y(yv, yspan))
        for i in range(6):
            fv = fmax * i / 5
            p.drawText(int(left + xw * i / 5) - 28, h - bot + 4, 56, 18, Qt.AlignCenter, f"{fv:.1f}Hz" if fmax < 100 else f"{fv:.0f}Hz")

        p.save()
        p.setClipRect(left, top, int(xw), int(yh))
        lw = float(cfg.get("wave_line_width", 1.8))
        for it, freqs, mags, pk_f, pk_val in spectra:
            col = QColor(it.color)
            p.setPen(QPen(col, lw, Qt.SolidLine, Qt.RoundCap))
            px_l = (left + freqs / fmax * xw).tolist()
            py_l = (top + (ymax - mags) / yspan * yh).tolist()
            segs = [QLineF(px_l[k], py_l[k], px_l[k + 1], py_l[k + 1]) for k in range(len(px_l) - 1)]
            if segs:
                p.drawLines(segs)
            if self.show_peaks and pk_f > 0.0:
                pkx = left + pk_f / fmax * xw
                pky = top + (ymax - pk_val) / yspan * yh
                p.setBrush(col)
                p.setPen(Qt.NoPen)
                p.drawEllipse(QPointF(pkx, pky), 3.6, 3.6)
                p.setPen(col)
                unit = "dB" if self.db_scale else ""
                p.drawText(QPointF(min(w - right - 95, pkx + 6), max(top + 14, pky - 4)), f"{pk_f:.1f}Hz ({pk_val:.2g}{unit})")
        p.restore()

        if self._hover_x is not None and left <= self._hover_x <= w - right:
            hx = float(self._hover_x)
            hf = (hx - left) / max(1.0, xw) * fmax
            p.setPen(QPen(muted_col, 1.0, Qt.DashLine))
            p.drawLine(QPointF(hx, top), QPointF(hx, h - bot))
            p.setPen(fg_col)
            p.drawText(QPointF(min(w - right - 90, hx + 6), top + 14), f"f = {hf:.2f} Hz")

        p.end()
        self._paint_gen += 1
        sp = QPainter(self)
        sp.drawPixmap(0, 0, self._frame_pix)
        self._tick_fps()

    def _tick_fps(self) -> None:
        self._fps_n += 1
        t2 = time.monotonic()
        if t2 - self._fps_t0 >= 0.5:
            fps = int(self._fps_n / (t2 - self._fps_t0))
            self._fps_n = 0
            self._fps_t0 = t2
            if self._on_fps is not None:
                self._on_fps(fps)


class FFTView(QWidget):
    """Real-time FFT Spectrum window component with collapsible frosted drawer."""

    def __init__(
        self,
        get_watch: Callable[[], list[WatchItem]],
        get_cfg: Callable[[], dict],
        on_pick_add: Callable[[Callable[[str], None]], None] | None = None,
        on_watch_meta: Callable[[], None] | None = None,
        on_ensure_watch: Callable[[str], None] | None = None,
        on_fps: Callable[[int], None] | None = None,
        state: dict | None = None,
    ) -> None:
        super().__init__()
        self._get_watch = get_watch
        self._get_cfg = get_cfg
        self._on_pick_add = on_pick_add
        self._on_watch_meta = on_watch_meta
        self._on_ensure_watch = on_ensure_watch

        self.canvas = FFTCanvasWidget(get_watch, get_cfg, on_fps=on_fps)
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)
        root.addWidget(self.canvas)

        self._drawer_ctl = RightDrawerController(
            self, self.canvas, get_cfg, closed_label="⚙ 频谱", target_width=320,
        )
        self.drawer = self._drawer_ctl.drawer
        self.toggle_btn = self._drawer_ctl.toggle_btn
        self._build_drawer()
        if isinstance(state, dict):
            self.load_state(state)
        self.apply_theme()

    def watched_names(self) -> list[str]:
        return list(self.canvas.selected_vars)

    def dump_state(self) -> dict:
        return {
            "vars": list(self.canvas.selected_vars),
            "win_secs": self.canvas.win_secs,
            "window_fn": self.canvas.window_fn,
            "db_scale": self.canvas.db_scale,
            "remove_dc": self.canvas.remove_dc,
            "show_peaks": self.canvas.show_peaks,
        }

    def load_state(self, st: dict) -> None:
        vlist = st.get("vars")
        if isinstance(vlist, list):
            self.canvas.selected_vars = [str(v) for v in vlist if v]
        self.canvas.win_secs = float(st.get("win_secs", 2.0))
        self.win_spin.setValue(self.canvas.win_secs)
        self.canvas.window_fn = str(st.get("window_fn", "Hann"))
        self.win_fn_cb.setCurrentText(self.canvas.window_fn)
        self.canvas.db_scale = bool(st.get("db_scale", False))
        self.db_chk.setChecked(self.canvas.db_scale)
        self.canvas.remove_dc = bool(st.get("remove_dc", True))
        self.dc_chk.setChecked(self.canvas.remove_dc)
        self.canvas.show_peaks = bool(st.get("show_peaks", True))
        self.pk_chk.setChecked(self.canvas.show_peaks)
        self.refresh_var_list()
        self.canvas.update()

    def add_var(self, name: str) -> None:
        if name and name not in self.canvas.selected_vars:
            self.canvas.selected_vars.append(name)
            if self._on_ensure_watch is not None:
                self._on_ensure_watch(name)
            self.refresh_var_list()
            if self._on_watch_meta is not None:
                self._on_watch_meta()
            self.canvas.update()

    def remove_var(self, name: str) -> None:
        if name in self.canvas.selected_vars:
            self.canvas.selected_vars.remove(name)
            self.refresh_var_list()
            if self._on_watch_meta is not None:
                self._on_watch_meta()
            self.canvas.update()

    def _build_drawer(self) -> None:
        outer = QVBoxLayout(self.drawer)
        outer.setContentsMargins(12, 12, 12, 12)
        outer.setSpacing(8)
        hdr = QHBoxLayout()
        lbl = QLabel("FFT 频谱配置")
        lbl.setStyleSheet("font-weight: 700; font-size: 10.5pt;")
        hdr.addWidget(lbl)
        hdr.addStretch(1)
        close_b = QPushButton("收起 ▸")
        close_b.setObjectName("ghost")
        close_b.clicked.connect(self._drawer_ctl.toggle)
        hdr.addWidget(close_b)
        outer.addLayout(hdr)

        vh = QHBoxLayout()
        vh.addWidget(QLabel("窗口变量"))
        vh.addStretch(1)
        add_btn = QPushButton("+ 添加变量")
        add_btn.setObjectName("primary")
        add_btn.clicked.connect(self._request_add_var)
        vh.addWidget(add_btn)
        outer.addLayout(vh)

        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.NoFrame)
        scroll.setMaximumHeight(160)
        self.var_list_host = QWidget()
        self.var_list_lay = QVBoxLayout(self.var_list_host)
        self.var_list_lay.setContentsMargins(0, 0, 0, 0)
        self.var_list_lay.setSpacing(4)
        self.var_list_lay.addStretch(1)
        scroll.setWidget(self.var_list_host)
        outer.addWidget(scroll)

        form = QFormLayout()
        form.setSpacing(8)
        self.win_spin = QDoubleSpinBox()
        self.win_spin.setRange(0.2, 60.0)
        self.win_spin.setValue(2.0)
        self.win_spin.setSuffix(" s")
        self.win_spin.valueChanged.connect(self._on_cfg_changed)
        form.addRow("分析窗", self.win_spin)

        self.win_fn_cb = QComboBox()
        self.win_fn_cb.addItems(["Hann", "Hamming", "矩形"])
        self.win_fn_cb.currentTextChanged.connect(self._on_cfg_changed)
        form.addRow("窗函数", self.win_fn_cb)

        self.db_chk = QCheckBox("对数幅值 (dB)")
        self.db_chk.toggled.connect(self._on_cfg_changed)
        form.addRow("纵轴", self.db_chk)

        self.dc_chk = QCheckBox("去除直流偏置")
        self.dc_chk.setChecked(True)
        self.dc_chk.toggled.connect(self._on_cfg_changed)
        form.addRow("DC", self.dc_chk)

        self.pk_chk = QCheckBox("标注主频峰值")
        self.pk_chk.setChecked(True)
        self.pk_chk.toggled.connect(self._on_cfg_changed)
        form.addRow("峰值", self.pk_chk)

        outer.addLayout(form)
        outer.addStretch(1)
        self.refresh_var_list()

    def _request_add_var(self) -> None:
        if self._on_pick_add is not None:
            self._on_pick_add(self.add_var)

    def refresh_var_list(self) -> None:
        while self.var_list_lay.count() > 1:
            it = self.var_list_lay.takeAt(0)
            if it.widget() is not None:
                it.widget().deleteLater()
        by_name = {w.var.name: w for w in self._get_watch() if not w.var.is_struct}
        if not self.canvas.selected_vars:
            hint = QLabel("未指定变量（默认分析前 4 路可见信号）")
            hint.setObjectName("muted")
            hint.setWordWrap(True)
            self.var_list_lay.insertWidget(0, hint)
            return
        cfg = self._get_cfg()
        eb = hex_to_rgba(cfg.get("entry_bg", "#23293A"), 120)
        for name in self.canvas.selected_vars:
            row = QWidget()
            row.setStyleSheet(f"background-color: {eb}; border-radius: 8px;")
            rl = QHBoxLayout(row)
            rl.setContentsMargins(8, 3, 6, 3)
            rl.setSpacing(6)
            w_item = by_name.get(name)
            dot = QLabel()
            dot.setFixedSize(8, 8)
            col = w_item.color if w_item is not None else "#8AB4F8"
            dot.setStyleSheet(f"background-color: {col}; border-radius: 4px;")
            rl.addWidget(dot)
            rl.addWidget(QLabel(name), 1)
            rm = QPushButton("✕")
            rm.setObjectName("ghost")
            rm.setFixedSize(20, 20)
            rm.setStyleSheet("padding: 0px;")
            rm.clicked.connect(lambda _=False, n=name: self.remove_var(n))
            rl.addWidget(rm)
            self.var_list_lay.insertWidget(self.var_list_lay.count() - 1, row)

    def _on_cfg_changed(self) -> None:
        self.canvas.win_secs = float(self.win_spin.value())
        self.canvas.window_fn = self.win_fn_cb.currentText()
        self.canvas.db_scale = self.db_chk.isChecked()
        self.canvas.remove_dc = self.dc_chk.isChecked()
        self.canvas.show_peaks = self.pk_chk.isChecked()
        self.canvas.update()

    def apply_theme(self) -> None:
        self._drawer_ctl.sync_theme()
        self.refresh_var_list()
        self.canvas.update()

    def resizeEvent(self, event) -> None:  # noqa: N802
        super().resizeEvent(event)
        self._drawer_ctl.on_resize()
