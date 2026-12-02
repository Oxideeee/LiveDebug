"""Desktop-style free-floating, 8-way resizable, edge/top-snapping workspace container."""

from __future__ import annotations

from typing import Callable

from PySide6.QtCore import QEvent, QObject, QPoint, QRect, QRectF, Qt, Signal
from PySide6.QtGui import QColor, QLinearGradient, QPainter, QPen
from PySide6.QtWidgets import (
    QFrame,
    QGraphicsDropShadowEffect,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from .qt_theme import hex_to_rgba, paint_frosted_glass


SNAP_ZONES = ("full", "left", "right", "top", "bottom", "tl", "tr", "bl", "br")


def snap_zone_rect(zone: str, bounds: QRect, gap: int = 4) -> QRect:
    """Compute target workspace geometry for a snap zone identifier."""
    x0, y0, w, h = bounds.x(), bounds.y(), max(100, bounds.width()), max(100, bounds.height())
    hw = w // 2
    hh = h // 2
    hg = gap // 2
    if zone == "full":
        return QRect(x0, y0, w, h)
    if zone == "left":
        return QRect(x0, y0, hw - hg, h)
    if zone == "right":
        return QRect(x0 + hw + hg, y0, w - hw - hg, h)
    if zone == "top":
        return QRect(x0, y0, w, hh - hg)
    if zone == "bottom":
        return QRect(x0, y0 + hh + hg, w, h - hh - hg)
    if zone == "tl":
        return QRect(x0, y0, hw - hg, hh - hg)
    if zone == "tr":
        return QRect(x0 + hw + hg, y0, w - hw - hg, hh - hg)
    if zone == "bl":
        return QRect(x0, y0 + hh + hg, hw - hg, h - hh - hg)
    if zone == "br":
        return QRect(x0 + hw + hg, y0 + hh + hg, w - hw - hg, h - hh - hg)
    return QRect(bounds)


class _SnapPreviewOverlay(QWidget):
    """Translucent ghost rectangle showing target snap zone while dragging a sub-window."""

    def __init__(self, parent: QWidget, get_cfg: Callable[[], dict]) -> None:
        super().__init__(parent)
        self._get_cfg = get_cfg
        self._preview_rect: QRect | None = None
        self.setAttribute(Qt.WA_TransparentForMouseEvents, True)
        self.setVisible(False)

    def set_preview(self, rect: QRect | None) -> None:
        self._preview_rect = QRect(rect) if rect is not None else None
        if self._preview_rect is not None and not self._preview_rect.isEmpty():
            self.setGeometry(self.parentWidget().rect())
            self.setVisible(True)
            self.update()
        else:
            self.setVisible(False)

    def paintEvent(self, _event) -> None:  # noqa: N802
        if self._preview_rect is None or self._preview_rect.isEmpty():
            return
        cfg = self._get_cfg()
        accent = QColor(cfg.get("accent", "#8AB4F8"))
        fill = QColor(accent)
        fill.setAlpha(38)
        edge = QColor(accent)
        edge.setAlpha(210)
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing, True)
        r = QRectF(self._preview_rect.adjusted(3, 3, -3, -3))
        p.setBrush(fill)
        p.setPen(QPen(edge, 2.0))
        p.drawRoundedRect(r, 12.0, 12.0)


