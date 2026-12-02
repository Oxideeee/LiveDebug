"""Full-screen PySide6 QPainter waveform canvas with peak envelope, smooth lines & crosshair."""

from __future__ import annotations

import time
from typing import Callable

import numpy as np
from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QFont, QFontMetricsF, QPainter, QPainterPath, QPen, QPixmap
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QDoubleSpinBox,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

from .core import WatchItem, _fmt_y, sample_at
from .qt_theme import is_frosted_grab, make_themed_menu, paint_canvas_backdrop


class WaveCanvasWidget(QWidget):
    """High-FPS anti-aliased waveform canvas with pan, wheel zoom, and crosshair."""

    def __init__(self, get_watch: Callable[[], list[WatchItem]], get_cfg: Callable[[], dict],
                 on_fps: Callable[[int], None] | None = None) -> None:
        super().__init__()
        self._get_watch = get_watch
        self._get_cfg = get_cfg
        self._on_fps = on_fps
        self.setAttribute(Qt.WA_OpaquePaintEvent, True)
        self.setFocusPolicy(Qt.ClickFocus)
        self.setMouseTracking(True)

        cfg = get_cfg()
        self.display_hz = float(cfg.get("default_wave_hz", 200))
        self.win_secs = 2.0
        self.fit_width = False
        self.render_style = str(cfg.get("wave_style", "阶跃"))  # 阶跃 / 折线 / 散点
        self.yscale_mode = "当前Y"  # 当前Y / 全局Y / 锁定Y
        self.ymin_custom = -1.0
        self.ymax_custom = 1.0

        self._pan_off = 0.0
        self._hover_x: float | None = None
        self._markers: list[float] = []
        self._drag: tuple[float, float] | None = None
        self._view: tuple[float, float, float, int, int, int, int] | None = None
        self._frame_pix: QPixmap | None = None
        self._frame_key: tuple[int, int, float] = (0, 0, 1.0)
        self._paint_gen: int = 0
        self._fps_t0 = time.monotonic()
        self._fps_n = 0

    def reset_view(self) -> None:
        self._pan_off = 0.0
        self._hover_x = None
        self._markers.clear()
        self._view = None
        self.update()

    def _pixel_to_time(self, x: float) -> float | None:
        if self._view is None:
            return None
        lo, hi, xw, left, right, _top, _bot = self._view
        if not (left <= x <= self.width() - right) or xw <= 1.0:
            return None
        return lo + (x - left) / xw * (hi - lo)

    def _find_near_marker(self, x: float, tol_px: float = 9.0) -> int:
        if self._view is None or not self._markers:
            return -1
        lo, hi, xw, left, right, _top, _bot = self._view
        span = hi - lo
        if span <= 1e-12 or xw <= 1.0:
            return -1
        best_i = -1
        best_d = tol_px + 1.0
        for i, tm in enumerate(self._markers):
            mx = left + (tm - lo) / span * xw
            d = abs(mx - x)
            if d < best_d and d <= tol_px:
                best_d = d
                best_i = i
        return best_i

    def mousePressEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.LeftButton:
            self._drag = (event.position().x(), self._pan_off)
            self.setCursor(Qt.ClosedHandCursor)
        elif event.button() == Qt.MiddleButton:
            x = float(event.position().x())
            hit = self._find_near_marker(x)
            if hit >= 0:
                self._markers.pop(hit)
                self.update()
            else:
                tm = self._pixel_to_time(x)
                if tm is not None:
                    self._markers.append(tm)
                    self._markers.sort()
                    self.update()

    def contextMenuEvent(self, event) -> None:  # noqa: N802
        cfg = self._get_cfg()
        menu = make_themed_menu(self, cfg)
        x = float(event.position().x())
        hit = self._find_near_marker(x)
        if hit >= 0:
            menu.addAction("删除此时间标记", lambda idx=hit: (self._markers.pop(idx), self.update()))
        else:
            tm = self._pixel_to_time(x)
            if tm is not None:
                menu.addAction("标记此处时间点 (中键)", lambda t=tm: (self._markers.append(t), self._markers.sort(), self.update()))
        if self._markers:
            menu.addAction(f"清除全部标记 ({len(self._markers)})", lambda: (self._markers.clear(), self.update()))
            menu.addSeparator()
        menu.addAction("重置视角", self.reset_view)
        menu.exec(event.globalPos())

    def mouseReleaseEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.LeftButton:
            self._drag = None
            self.unsetCursor()

    def mouseMoveEvent(self, event) -> None:  # noqa: N802
        x = event.position().x()
        self._hover_x = x
        if self._drag is not None and self._view is not None:
            x0, p0 = self._drag
            lo, hi, xw, *_ = self._view
            dt = (x - x0) / max(1.0, xw) * (hi - lo)
            self._pan_off = max(0.0, p0 + dt)
        self.update()

    def leaveEvent(self, _event) -> None:  # noqa: N802
        self._hover_x = None
        self.update()

    def wheelEvent(self, event) -> None:  # noqa: N802
        if self.fit_width:
            return
        dy = event.angleDelta().y()
        if dy == 0:
            return
        factor = 0.85 if dy > 0 else 1.18
        self.win_secs = max(0.2, min(600.0, self.win_secs * factor))
        if hasattr(self, "on_win_changed") and callable(self.on_win_changed):
            self.on_win_changed(self.win_secs)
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

        items = [it for it in self._get_watch()
                 if it.visible and not it.var.is_struct and (it.history or it._arch)]

        fg_col = QColor(cfg.get("plot_fg", "#E2E2E9"))
        muted_col = QColor(cfg.get("muted", "#C4C6D0"))
        grid_col = QColor(cfg.get("grid", "#23262F"))
        line_w = float(cfg.get("wave_line_width", 1.8))

        left, right, top, bot = 56, 18, 26, 28
        xw = max(10.0, float(w - left - right))
        yh = max(10.0, float(h - top - bot))

        if not items:
            self._draw_grid_only(p, left, top, w - right, h - bot, grid_col)
            p.setPen(muted_col)
            p.drawText(left, top, int(xw), int(yh), Qt.AlignCenter, "Ctrl+K 添加变量")
            p.end()
            self._paint_gen += 1
            sp = QPainter(self)
            sp.drawPixmap(0, 0, self._frame_pix)
            self._tick_fps()
            return

        tmax = max((it.history[-1][0] if it.history else it._arch[-1][0]) for it in items)
        tmin = min((it._times[0] if it._times else (it._arch[0][0] if it._arch else 0.0))
                   for it in items)
        if self.fit_width:
            self._pan_off = 0.0
            pad = max(0.2, (tmax - tmin) * 0.02)
            lo, hi = tmin - pad, tmax + pad
        else:
            win = max(0.2, self.win_secs)
            maxpan = max(0.0, (tmax - tmin) - win)
            if self._pan_off > maxpan:
                self._pan_off = maxpan
            hi = tmax - self._pan_off
            lo = hi - win
        if abs(hi - lo) < 1e-9:
            lo, hi = hi - 0.5, hi + 0.5

        byname = {it.var.name: it for it in items}
        series = []
        win_lo_y: dict[str, tuple[float, float]] = {}
        cap = max(400, int(xw))

        for it in items:
            hist = it.history
            disp = it._disp
            pts = []
            for b in reversed(it._arch):
                if b[0] < lo:
                    break
                pts.append(b)
            n = len(hist)
            est = n
            ts = it._times
            if n and ts[-1] > ts[0]:
                total_span = ts[-1] - ts[0]
                window_span = min(hi - lo, total_span)
                est = max(1, int(n * (window_span / total_span)))
            stride = max(1, est // 24000)
            i = 0
            cmin = cmax = None
            chunk_t = chunk_y = 0.0
            for (t, _v), y in zip(reversed(hist), reversed(disp)):
                if t < lo:
                    break
                k = i % stride
                if k == 0:
                    cmin = cmax = y
                    chunk_t, chunk_y = t, y
                else:
                    if y < cmin:
                        cmin = y
                    if y > cmax:
                        cmax = y
                if k == stride - 1:
                    pts.append((chunk_t, cmin, cmax, chunk_y))
                    cmin = cmax = None
                i += 1
            if cmin is not None:
                pts.append((chunk_t, cmin, cmax, chunk_y))
            if not pts:
                if hist:
                    pts = [(hist[-1][0], disp[-1], disp[-1], disp[-1])]
                elif it._arch:
                    b = it._arch[-1]
                    pts = [(b[0], b[3], b[3], b[3])]
                else:
                    pts = [(0.0, 0.0, 0.0, 0.0)]
            pts.reverse()

            wlo = whi = None
            k = max(1, len(pts) // cap)
            agg = []
            cmin = cmax = None
            cnt = 0
            for t, ymn, ymx, yl in pts:
                if wlo is None or ymn < wlo:
                    wlo = ymn
                if whi is None or ymx > whi:
                    whi = ymx
                if cmin is None or ymn < cmin:
                    cmin = ymn
                if cmax is None or ymx > cmax:
                    cmax = ymx
                cnt += 1
                if cnt == k:
                    agg.append((t, cmin, cmax, yl))
                    cmin = cmax = None
                    cnt = 0
            if cnt:
                agg.append((pts[-1][0], cmin, cmax, pts[-1][3]))
            win_lo_y[it.var.name] = (wlo, whi)
            label = it.var.name if it.var.count == 1 else f"|{it.var.name}|"
            series.append((it.var.name, label, it.color, agg))

        ymin = ymax = None
        if self.yscale_mode == "锁定Y":
            ymin, ymax = self.ymin_custom, self.ymax_custom
            if not (np.isfinite(ymin) and np.isfinite(ymax)):
                ymin = ymax = None
            elif ymax <= ymin:
                ymin, ymax = ymax, ymin
        if ymin is None:
            for key, _lbl, _col, _pts in series:
                it = byname[key]
                if self.yscale_mode == "全局Y" and it._yinit:
                    lo_y, hi_y = it._ylo, it._yhi
                else:
                    lo_y, hi_y = win_lo_y[key]
                if ymin is None or lo_y < ymin:
                    ymin = lo_y
                if ymax is None or hi_y > ymax:
                    ymax = hi_y
        if ymin is None:
            ymin, ymax = -1.0, 1.0
        if ymax - ymin < 1e-9:
            ymin, ymax = ymin - 0.5, ymax + 0.5
        if self.yscale_mode != "锁定Y":
            ypad = (ymax - ymin) * 0.08
            ymin -= ypad
            ymax += ypad

        def X(t: float) -> float:
            return left + (t - lo) / (hi - lo) * xw

        def Y(y: float) -> float:
            return top + (ymax - y) / (ymax - ymin) * yh

        self._view = (lo, hi, xw, left, right, top, bot)

        p.setPen(QPen(grid_col, 1))
        for i in range(5):
            yy = top + yh * i / 4
            p.drawLine(left, int(yy), w - right, int(yy))
        for i in range(6):
            xx = left + xw * i / 5
            p.drawLine(int(xx), top, int(xx), h - bot)
        p.drawRect(left, top, int(xw), int(yh))

        if ymin < 0 < ymax:
            p.setPen(QPen(grid_col, 1, Qt.DashLine))
            yz = Y(0.0)
            p.drawLine(left, int(yz), w - right, int(yz))

        p.setFont(QFont("JetBrains Mono", 8))
        p.setPen(muted_col)
        span = ymax - ymin
        for i in range(5):
            yv = ymax - span * i / 4
            yy = top + yh * i / 4
            p.drawText(4, int(yy) - 7, left - 10, 14, Qt.AlignRight | Qt.AlignVCenter, _fmt_y(yv, span))
        for i in range(6):
            tv = lo + (hi - lo) * i / 5
            xx = left + xw * i / 5
            p.drawText(int(xx) - 28, h - bot + 4, 56, 18, Qt.AlignCenter, f"{tv:.2f}")

        p.save()
        p.setClipRect(left, top, int(xw), int(yh))
        for _key, _label, color, bpts in series:
            p.setPen(QPen(QColor(color), line_w))
            if self.render_style == "散点":
                r = max(1.5, line_w)
                for t, _cmin, _cmax, clast in bpts:
                    px = min(w - right - 1, max(left, X(t)))
                    yy = Y(clast)
                    p.drawEllipse(int(px - r), int(yy - r), int(r * 2), int(r * 2))
            elif self.render_style == "折线":
                if len(bpts) == 1:
                    px = min(w - right - 1, max(left, X(bpts[0][0])))
                    y0 = Y(bpts[0][3])
                    p.drawLine(int(px) - 2, int(y0), int(px) + 2, int(y0))
                else:
                    path = QPainterPath()
                    for idx_pt, (t, _cmin, _cmax, clast) in enumerate(bpts):
                        px = min(w - right - 1, max(left, X(t)))
                        yy = Y(clast)
                        if idx_pt == 0:
                            path.moveTo(px, yy)
                        else:
                            path.lineTo(px, yy)
                    p.drawPath(path)
            else:  # 阶跃
                if len(bpts) == 1:
                    px = min(w - right - 1, max(left, X(bpts[0][0])))
                    y0 = Y(bpts[0][3])
                    p.drawLine(int(px) - 2, int(y0), int(px) + 2, int(y0))
                else:
                    cols: dict[int, list[float]] = {}
                    for t, cmin0, cmax0, clast0 in bpts:
                        px = int(min(w - right - 1, max(left, X(t))))
                        c = cols.get(px)
                        if c is None:
                            cols[px] = [cmin0, cmax0, clast0]
                        else:
                            if cmin0 < c[0]:
                                c[0] = cmin0
                            if cmax0 > c[1]:
                                c[1] = cmax0
                            c[2] = clast0
                    path = QPainterPath()
                    prev_px = prev_last = None
                    started = False
                    for px in sorted(cols):
                        cmin, cmax, clast = cols[px]
                        if prev_px is None:
                            path.moveTo(px, Y(cmin))
                            path.lineTo(px, Y(cmax))
                            started = True
                        else:
                            path.lineTo(px, Y(prev_last))
                            cmin = min(cmin, prev_last)
                            cmax = max(cmax, prev_last)
                            if abs(cmax - cmin) > 1e-12:
                                path.lineTo(px, Y(cmin))
                                path.lineTo(px, Y(cmax))
                            path.lineTo(px, Y(clast))
                        prev_px, prev_last = px, clast
                    if started:
                        p.drawPath(path)
        p.restore()

        # Pinned middle-click time markers (vertical line + top timestamp + intersection values)
        pinned_xs: list[float] = []
        span_t = hi - lo
        if span_t > 1e-12:
            for t_m in self._markers:
                if lo <= t_m <= hi:
                    mx = left + (t_m - lo) / span_t * xw
                    pinned_xs.append(mx)
                    self._draw_time_probe(
                        p, mx, t_m, items, ymin, ymax,
                        left, right, top, bot, w, h, xw, yh,
                        cfg, fg_col, muted_col, pinned=True,
                    )

        # Transient mouse hover crosshair (skipped if directly on top of a pinned marker)
        if self._hover_x is not None and left <= self._hover_x <= w - right:
            hx = float(self._hover_x)
            if not any(abs(hx - px0) <= 5.0 for px0 in pinned_xs):
                t_cur = lo + (hx - left) / max(1.0, xw) * (hi - lo)
                self._draw_time_probe(
                    p, hx, t_cur, items, ymin, ymax,
                    left, right, top, bot, w, h, xw, yh,
                    cfg, fg_col, muted_col, pinned=False,
                )

        p.end()
        self._paint_gen += 1
        sp = QPainter(self)
        sp.drawPixmap(0, 0, self._frame_pix)
        self._tick_fps()

    def _draw_time_probe(
        self,
        p: QPainter,
        hx: float,
        t_cur: float,
        items: list[WatchItem],
        ymin: float,
        ymax: float,
        left: int,
        right: int,
        top: int,
        bot: int,
        w: int,
        h: int,
        xw: float,
        yh: float,
        cfg: dict,
        fg_col: QColor,
        muted_col: QColor,
        pinned: bool,
    ) -> None:
        is_dark = cfg.get("theme", "dark") == "dark"
        accent_col = QColor(cfg.get("accent", "#6EA8FE" if is_dark else "#2B5FD9"))
        card_bg = QColor(cfg.get("card_bg", "#1C212E" if is_dark else "#EDF0F7"))
        badge_bg = QColor(card_bg)
        badge_bg.setAlpha(234 if pinned else 224)
        plot_bg_col = QColor(cfg.get("plot_bg", "#131722"))

        if pinned:
            line_col = QColor(accent_col)
            line_col.setAlpha(220)
            p.setPen(QPen(line_col, 1.6, Qt.SolidLine))
            p.drawLine(QPointF(hx, float(top)), QPointF(hx, float(h - bot)))
        else:
            p.setPen(QPen(muted_col, 1.0, Qt.DashLine))
            p.drawLine(QPointF(hx, float(top)), QPointF(hx, float(h - bot)))

        # Time badge anchored above (pinned) or at top inside plot
        time_font = QFont("JetBrains Mono", 8, QFont.Bold if pinned else QFont.Normal)
        val_font = QFont("JetBrains Mono", 9, QFont.Bold)
        p.setFont(time_font)
        fm_t = QFontMetricsF(time_font)
        t_txt = f"t = {t_cur:.4f}s"
        tw = fm_t.horizontalAdvance(t_txt) + 12.0
        tx = max(float(left + 2), min(float(w - right) - tw - 2.0, hx - tw / 2.0))
        ty = 3.0 if pinned else float(top + 4)
        t_rect = QRectF(tx, ty, tw, 18.0)

        p.setBrush(badge_bg)
        if pinned:
            t_edge = QColor(accent_col)
            t_edge.setAlpha(200)
            p.setPen(QPen(t_edge, 1.2))
            p.drawRoundedRect(t_rect, 7.0, 7.0)
            p.drawLine(QPointF(hx, ty + 18.0), QPointF(hx, float(top)))
            p.setPen(accent_col if is_dark else fg_col)
        else:
            border_m = QColor(muted_col)
            border_m.setAlpha(95)
            p.setPen(QPen(border_m, 1.0))
            p.drawRoundedRect(t_rect, 7.0, 7.0)
            p.setPen(fg_col)
        p.drawText(t_rect, Qt.AlignCenter, t_txt)

        # Intersections with visible curves
        hits: list[tuple[float, float, str]] = []
        yspan = max(1e-12, ymax - ymin)
        for it in items:
            t_start = it._arch[0][0] if it._arch else (it._times[0] if it._times else None)
            t_end = it._times[-1] if it._times else (it._arch[-1][0] if it._arch else None)
            if t_start is None or t_end is None or t_cur < t_start - 1e-6 or t_cur > t_end + 1e-6:
                continue
            yv = sample_at(it, t_cur, self.render_style)
            if yv is None or not np.isfinite(yv):
                continue
            yy = top + (ymax - yv) / yspan * yh
            if top - 2 <= yy <= h - bot + 2:
                yy_clamped = max(float(top + 2), min(float(h - bot - 2), yy))
                hits.append((yy_clamped, yv, it.color))

        if not hits:
            return
        hits.sort(key=lambda h_it: h_it[0])
        pill_h = 18.0
        min_gap = 20.0
        y_min_lbl = float(top + (10.0 if pinned else 28.0))
        y_max_lbl = float(h - bot - 11.0)
        if y_max_lbl < y_min_lbl:
            y_min_lbl = float(top + 10.0)
            y_max_lbl = float(h - bot - 10.0)
        lbl_ys = [max(y_min_lbl, min(y_max_lbl, hy)) for hy, _, _ in hits]
        for idx_h in range(1, len(lbl_ys)):
            if lbl_ys[idx_h] < lbl_ys[idx_h - 1] + min_gap:
                lbl_ys[idx_h] = lbl_ys[idx_h - 1] + min_gap
        if lbl_ys[-1] > y_max_lbl:
            lbl_ys[-1] = y_max_lbl
            for idx_h in range(len(lbl_ys) - 2, -1, -1):
                if lbl_ys[idx_h] > lbl_ys[idx_h + 1] - min_gap:
                    lbl_ys[idx_h] = max(y_min_lbl, lbl_ys[idx_h + 1] - min_gap)

        p.setFont(val_font)
        fm_v = QFontMetricsF(val_font)
        for (yy, yv, col_hex), ly in zip(hits, lbl_ys):
            wcol = QColor(col_hex)
            halo = QColor(wcol)
            halo.setAlpha(95 if pinned else 75)
            p.setBrush(halo)
            p.setPen(Qt.NoPen)
            p.drawEllipse(QPointF(hx, yy), 7.0 if pinned else 6.5, 7.0 if pinned else 6.5)

            p.setBrush(wcol)
            p.setPen(QPen(plot_bg_col, 1.8))
            p.drawEllipse(QPointF(hx, yy), 4.2 if pinned else 4.0, 4.2 if pinned else 4.0)

            val_txt = f"{yv:.5g}"
            pw = fm_v.horizontalAdvance(val_txt) + 12.0
            px_r = hx + 10.0
            px_l = hx - 10.0 - pw
            px = px_r if px_r + pw <= w - right - 4 else max(float(left + 4), px_l)
            pill_rect = QRectF(px, ly - pill_h / 2.0, pw, pill_h)

            if abs(ly - yy) > 4.0:
                link_col = QColor(wcol)
                link_col.setAlpha(165 if pinned else 150)
                p.setPen(QPen(link_col, 1.0))
                edge_x = px if px > hx else px + pw
                p.drawLine(QPointF(hx, yy), QPointF(edge_x, ly))

            edge_col = QColor(wcol)
            edge_col.setAlpha(150 if pinned else 105)
            p.setBrush(badge_bg)
            p.setPen(QPen(edge_col, 1.1 if pinned else 1.0))
            p.drawRoundedRect(pill_rect, 7.0, 7.0)
            p.setPen(wcol)
            p.drawText(pill_rect, Qt.AlignCenter, val_txt)

    def _draw_grid_only(self, p: QPainter, x0: int, y0: int, x1: int, y1: int, grid_col: QColor) -> None:
        p.setPen(QPen(grid_col, 1))
        xw, yh = x1 - x0, y1 - y0
        for i in range(5):
            yy = y0 + yh * i / 4
            p.drawLine(x0, int(yy), x1, int(yy))
        for i in range(6):
            xx = x0 + xw * i / 5
            p.drawLine(int(xx), y0, int(xx), y1)
        p.drawRect(x0, y0, xw, yh)

    def _tick_fps(self) -> None:
        self._fps_n += 1
        t2 = time.monotonic()
        if t2 - self._fps_t0 >= 0.5:
            fps = int(self._fps_n / (t2 - self._fps_t0))
            self._fps_n = 0
            self._fps_t0 = t2
            if self._on_fps is not None:
                self._on_fps(fps)


class WaveView(QWidget):
    """Full-screen waveform stage with compact M3 chip toolbar."""

    def __init__(self, get_watch: Callable[[], list[WatchItem]], get_cfg: Callable[[], dict],
                 on_fps: Callable[[int], None] | None = None,
                 on_clear: Callable[[], None] | None = None) -> None:
        super().__init__()
        self._get_cfg = get_cfg

        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)

        bar = QFrame()
        bar.setFixedHeight(44)
        bl = QHBoxLayout(bar)
        bl.setContentsMargins(16, 6, 16, 4)
        bl.setSpacing(8)
        bl.addStretch(1)

        cfg = get_cfg()
        self.win_spin = QDoubleSpinBox()
        self.win_spin.setRange(0.2, 600.0)
        self.win_spin.setSingleStep(0.5)
        self.win_spin.setValue(2.0)
        self.win_spin.setSuffix(" s")
        self.win_spin.setFixedWidth(112)
        self.win_spin.valueChanged.connect(self._on_win_spin)
        bl.addWidget(QLabel("窗口"))
        bl.addWidget(self.win_spin)

        self.fit_chk = QCheckBox("自动")
        self.fit_chk.toggled.connect(self._on_fit)
        bl.addWidget(self.fit_chk)

        self.style_combo = QComboBox()
        self.style_combo.addItems(["阶跃", "折线", "散点"])
        self.style_combo.setCurrentText(str(cfg.get("wave_style", "阶跃")))
        self.style_combo.currentTextChanged.connect(self._on_style)
        bl.addWidget(self.style_combo)

        self.yscale_combo = QComboBox()
        self.yscale_combo.addItems(["当前Y", "全局Y", "锁定Y"])
        self.yscale_combo.currentTextChanged.connect(self._on_yscale)
        bl.addWidget(self.yscale_combo)

        self.ymin_edit = QLineEdit()
        self.ymin_edit.setPlaceholderText("min")
        self.ymin_edit.setFixedWidth(60)
        self.ymax_edit = QLineEdit()
        self.ymax_edit.setPlaceholderText("max")
        self.ymax_edit.setFixedWidth(60)
        self.ymin_edit.returnPressed.connect(self._on_custom_y)
        self.ymax_edit.returnPressed.connect(self._on_custom_y)
        self.ymin_edit.setVisible(False)
        self.ymax_edit.setVisible(False)
        bl.addWidget(self.ymin_edit)
        bl.addWidget(self.ymax_edit)

        self.hz_spin = QSpinBox()
        self.hz_spin.setRange(1, 1000)
        self.hz_spin.setSingleStep(10)
        self.hz_spin.setValue(int(cfg.get("default_wave_hz", 200)))
        self.hz_spin.setSuffix(" Hz")
        self.hz_spin.setFixedWidth(118)
        self.hz_spin.valueChanged.connect(self._on_hz)
        bl.addWidget(self.hz_spin)

        if on_clear is not None:
            clr_btn = QPushButton("清空")
            clr_btn.setObjectName("ghost")
            clr_btn.clicked.connect(on_clear)
            bl.addWidget(clr_btn)

        root.addWidget(bar)
        self.canvas = WaveCanvasWidget(get_watch, get_cfg, on_fps=on_fps)
        self.canvas.on_win_changed = self._sync_win_spin
        root.addWidget(self.canvas, 1)

    def apply_defaults_from_cfg(self) -> None:
        cfg = self._get_cfg()
        self.style_combo.setCurrentText(str(cfg.get("wave_style", "阶跃")))
        self.hz_spin.setValue(int(cfg.get("default_wave_hz", 200)))
        self.canvas.update()

    def _sync_win_spin(self, secs: float) -> None:
        self.win_spin.blockSignals(True)
        self.win_spin.setValue(secs)
        self.win_spin.blockSignals(False)

    def _on_win_spin(self, val: float) -> None:
        self.canvas.win_secs = float(val)
        self.canvas.update()

    def _on_fit(self, checked: bool) -> None:
        self.canvas.fit_width = checked
        self.win_spin.setEnabled(not checked)
        self.canvas.update()

    def _on_style(self, text: str) -> None:
        self.canvas.render_style = text
        self.canvas.update()

    def _on_yscale(self, text: str) -> None:
        self.canvas.yscale_mode = text
        custom = (text == "锁定Y")
        self.ymin_edit.setVisible(custom)
        self.ymax_edit.setVisible(custom)
        self.canvas.update()

    def _on_custom_y(self) -> None:
        try:
            self.canvas.ymin_custom = float(self.ymin_edit.text())
            self.canvas.ymax_custom = float(self.ymax_edit.text())
        except ValueError:
            return
        self.canvas.update()

    def _on_hz(self, val: int) -> None:
        self.canvas.display_hz = float(val)