class _TopSnapBar(QFrame):
    """Win11-style floating top snap layout bar for full / halves / quarters."""

    BAR_W = 368
    BAR_H = 68

    def __init__(self, parent: QWidget, get_cfg: Callable[[], dict]) -> None:
        super().__init__(parent)
        self._get_cfg = get_cfg
        self._hover_zone: str | None = None
        self._slot_rects: list[tuple[str, QRectF]] = []
        self.setAttribute(Qt.WA_TransparentForMouseEvents, True)
        self.setVisible(False)
        self.resize(self.BAR_W, self.BAR_H)
        self._build_slots()

    def _build_slots(self) -> None:
        # 4 layout groups horizontally inside BAR_W x BAR_H
        pad_x, pad_y = 12.0, 10.0
        gw, gh = 78.0, 48.0
        gap_g = 10.0
        ig = 3.0
        slots: list[tuple[str, QRectF]] = []

        # Group 0: Full 1/1
        gx0 = pad_x
        slots.append(("full", QRectF(gx0, pad_y, gw, gh)))

        # Group 1: Left / Right 1/2
        gx1 = gx0 + gw + gap_g
        hw = (gw - ig) / 2.0
        slots.append(("left", QRectF(gx1, pad_y, hw, gh)))
        slots.append(("right", QRectF(gx1 + hw + ig, pad_y, hw, gh)))

        # Group 2: Top / Bottom 1/2
        gx2 = gx1 + gw + gap_g
        hh = (gh - ig) / 2.0
        slots.append(("top", QRectF(gx2, pad_y, gw, hh)))
        slots.append(("bottom", QRectF(gx2, pad_y + hh + ig, gw, hh)))

        # Group 3: 4 Quadrants 1/4
        gx3 = gx2 + gw + gap_g
        slots.append(("tl", QRectF(gx3, pad_y, hw, hh)))
        slots.append(("tr", QRectF(gx3 + hw + ig, pad_y, hw, hh)))
        slots.append(("bl", QRectF(gx3, pad_y + hh + ig, hw, hh)))
        slots.append(("br", QRectF(gx3 + hw + ig, pad_y + hh + ig, hw, hh)))
        self._slot_rects = slots

    def zone_at(self, stage_pos: QPoint) -> str | None:
        local = stage_pos - self.pos()
        if not QRect(0, 0, self.width(), self.height()).contains(local):
            return None
        pt = QRectF(local.x(), local.y(), 1.0, 1.0)
        for zone, rect in self._slot_rects:
            if rect.adjusted(-2.0, -2.0, 2.0, 2.0).intersects(pt):
                return zone
        return None

    def set_hover_zone(self, zone: str | None) -> None:
        if zone != self._hover_zone:
            self._hover_zone = zone
            self.update()

    def paintEvent(self, _event) -> None:  # noqa: N802
        cfg = self._get_cfg()
        is_dark = cfg.get("theme", "dark") == "dark"
        p = QPainter(self)
        paint_frosted_glass(self, p, None, cfg, radius=14.0, popup=True)
        accent = QColor(cfg.get("accent", "#8AB4F8" if is_dark else "#2B5BB5"))
        muted = QColor(cfg.get("btn_bg", "#2C3449" if is_dark else "#CFD6E6"))
        muted.setAlpha(215)
        border = QColor(cfg.get("border", "#55617D" if is_dark else "#95A2BC"))

        p.setRenderHint(QPainter.Antialiasing, True)
        for zone, rect in self._slot_rects:
            hot = (zone == self._hover_zone)
            col = QColor(accent) if hot else QColor(muted)
            if hot:
                col.setAlpha(215)
            p.setBrush(col)
            p.setPen(QPen(accent if hot else border, 1.4 if hot else 1.0))
            p.drawRoundedRect(rect, 4.0, 4.0)


class _RaiseHook(QObject):
    """Lightweight event filter propagating clicks inside child widgets to raise sub-window."""

    def __init__(self, subwin: "WorkspaceSubWindow") -> None:
        super().__init__(subwin)
        self._subwin = subwin

    def eventFilter(self, _obj: QObject, event: QEvent) -> bool:  # noqa: N802
        if event.type() == QEvent.MouseButtonPress:
            self._subwin.request_focus()
        return False


class _SubWindowTitleBar(QFrame):
    """Slim M3 sub-window title bar supporting drag-move, double-click maximize & window buttons."""

    def __init__(self, subwin: "WorkspaceSubWindow", icon_txt: str, title: str) -> None:
        super().__init__(subwin)
        self._subwin = subwin
        self.setFixedHeight(30)
        self.setCursor(Qt.OpenHandCursor)

        lay = QHBoxLayout(self)
        lay.setContentsMargins(10, 2, 6, 2)
        lay.setSpacing(6)

        self.badge_lbl = QLabel(icon_txt)
        self.badge_lbl.setStyleSheet("font-size: 9pt; font-weight: 700; padding: 1px 6px; border-radius: 6px;")
        lay.addWidget(self.badge_lbl)

        self.title_lbl = QLabel(title)
        self.title_lbl.setStyleSheet("font-size: 9.5pt; font-weight: 600;")
        lay.addWidget(self.title_lbl, 1)

        self.min_btn = QPushButton("—")
        self.max_btn = QPushButton("□")
        self.close_btn = QPushButton("✕")
        for btn, tip in (
            (self.min_btn, "最小化"),
            (self.max_btn, "最大化 / 还原"),
            (self.close_btn, "关闭窗口"),
        ):
            btn.setObjectName("ghost")
            btn.setFixedSize(22, 22)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.setCursor(Qt.PointingHandCursor)
            btn.setToolTip(tip)
            btn.setStyleSheet("padding: 0px; font-size: 9pt; border-radius: 7px;")
            lay.addWidget(btn)

        self.min_btn.clicked.connect(self._subwin.request_minimize)
        self.max_btn.clicked.connect(self._subwin.request_toggle_maximize)
        self.close_btn.clicked.connect(self._subwin.request_close)

        self._press_global: QPoint | None = None
        self._drag_origin: QPoint | None = None
        self._moving = False

    def set_title(self, text: str) -> None:
        self.title_lbl.setText(text)

    def sync_maximize_icon(self, is_full: bool) -> None:
        self.max_btn.setText("❐" if is_full else "□")

    def mouseDoubleClickEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.LeftButton:
            self._subwin.request_toggle_maximize()
            event.accept()

    def mousePressEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.LeftButton:
            self._subwin.request_focus()
            self._press_global = event.globalPosition().toPoint()
            self._drag_origin = self._subwin.pos()
            self._moving = False
            self.setCursor(Qt.ClosedHandCursor)
            event.accept()
            return
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event) -> None:  # noqa: N802
        if self._press_global is not None and self._drag_origin is not None:
            gpos = event.globalPosition().toPoint()
            delta = gpos - self._press_global
            if not self._moving and delta.manhattanLength() >= 4:
                self._moving = True
                if self._subwin.snap_zone is not None:
                    # Detach cleanly from snapped layout back into floating size anchored at cursor
                    ratio = max(0.15, min(0.85, event.position().x() / max(1, self.width())))
                    restored = self._subwin.detach_from_snap(gpos, ratio)
                    self._drag_origin = restored
                    self._press_global = gpos
                    delta = QPoint(0, 0)
            if self._moving:
                stage = self._subwin.stage
                new_pos = self._drag_origin + delta
                max_x = max(0, stage.width() - 80)
                max_y = max(0, stage.height() - 32)
                new_pos = QPoint(max(-self._subwin.width() + 80, min(max_x, new_pos.x())),
                                 max(0, min(max_y, new_pos.y())))
                self._subwin.move(new_pos)
                self._subwin._float_rect = self._subwin.geometry()
                stage._on_window_drag_move(self._subwin, stage.mapFromGlobal(gpos))
            event.accept()
            return
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # noqa: N802
        if self._press_global is not None:
            was_moving = self._moving
            gpos = event.globalPosition().toPoint()
            self._press_global = None
            self._drag_origin = None
            self._moving = False
            self.setCursor(Qt.OpenHandCursor)
            if was_moving:
                stage = self._subwin.stage
                stage._on_window_drag_end(self._subwin, stage.mapFromGlobal(gpos))
            event.accept()
            return
        super().mouseReleaseEvent(event)


class WorkspaceSubWindow(QFrame):
    """Draggable & 8-way resizable M3 sub-window frame wrapping a LiveDebug component view."""

    EDGE = 6
    MIN_W = 320
    MIN_H = 220

    def __init__(
        self,
        stage: "WorkspaceStage",
        win_id: str,
        kind: str,
        short_tag: str,
        title: str,
        content: QWidget,
        get_cfg: Callable[[], dict],
    ) -> None:
        super().__init__(stage)
        self.stage = stage
        self.win_id = win_id
        self.kind = kind
        self.short_tag = short_tag
        self.title = title
        self.content = content
        self._get_cfg = get_cfg

        self.snap_zone: str | None = None
        self.minimized = False
        self._pre_min_snap: str | None = None
        self._float_rect = QRect(40, 30, 760, 500)
        self._active = False
        self._resize_edges = ""
        self._resize_gstart: QPoint | None = None
        self._resize_rstart: QRect | None = None

        self.setObjectName("workspaceSubWin")
        self.setMouseTracking(True)
        shadow = QGraphicsDropShadowEffect(self)
        shadow.setBlurRadius(24)
        shadow.setOffset(0, 6)
        shadow.setColor(QColor(0, 0, 0, 95))
        self.setGraphicsEffect(shadow)

        outer = QVBoxLayout(self)
        # 5px grip margins along left/right/bottom allow 8-way resizing without fighting canvas drags
        outer.setContentsMargins(5, 3, 5, 5)
        outer.setSpacing(0)

        self.title_bar = _SubWindowTitleBar(self, short_tag, title)
        outer.addWidget(self.title_bar)

        self.content_wrap = QWidget(self)
        c_lay = QVBoxLayout(self.content_wrap)
        c_lay.setContentsMargins(0, 0, 0, 0)
        c_lay.setSpacing(0)
        c_lay.addWidget(content)
        outer.addWidget(self.content_wrap, 1)

        self._raise_hook = _RaiseHook(self)
        self._install_raise_hooks(self.content_wrap)
        self.apply_theme()

    def _install_raise_hooks(self, root: QWidget) -> None:
        root.installEventFilter(self._raise_hook)
        for child in root.findChildren(QWidget):
            child.installEventFilter(self._raise_hook)

    def refresh_raise_hooks(self) -> None:
        self._install_raise_hooks(self.content_wrap)

    def set_title(self, text: str) -> None:
        self.title = text
        self.title_bar.set_title(text)

    def set_active(self, active: bool) -> None:
        if active != self._active:
            self._active = active
            self.apply_theme()

    def apply_theme(self) -> None:
        cfg = self._get_cfg()
        is_dark = cfg.get("theme", "dark") == "dark"
        bg = cfg.get("head_bg", "#191E2B" if is_dark else "#D5DBE8")
        accent = cfg.get("accent", "#8AB4F8" if is_dark else "#2B5BB5")
        border = hex_to_rgba(accent, 210 if self._active else 72) if self._active else cfg.get("border", "#3E4761")
        bw = "1.5px" if self._active else "1px"
        rad = "0px" if self.snap_zone == "full" else "12px"
        self.setStyleSheet(
            f"QFrame#workspaceSubWin {{ background-color: {bg}; border: {bw} solid {border}; border-radius: {rad}; }}"
        )
        badge_bg = hex_to_rgba(accent, 42 if is_dark else 36)
        self.title_bar.badge_lbl.setStyleSheet(
            f"font-size: 8.5pt; font-weight: 700; padding: 1px 7px; border-radius: 6px; "
            f"color: {accent}; background-color: {badge_bg};"
        )
        fg = cfg.get("fg", "#E6EAF4" if is_dark else "#181C26")
        self.title_bar.title_lbl.setStyleSheet(f"font-size: 9.5pt; font-weight: 600; color: {fg};")

    def request_focus(self) -> None:
        self.stage.focus_window(self.win_id)

    def request_minimize(self) -> None:
        self.stage.minimize_window(self.win_id)

    def request_toggle_maximize(self) -> None:
        if self.snap_zone == "full":
            self.stage.restore_window(self.win_id)
        else:
            self.stage.snap_window(self.win_id, "full")

    def request_close(self) -> None:
        self.stage.close_window(self.win_id)

    def detach_from_snap(self, global_cursor: QPoint, title_ratio_x: float) -> QPoint:
        """Restore pre-snap floating dimensions centered horizontally around cursor."""
        self.snap_zone = None
        self.title_bar.sync_maximize_icon(False)
        rw = max(self.MIN_W, self._float_rect.width())
        rh = max(self.MIN_H, self._float_rect.height())
        stage_pt = self.stage.mapFromGlobal(global_cursor)
        nx = max(0, min(max(0, self.stage.width() - rw), int(stage_pt.x() - rw * title_ratio_x)))
        ny = max(0, int(stage_pt.y() - self.title_bar.height() // 2))
        self.setGeometry(nx, ny, rw, rh)
        self.apply_theme()
        self.stage.windows_changed.emit()
        return QPoint(nx, ny)

    def _hit_edges(self, pos: QPoint) -> str:
        if self.snap_zone == "full":
            return ""
        x, y, w, h = pos.x(), pos.y(), self.width(), self.height()
        m = self.EDGE
        edges = ""
        if y <= m:
            edges += "n"
        elif y >= h - m:
            edges += "s"
        if x <= m:
            edges += "w"
        elif x >= w - m:
            edges += "e"
        return edges

    @staticmethod
    def _cursor_for_edges(edges: str) -> Qt.CursorShape:
        if edges in ("nw", "se"):
            return Qt.SizeFDiagCursor
        if edges in ("ne", "sw"):
            return Qt.SizeBDiagCursor
        if edges in ("n", "s"):
            return Qt.SizeVerCursor
        if edges in ("w", "e"):
            return Qt.SizeHorCursor
        return Qt.ArrowCursor

    def mousePressEvent(self, event) -> None:  # noqa: N802
        self.request_focus()
        if event.button() == Qt.LeftButton:
            edges = self._hit_edges(event.position().toPoint())
            if edges:
                self._resize_edges = edges
                self._resize_gstart = event.globalPosition().toPoint()
                self._resize_rstart = self.geometry()
                self.snap_zone = None
                event.accept()
                return
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event) -> None:  # noqa: N802
        if self._resize_edges and self._resize_gstart is not None and self._resize_rstart is not None:
            delta = event.globalPosition().toPoint() - self._resize_gstart
            r = QRect(self._resize_rstart)
            sw = max(self.MIN_W, self.stage.width())
            sh = max(self.MIN_H, self.stage.height())
            if "w" in self._resize_edges:
                nx = max(0, min(r.right() - self.MIN_W + 1, r.x() + delta.x()))
                r.setLeft(nx)
            if "e" in self._resize_edges:
                nr = min(sw - 1, max(r.left() + self.MIN_W - 1, r.right() + delta.x()))
                r.setRight(nr)
            if "n" in self._resize_edges:
                ny = max(0, min(r.bottom() - self.MIN_H + 1, r.y() + delta.y()))
                r.setTop(ny)
            if "s" in self._resize_edges:
                nb = min(sh - 1, max(r.top() + self.MIN_H - 1, r.bottom() + delta.y()))
                r.setBottom(nb)
            self.setGeometry(r)
            self._float_rect = QRect(r)
            event.accept()
            return

        edges = self._hit_edges(event.position().toPoint())
        if edges:
            self.setCursor(self._cursor_for_edges(edges))
        else:
            self.unsetCursor()
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # noqa: N802
        if self._resize_edges:
            self._resize_edges = ""
            self._resize_gstart = None
            self._resize_rstart = None
            self.unsetCursor()
            self.stage.windows_changed.emit()
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def leaveEvent(self, _event) -> None:  # noqa: N802
        if not self._resize_edges:
            self.unsetCursor()


class WorkspaceStage(QWidget):
    """Desktop multi-window stage hosting floating/snapped component windows + HUD overlay."""

    windows_changed = Signal()

    def __init__(self, get_cfg: Callable[[], dict]) -> None:
        super().__init__()
        self._get_cfg = get_cfg
        self.windows: list[WorkspaceSubWindow] = []
        self._z_order: list[str] = []
        self._active_id: str | None = None
        self.hud = None

        self._snap_preview = _SnapPreviewOverlay(self, get_cfg)
        self._top_snap_bar = _TopSnapBar(self, get_cfg)
        self._active_snap_target: str | None = None

    def active_window(self) -> WorkspaceSubWindow | None:
        if self._active_id is None:
            return None
        return self.find_window(self._active_id)

    def find_window(self, win_id: str) -> WorkspaceSubWindow | None:
        for w in self.windows:
            if w.win_id == win_id:
                return w
        return None

    def currentWidget(self) -> QWidget | None:
        """Backdrop helper: return content widget only when one visible window covers full stage."""
        vis = [w for w in self.windows if not w.minimized and w.isVisible()]
        if len(vis) == 1 and vis[0].geometry() == self.rect():
            return vis[0].content
        return None

    def backdrop_sig(self, t_bucket: int) -> tuple:
        vis = [w for w in self.windows if not w.minimized and w.isVisible()]
        sigs = []
        for w in vis:
            c = getattr(w.content, "canvas", None)
            cgen = getattr(c, "_paint_gen", 0) if c is not None else 0
            sigs.append((w.win_id, w.x(), w.y(), w.width(), w.height(), w.snap_zone, cgen if cgen <= 1 else t_bucket))
        return (tuple(sigs), self._active_id)

    def _next_cascade_rect(self) -> QRect:
        n = len(self.windows)
        off = (n % 6) * 28
        w = max(460, min(920, int(self.width() * 0.62) if self.width() > 200 else 760))
        h = max(320, min(640, int(self.height() * 0.72) if self.height() > 200 else 500))
        x = min(max(16, (self.width() - w) // 2 + off - 40), max(16, self.width() - w - 12))
        y = min(max(16, 20 + off), max(16, self.height() - h - 12))
        return QRect(x, y, w, h)

    def add_subwindow(
        self,
        win_id: str,
        kind: str,
        short_tag: str,
        title: str,
        content: QWidget,
        snap_zone: str | None = None,
        float_rect: QRect | None = None,
        minimized: bool = False,
    ) -> WorkspaceSubWindow:
        sub = WorkspaceSubWindow(self, win_id, kind, short_tag, title, content, self._get_cfg)
        rect = QRect(float_rect) if float_rect is not None else self._next_cascade_rect()
        sub._float_rect = rect
        if snap_zone in SNAP_ZONES:
            sub.snap_zone = snap_zone
            sub.title_bar.sync_maximize_icon(snap_zone == "full")
            sub.setGeometry(snap_zone_rect(snap_zone, self.rect()))
        else:
            sub.setGeometry(rect)
        sub.minimized = bool(minimized)
        sub.setVisible(not sub.minimized)
        sub.apply_theme()

        self.windows.append(sub)
        self._z_order.append(win_id)
        if not sub.minimized:
            self.focus_window(win_id)
        else:
            self._restack_overlays()
            self.windows_changed.emit()
        return sub

    def focus_window(self, win_id: str) -> None:
        sub = self.find_window(win_id)
        if sub is None:
            return
        if sub.minimized:
            sub.minimized = False
            sub.setVisible(True)
        if win_id in self._z_order:
            self._z_order.remove(win_id)
        self._z_order.append(win_id)
        self._active_id = win_id
        for w in self.windows:
            w.set_active(w.win_id == win_id)
        self._restack_overlays()
        self.windows_changed.emit()

    def minimize_window(self, win_id: str) -> None:
        sub = self.find_window(win_id)
        if sub is None:
            return
        sub.minimized = True
        sub.setVisible(False)
        if self._active_id == win_id:
            next_id = next((wid for wid in reversed(self._z_order)
                            if wid != win_id and not self.find_window(wid).minimized), None)
            self._active_id = next_id
            for w in self.windows:
                w.set_active(w.win_id == self._active_id)
        self._restack_overlays()
        self.windows_changed.emit()

    def toggle_taskbar_window(self, win_id: str) -> None:
        sub = self.find_window(win_id)
        if sub is None:
            return
        if sub.minimized or self._active_id != win_id:
            self.focus_window(win_id)
        elif len([w for w in self.windows if not w.minimized]) > 1:
            self.minimize_window(win_id)
        else:
            self.focus_window(win_id)

    def snap_window(self, win_id: str, zone: str) -> None:
        sub = self.find_window(win_id)
        if sub is None or zone not in SNAP_ZONES:
            return
        if sub.snap_zone is None:
            sub._float_rect = sub.geometry()
        sub.snap_zone = zone
        sub.title_bar.sync_maximize_icon(zone == "full")
        sub.setGeometry(snap_zone_rect(zone, self.rect()))
        sub.apply_theme()
        self.focus_window(win_id)

    def restore_window(self, win_id: str, float_rect: QRect | None = None) -> None:
        sub = self.find_window(win_id)
        if sub is None:
            return
        if float_rect is not None:
            sub._float_rect = QRect(float_rect)
        sub.snap_zone = None
        sub.title_bar.sync_maximize_icon(False)
        r = QRect(sub._float_rect)
        if r.width() < sub.MIN_W or r.height() < sub.MIN_H:
            r = self._next_cascade_rect()
        sub.setGeometry(self._clamp_rect(r))
        sub.apply_theme()
        self.focus_window(win_id)

    def close_window(self, win_id: str) -> None:
        sub = self.find_window(win_id)
        if sub is None:
            return
        cleanup_fn = getattr(sub.content, "cleanup", None)
        if callable(cleanup_fn):
            cleanup_fn()
        self.windows.remove(sub)
        if win_id in self._z_order:
            self._z_order.remove(win_id)
        sub.deleteLater()
        if self._active_id == win_id:
            next_id = next((wid for wid in reversed(self._z_order)
                            if (w := self.find_window(wid)) is not None and not w.minimized), None)
            self._active_id = next_id
            for w in self.windows:
                w.set_active(w.win_id == self._active_id)
        self._restack_overlays()
        self.windows_changed.emit()

    def _detect_edge_zone(self, pt: QPoint) -> str | None:
        w, h = self.width(), self.height()
        if w < 120 or h < 120:
            return None
        c = 34  # Corner threshold
        e = 22  # Side/top edge threshold
        if pt.y() <= c and pt.x() <= c:
            return "tl"
        if pt.y() <= c and pt.x() >= w - c:
            return "tr"
        if pt.y() >= h - c and pt.x() <= c:
            return "bl"
        if pt.y() >= h - c and pt.x() >= w - c:
            return "br"
        if pt.x() <= e:
            return "left"
        if pt.x() >= w - e:
            return "right"
        if pt.y() <= e:
            return "full"
        return None

    def _on_window_drag_move(self, _sub: WorkspaceSubWindow, stage_pt: QPoint) -> None:
        bar_w = self._top_snap_bar.BAR_W
        self._top_snap_bar.move(max(8, (self.width() - bar_w) // 2), 6)
        show_bar = stage_pt.y() <= 84 and (
            self._top_snap_bar.isVisible() or stage_pt.y() <= 24
        )
        if show_bar:
            self._top_snap_bar.setVisible(True)
            self._top_snap_bar.raise_()
            bar_zone = self._top_snap_bar.zone_at(stage_pt)
            self._top_snap_bar.set_hover_zone(bar_zone)
            zone = bar_zone or self._detect_edge_zone(stage_pt)
        else:
            self._top_snap_bar.setVisible(False)
            self._top_snap_bar.set_hover_zone(None)
            zone = self._detect_edge_zone(stage_pt)

        self._active_snap_target = zone
        if zone is not None:
            self._snap_preview.set_preview(snap_zone_rect(zone, self.rect()))
            self._snap_preview.raise_()
            if self._top_snap_bar.isVisible():
                self._top_snap_bar.raise_()
        else:
            self._snap_preview.set_preview(None)
        if self.hud is not None:
            self.hud.raise_()

    def _on_window_drag_end(self, sub: WorkspaceSubWindow, stage_pt: QPoint) -> None:
        zone = self._active_snap_target
        if self._top_snap_bar.isVisible():
            bar_zone = self._top_snap_bar.zone_at(stage_pt)
            if bar_zone is not None:
                zone = bar_zone
        self._top_snap_bar.setVisible(False)
        self._top_snap_bar.set_hover_zone(None)
        self._snap_preview.set_preview(None)
        self._active_snap_target = None
        if zone is not None:
            self.snap_window(sub.win_id, zone)
        else:
            self.windows_changed.emit()

    def _clamp_rect(self, r: QRect) -> QRect:
        sw, sh = max(320, self.width()), max(220, self.height())
        rw = max(WorkspaceSubWindow.MIN_W, min(sw, r.width()))
        rh = max(WorkspaceSubWindow.MIN_H, min(sh, r.height()))
        rx = max(0, min(sw - rw, r.x()))
        ry = max(0, min(sh - rh, r.y()))
        return QRect(rx, ry, rw, rh)

    def _restack_overlays(self) -> None:
        for wid in self._z_order:
            w = self.find_window(wid)
            if w is not None and not w.minimized:
                w.raise_()
        if self._snap_preview.isVisible():
            self._snap_preview.raise_()
        if self._top_snap_bar.isVisible():
            self._top_snap_bar.raise_()
        if self.hud is not None:
            self.hud.raise_()

    def resizeEvent(self, event) -> None:  # noqa: N802
        super().resizeEvent(event)
        b = self.rect()
        for w in self.windows:
            if w.snap_zone in SNAP_ZONES:
                w.setGeometry(snap_zone_rect(w.snap_zone, b))
            else:
                w.setGeometry(self._clamp_rect(w.geometry()))
        if self.hud is not None:
            self.hud.reposition()
            self.hud.raise_()

    def apply_theme(self) -> None:
        for w in self.windows:
            w.apply_theme()
            apply_fn = getattr(w.content, "apply_theme", None)
            if callable(apply_fn):
                apply_fn()
            else:
                w.content.update()
        self.update()

    def paintEvent(self, _event) -> None:  # noqa: N802
        cfg = self._get_cfg()
        is_dark = cfg.get("theme", "dark") == "dark"
        c0 = QColor(cfg.get("win_bg", "#10131A" if is_dark else "#DDE2EE"))
        c1 = QColor(cfg.get("plot_bg", "#131722" if is_dark else "#E4E8F1"))
        p = QPainter(self)
        grad = QLinearGradient(0.0, 0.0, 0.0, float(self.height()))
        grad.setColorAt(0.0, c0)
        grad.setColorAt(1.0, c1)
        p.fillRect(self.rect(), grad)
