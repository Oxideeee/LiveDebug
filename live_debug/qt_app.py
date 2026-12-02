"""PySide6 full-screen Material Design 3 Canvas-First main window for live-debug."""

from __future__ import annotations

import queue
import threading
import time
from pathlib import Path

from PySide6.QtCore import (
    QEasingCurve,
    QParallelAnimationGroup,
    QPropertyAnimation,
    QSize,
    Qt,
    QTimer,
    QVariantAnimation,
)
from PySide6.QtGui import (
    QColor,
    QFontDatabase,
    QIcon,
    QKeySequence,
    QPainter,
    QShortcut,
    QTextCharFormat,
)
from PySide6.QtWidgets import (
    QApplication,
    QFrame,
    QHBoxLayout,
    QLabel,
    QMenu,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from . import __version__
from .backend import (
    Backend,
    JLinkBackend,
    MockBackend,
    ReadRegion,
    Var,
    coalesce_read_regions,
    format_values,
    pack_value,
    unpack_value,
)
from .core import (
    DARK_THEME,
    HIST_LIMIT_MAX,
    HIST_LIMIT_MIN,
    LIGHT_THEME,
    PALETTE,
    WatchItem,
    build_initial_config,
    export_watch_csv,
    resolve_var,
    save_config,
)
from .elfsyms import infer_dtype, list_symbols, load_dwarf_types
from .qt_dialogs import HistoryDialog, SettingsDialog, SymbolPaletteDialog, TargetPopover
from .qt_hud import HudWatchOverlay
from .qt_pose import PoseView
from .qt_theme import (
    apply_qt_palette,
    ask_save_file,
    build_qss,
    ensure_popup_filter,
    make_pause_icon,
    make_themed_menu,
    style_menu,
)
from .qt_wave import WaveView


class _StageFadeVeil(QWidget):
    """Lightweight transparent transition overlay (avoids X11 QGraphicsOpacityEffect blackouts)."""

    def __init__(self, parent: QWidget, get_cfg) -> None:
        super().__init__(parent)
        self._get_cfg = get_cfg
        self._alpha = 0
        self.setAttribute(Qt.WA_TransparentForMouseEvents, True)
        self.setVisible(False)

    def set_alpha(self, alpha: int) -> None:
        self._alpha = max(0, min(255, int(alpha)))
        if self._alpha > 0:
            self.setGeometry(self.parentWidget().rect())
            self.setVisible(True)
            self.update()
        else:
            self.setVisible(False)

    def paintEvent(self, _event) -> None:  # noqa: N802
        if self._alpha <= 0:
            return
        p = QPainter(self)
        col = QColor(self._get_cfg().get("plot_bg", "#131722"))
        col.setAlpha(self._alpha)
        p.fillRect(self.rect(), col)


class CanvasStage(QWidget):
    """Container holding QStackedWidget (Wave/Pose) with floating HUD overlay on top."""

    def __init__(self, stack: QStackedWidget) -> None:
        super().__init__()
        self.stack = stack
        self.hud: HudWatchOverlay | None = None
        self.veil: _StageFadeVeil | None = None
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(0)
        lay.addWidget(stack)

    def resizeEvent(self, event) -> None:  # noqa: N802
        super().resizeEvent(event)
        if self.veil is not None and self.veil.isVisible():
            self.veil.setGeometry(self.rect())
        if self.hud is not None:
            self.hud.reposition()


class LiveDebugMainWindow(QWidget):
    """Full-screen Material Design 3 HUD debugger window."""

    def __init__(self, elf_path: str = "", device: str = "STM32F407IG",
                 theme_override: str = "") -> None:
        super().__init__()
        fams = set(QFontDatabase.families())
        self.cfg = build_initial_config(fams)
        if theme_override in ("dark", "light"):
            self.cfg["theme"] = theme_override
            self.cfg.update(DARK_THEME if theme_override == "dark" else LIGHT_THEME)

        self.elf_path = elf_path
        self.device_name = device
        self.speed_khz = int(self.cfg.get("default_speed_khz", 4000))
        self.poll_ms = float(self.cfg.get("default_poll_ms", 4.0))
        self.mock_mode = False

        self.backend: Backend | None = None
        self.symbols: list[Var] = []
        self.watch: list[WatchItem] = []
        self._child_vars: dict[str, Var] = {}
        self._state_lock = threading.Lock()
        self._queue: queue.Queue = queue.Queue()
        self._running = False
        self._paused = False
        self._pause_t0: float | None = None
        self._pose_var_cache: dict[str, list] = {}
        self._thread: threading.Thread | None = None
        self._t0 = 0.0
        self._poll_val = max(0.1, float(self.poll_ms))
        self._acq_mode = ""
        self._skip_count = 0
        self._skip_warned = False
        self._last_sample_t = 0.0
        self._color_idx = 0
        self._status_text = "就绪"
        self._fps_last = 0
        self._smp_last = 0
        self._smp_t0 = time.monotonic()
        self._smp_n = 0
        self._last_hud_upd = 0.0
        self._last_wave_draw = 0.0
        self._last_pose_draw = 0.0
        self._log_visible = False
        self._log_unread_warn = False

        self._stage_anim: QPropertyAnimation | None = None
        self._log_anim: QParallelAnimationGroup | None = None

        self._dwarf_result: dict = {}
        self._dwarf_done = threading.Event()
        self._dwarf_applied = False
        self._dwarf_timer = QTimer(self)
        self._dwarf_timer.timeout.connect(self._check_dwarf)

        self._drain_timer = QTimer(self)
        self._drain_timer.timeout.connect(self._drain_queue)

        self._palette_dlg: SymbolPaletteDialog | None = None
        self._hist_dlg: HistoryDialog | None = None
        self._settings_dlg: SettingsDialog | None = None

        self.setObjectName("root")
        self.setWindowTitle(f"LIVE DEBUG v{__version__}")
        icon_path = Path(__file__).resolve().parent.parent / "assets" / "icon.png"
        if icon_path.is_file():
            self.setWindowIcon(QIcon(str(icon_path)))
        self.resize(1380, 840)
        self.setMinimumSize(960, 600)

        ensure_popup_filter(QApplication.instance(), self.cfg)
        self._build_ui()
        self._apply_cfg()
        self._bind_shortcuts()

    # ------------------------------------------------------------------ UI setup
    def _build_ui(self) -> None:
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)

        # 1. M3 Top App Bar (54px)
        topbar = QFrame()
        topbar.setObjectName("topbar")
        topbar.setFixedHeight(54)
        tl = QHBoxLayout(topbar)
        tl.setContentsMargins(18, 0, 16, 0)
        tl.setSpacing(10)

        brand = QLabel("LIVE DEBUG")
        brand.setObjectName("brand")
        tl.addWidget(brand)

        self.target_btn = QPushButton()
        self.target_btn.setObjectName("pill")
        self.target_btn.setCursor(Qt.PointingHandCursor)
        self.target_btn.clicked.connect(self._open_target_popover)
        tl.addWidget(self.target_btn)

        seg_wrap = QFrame()
        seg_wrap.setObjectName("segWrap")
        sl = QHBoxLayout(seg_wrap)
        sl.setContentsMargins(3, 3, 3, 3)
        sl.setSpacing(2)
        self.btn_tab_wave = QPushButton("✓ 波形")
        self.btn_tab_pose = QPushButton("3D 姿态")
        for idx, b in enumerate((self.btn_tab_wave, self.btn_tab_pose)):
            b.setObjectName("segBtn")
            b.setFocusPolicy(Qt.NoFocus)
            b.setCursor(Qt.PointingHandCursor)
            b.clicked.connect(lambda _=False, i=idx: self._switch_stage(i))
            sl.addWidget(b)
        tl.addSpacing(8)
        tl.addWidget(seg_wrap)
        tl.addStretch(1)

        self.conn_btn = QPushButton("连接 ▾")
        self.conn_btn.setObjectName("primary")
        self.conn_btn.setFocusPolicy(Qt.NoFocus)
        self.conn_btn.setCursor(Qt.PointingHandCursor)
        self.conn_menu = make_themed_menu(self, self.cfg)
        self.conn_menu.addAction("Download & Reset", lambda: self._toggle_connect("download"))
        self.conn_menu.addAction("Attach", lambda: self._toggle_connect("attach"))
        self.conn_btn.clicked.connect(self._on_conn_click)
        tl.addWidget(self.conn_btn)

        self.start_btn = QPushButton("▶ 运行")
        self.start_btn.setObjectName("primary")
        self.start_btn.setFocusPolicy(Qt.NoFocus)
        self.start_btn.setEnabled(False)
        self.start_btn.clicked.connect(self._start_polling)
        tl.addWidget(self.start_btn)

        self.pause_btn = QPushButton("暂停")
        self.pause_btn.setFocusPolicy(Qt.NoFocus)
        self.pause_btn.setToolTip("暂停/恢复 (Space)")
        self.pause_btn.setEnabled(False)
        self.pause_btn.clicked.connect(self._toggle_pause)
        self._sync_pause_btn()
        tl.addWidget(self.pause_btn)

        self.stop_btn = QPushButton("■ 停止")
        self.stop_btn.setFocusPolicy(Qt.NoFocus)
        self.stop_btn.setEnabled(False)
        self.stop_btn.clicked.connect(self._stop_session)
        tl.addWidget(self.stop_btn)

        self.settings_btn = QPushButton("⚙")
        self.settings_btn.setObjectName("ghost")
        self.settings_btn.setFixedWidth(34)
        self.settings_btn.setToolTip("设置")
        self.settings_btn.clicked.connect(self._open_settings)
        tl.addWidget(self.settings_btn)
        outer.addWidget(topbar)

        # 2. Full-screen stage (Wave + Pose) + floating HUD
        self.stack = QStackedWidget()
        self.wave_view = WaveView(
            get_watch=lambda: self.watch,
            get_cfg=lambda: self.cfg,
            on_fps=self._on_wave_fps,
            on_clear=self._clear_plots,
            on_watch_meta=lambda: self.hud.sync_watch_list(self.watch),
        )
        self.pose_view = PoseView(
            get_cfg=lambda: self.cfg,
            get_latest_var=self._latest_var,
            get_symbol_names=lambda: [v.name for v in self.symbols],
            remember_dir=self._remember_dir,
            last_dir=self._last_dir,
            log_fn=self._log,
            on_fps=self._on_pose_fps,
        )
        self.stack.addWidget(self.wave_view)
        self.stack.addWidget(self.pose_view)

        self.stage = CanvasStage(self.stack)
        self._fade_veil = _StageFadeVeil(self.stage, lambda: self.cfg)
        self.stage.veil = self._fade_veil
        self.hud = HudWatchOverlay(
            parent=self.stage,
            get_cfg=lambda: self.cfg,
            on_write=self._write_var_value,
            on_color=self._set_watch_color,
            on_remove=self._remove_watch,
            on_toggle_vis=self._toggle_watch_vis,
            on_bind_pose=self._bind_pose_var,
            on_children_changed=self._on_hud_children,
            on_toggle_sub_obs=self._toggle_sub_watch,
            on_reorder=self._reorder_watch,
            on_set_subplot=self._set_watch_subplot,
            on_toggle_norm=self._toggle_watch_norm,
        )
        self.stage.hud = self.hud
        self.hud.open_palette_requested.connect(self._open_symbol_palette)
        self.hud.clear_plots_requested.connect(self._clear_plots)
        self.hud.open_history_requested.connect(self._open_history)
        self.hud.export_csv_requested.connect(self._export_csv)
        outer.addWidget(self.stage, 1)

        # 3. Animated collapsible bottom log drawer
        self.log_drawer = QFrame()
        self.log_drawer.setObjectName("drawer")
        self.log_drawer.setMinimumHeight(0)
        self.log_drawer.setMaximumHeight(0)
        self.log_drawer.setVisible(False)
        dl = QVBoxLayout(self.log_drawer)
        dl.setContentsMargins(12, 6, 12, 6)
        dl.setSpacing(4)
        dh = QHBoxLayout()
        dlbl = QLabel("日志")
        dlbl.setObjectName("muted")
        dh.addWidget(dlbl)
        dh.addStretch(1)
        clr_log = QPushButton("清空")
        clr_log.setObjectName("ghost")
        clr_log.clicked.connect(lambda: self.log_edit.clear())
        cls_log = QPushButton("收起")
        cls_log.setObjectName("ghost")
        cls_log.clicked.connect(self._toggle_log_drawer)
        dh.addWidget(clr_log)
        dh.addWidget(cls_log)
        dl.addLayout(dh)
        self.log_edit = QPlainTextEdit()
        self.log_edit.setObjectName("logBox")
        self.log_edit.setReadOnly(True)
        dl.addWidget(self.log_edit, 1)
        outer.addWidget(self.log_drawer)

        # 4. Minimal bottom status bar
        sb = QFrame()
        sb.setObjectName("statusbar")
        sb.setFixedHeight(26)
        sbl = QHBoxLayout(sb)
        sbl.setContentsMargins(14, 0, 12, 0)
        sbl.setSpacing(8)
        self.sb_dot = QLabel("●")
        self.sb_status = QLabel("就绪")
        self.sb_metrics = QLabel("")
        self.sb_metrics.setObjectName("muted")
        self.sb_metrics.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        self.sb_metrics.setMinimumWidth(260)
        self.sb_log_btn = QPushButton("日志 ▴")
        self.sb_log_btn.setObjectName("ghost")
        self.sb_log_btn.clicked.connect(self._toggle_log_drawer)
        sbl.addWidget(self.sb_dot)
        sbl.addWidget(self.sb_status)
        sbl.addStretch(1)
        sbl.addWidget(self.sb_metrics)
        sbl.addWidget(self.sb_log_btn)
        outer.addWidget(sb)

        self._switch_stage(0, animate=False)
        self._refresh_target_pill()
        self._update_status_bar()

    def _bind_shortcuts(self) -> None:
        QShortcut(QKeySequence("Ctrl+K"), self, activated=self._open_symbol_palette)
        QShortcut(QKeySequence("Ctrl+L"), self, activated=self._toggle_log_drawer)
        QShortcut(QKeySequence("Space"), self, activated=self._shortcut_pause)

    def _shortcut_pause(self) -> None:
        if self._running:
            self._toggle_pause()

    def _apply_cfg(self) -> None:
        app = QApplication.instance()
        if app is not None:
            apply_qt_palette(app, self.cfg)
            app.setStyleSheet(build_qss(self.cfg))
        self.hud.apply_theme()
        style_menu(self.conn_menu, self.cfg)
        self._sync_pause_btn()
        self.wave_view.apply_defaults_from_cfg()
        self.pose_view.apply_theme()
        if self._settings_dlg is not None and self._settings_dlg.isVisible():
            self._settings_dlg.sync_theme()
        self._update_status_bar()
        self._refresh_log_btn()

    def _switch_stage(self, idx: int, animate: bool = True) -> None:
        changed = (self.stack.currentIndex() != idx)
        self.stack.setCurrentIndex(idx)
        labels = ("波形", "3D 姿态")
        for i, btn in enumerate((self.btn_tab_wave, self.btn_tab_pose)):
            active = (i == idx)
            btn.setText(f"✓ {labels[i]}" if active else labels[i])
            btn.setProperty("active", "true" if active else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)
        if idx == 0:
            self.wave_view.canvas.repaint()
            self.wave_view.canvas.setFocus(Qt.OtherFocusReason)
        else:
            self.pose_view.canvas.setGeometry(self.pose_view.rect())
            self.pose_view.canvas.repaint()
            self.pose_view.toggle_btn.raise_()
            self.pose_view.canvas.setFocus(Qt.OtherFocusReason)
        self.hud.raise_()
        self.hud.update()

        if animate and changed and self.cfg.get("animations", True):
            if self._stage_anim is not None:
                self._stage_anim.stop()
            anim = QVariantAnimation(self)
            anim.setDuration(150)
            anim.setStartValue(105)
            anim.setEndValue(0)
            anim.setEasingCurve(QEasingCurve.OutCubic)
            anim.valueChanged.connect(lambda v: self._fade_veil.set_alpha(int(v)))
            anim.finished.connect(lambda: (self._fade_veil.set_alpha(0), self.hud.update()))
            self._stage_anim = anim
            self._fade_veil.set_alpha(105)
            self._fade_veil.raise_()
            self.hud.raise_()
            anim.start()

    # ------------------------------------------------------------------ Target & Logs
    def _refresh_target_pill(self) -> None:
        ms_val = max(0.1, float(self.poll_ms))
        ms_str = f"{ms_val:.2f}".rstrip("0").rstrip(".")
        hz_val = 1000.0 / ms_val
        hz_str = f"{hz_val:.0f}Hz" if hz_val >= 10.0 else f"{hz_val:.1f}Hz"
        if self.mock_mode:
            txt = f"Mock · {ms_str}ms ({hz_str}) ▾"
        else:
            elf = Path(self.elf_path).name if self.elf_path else "未选 ELF"
            if len(elf) > 20:
                elf = elf[:17] + "…"
            txt = f"{elf} · {self.device_name} · {hz_str} ▾"
        self.target_btn.setText(txt)

    def _open_target_popover(self) -> None:
        pop = TargetPopover(
            self,
            get_state=lambda: {
                "elf": self.elf_path,
                "device": self.device_name,
                "speed": self.speed_khz,
                "poll_ms": self.poll_ms,
                "mock": self.mock_mode,
            },
            on_apply=self._apply_target_state,
            last_dir=self._last_dir,
            remember_dir=self._remember_dir,
        )
        self._target_dlg = pop
        pos = self.target_btn.mapToGlobal(self.target_btn.rect().bottomLeft())
        pop.move(pos.x(), pos.y() + 8)
        pop.exec()

    def _apply_target_state(self, st: dict) -> None:
        self.elf_path = st["elf"]
        self.device_name = st["device"]
        self.speed_khz = int(st["speed"])
        self.poll_ms = max(0.1, float(st["poll_ms"]))
        self.mock_mode = bool(st["mock"])
        self._poll_val = self.poll_ms
        self._refresh_target_pill()

    def _log(self, msg: str, level: str = "info") -> None:
        color_key = {"info": "fg", "ok": "ok", "warn": "warn", "error": "danger"}.get(level, "fg")
        ts = time.strftime("%H:%M:%S")
        cursor = self.log_edit.textCursor()
        cursor.movePosition(cursor.MoveOperation.End)
        fmt_ts = QTextCharFormat()
        fmt_ts.setForeground(QColor(self.cfg["muted"]))
        cursor.insertText(f"[{ts}] ", fmt_ts)
        fmt_msg = QTextCharFormat()
        fmt_msg.setForeground(QColor(self.cfg[color_key]))
        cursor.insertText(f"{msg}\n", fmt_msg)
        self.log_edit.setTextCursor(cursor)
        self.log_edit.ensureCursorVisible()
        if level in ("warn", "error") and not self._log_visible:
            self._log_unread_warn = True
            self._refresh_log_btn()

    def _toggle_log_drawer(self) -> None:
        self._log_visible = not self._log_visible
        target_h = 148 if self._log_visible else 0
        if self._log_visible:
            self._log_unread_warn = False
            self.log_drawer.setVisible(True)
        self._refresh_log_btn()

        if not self.cfg.get("animations", True):
            self.log_drawer.setMinimumHeight(target_h)
            self.log_drawer.setMaximumHeight(target_h)
            self.log_drawer.setVisible(self._log_visible)
            QTimer.singleShot(0, self.hud.reposition)
            return

        if self._log_anim is not None:
            self._log_anim.stop()
        cur_h = self.log_drawer.height() if self.log_drawer.isVisible() else 0
        grp = QParallelAnimationGroup(self)
        for prop in (b"minimumHeight", b"maximumHeight"):
            anim = QPropertyAnimation(self.log_drawer, prop)
            anim.setDuration(180)
            anim.setStartValue(cur_h)
            anim.setEndValue(target_h)
            anim.setEasingCurve(QEasingCurve.OutCubic)
            anim.valueChanged.connect(lambda _v: self.hud.reposition())
            grp.addAnimation(anim)

        def on_done() -> None:
            if not self._log_visible:
                self.log_drawer.setVisible(False)
            self.hud.reposition()

        grp.finished.connect(on_done)
        self._log_anim = grp
        grp.start()

    def _refresh_log_btn(self) -> None:
        if self._log_visible:
            self.sb_log_btn.setText("日志 ▾")
            self.sb_log_btn.setStyleSheet("")
        elif self._log_unread_warn:
            self.sb_log_btn.setText("● 日志 ▴")
            self.sb_log_btn.setStyleSheet(f"color: {self.cfg['warn']}; font-weight: 600;")
        else:
            self.sb_log_btn.setText("日志 ▴")
            self.sb_log_btn.setStyleSheet("")

    def _update_status_bar(self) -> None:
        s = self._status_text
        if "失败" in s or "错误" in s:
            dot = self.cfg["danger"]
        elif s == "已暂停":
            dot = self.cfg["warn"]
        elif s.startswith("已连接") or s == "采集中":
            dot = self.cfg["ok"]
        else:
            dot = self.cfg["muted"]
        self.sb_dot.setStyleSheet(f"color: {dot};")
        self.sb_status.setText(s)
        if self._fps_last > 0 or self._smp_last > 0 or self._acq_mode:
            parts = [f"FPS {self._fps_last}", f"{self._smp_last} Hz"]
            if self._acq_mode:
                parts.append(self._acq_mode)
            if self._skip_count > 0:
                parts.append(f"跳拍 {self._skip_count}")
            self.sb_metrics.setText(" · ".join(parts))
        else:
            self.sb_metrics.setText("")

    def _on_wave_fps(self, fps: int) -> None:
        if self.stack.currentIndex() == 0:
            self._fps_last = fps
            self._update_status_bar()

    def _on_pose_fps(self, fps: int) -> None:
        if self.stack.currentIndex() == 1:
            self._fps_last = fps
            self._update_status_bar()

    # ------------------------------------------------------------------ Directories
    def _last_dir(self, kind: str = "elf") -> str:
        key = f"last_dir_{kind}"
        d = str(self.cfg.get(key, "") or "")
        if not d and kind == "elf":
            d = str(self.cfg.get("last_dir", "") or "")
        if d and Path(d).is_dir():
            return d
        return str(Path.home())

    def _remember_dir(self, path: str, kind: str = "elf") -> None:
        parent = str(Path(path).parent)
        key = f"last_dir_{kind}"
        if Path(parent).is_dir() and self.cfg.get(key) != parent:
            self.cfg[key] = parent
            save_config(self.cfg)

    # ------------------------------------------------------------------ Connection & Symbols
    def _on_conn_click(self) -> None:
        if self.backend is not None and self.backend.connected:
            self._toggle_connect()
            return
        pos = self.conn_btn.mapToGlobal(self.conn_btn.rect().bottomLeft())
        self.conn_menu.exec(pos)

    def _toggle_connect(self, mode: str = "download") -> None:
        if self.backend is not None and self.backend.connected:
            self._stop_session()
            self._log("已断开", "info")
            return
        try:
            if self.mock_mode:
                backend = MockBackend()
                backend.connect(mode=mode)
                self.backend = backend
                self._status_text = "已连接 · Mock"
                self.conn_btn.setObjectName("connected")
                self.conn_btn.setText("断开")
                self.conn_btn.style().unpolish(self.conn_btn)
                self.conn_btn.style().polish(self.conn_btn)
                self.start_btn.setEnabled(True)
                self._update_status_bar()
                self._log("已连接 (Mock)", "ok")
                self._load_symbols_from_backend()
                return

            if not self.elf_path:
                raise ValueError("请先在目标配置中选择 ELF 文件或开启 Mock")
            backend = JLinkBackend(device=self.device_name, speed_khz=self.speed_khz, tif="SWD")
            self._log(f"连接 {backend.device} ({self.speed_khz} kHz)…", "info")
            if not backend.connect(mode=mode):
                raise RuntimeError("连接失败")
            self.backend = backend
            kind = "Reset" if mode == "download" else "Attach"
            self._status_text = f"已连接 · {kind}"
            self.conn_btn.setObjectName("connected")
            self.conn_btn.setText("断开")
            self.conn_btn.style().unpolish(self.conn_btn)
            self.conn_btn.style().polish(self.conn_btn)
            self.start_btn.setEnabled(True)
            self._update_status_bar()
            self._log(f"J-Link 已连接 ({backend.probe_info}, {kind})", "ok")
            self._load_symbols_from_backend()
            self._start_dwarf_loader(self.elf_path)
        except Exception as exc:  # noqa: BLE001
            self._status_text = "连接失败"
            self._update_status_bar()
            self._log(f"连接失败: {exc}", "error")
            QMessageBox.critical(self, "连接失败", str(exc))

    def _load_symbols_from_backend(self) -> None:
        self.symbols = []
        if isinstance(self.backend, MockBackend):
            for var in self.backend.symbols.values():
                self.symbols.append(Var(var.name, var.addr, var.size, var.dtype, var.count,
                                        is_struct=var.is_struct, layout=var.layout))
        elif self.elf_path:
            for s in list_symbols(self.elf_path):
                dtype, count = infer_dtype(s.name, s.size)
                self.symbols.append(Var(s.name, s.addr, s.size, dtype, count))
        self._log(f"已加载 {len(self.symbols)} 符号", "info")
        if self._palette_dlg is not None and self._palette_dlg.isVisible():
            self._palette_dlg.refresh()
        self.pose_view.refresh_symbol_choices()

    def _start_dwarf_loader(self, elf_path: str) -> None:
        self._dwarf_result = {}
        self._dwarf_done = threading.Event()
        self._dwarf_applied = False
        self._log("解析 DWARF 调试信息…", "info")

        def worker() -> None:
            try:
                d = load_dwarf_types(elf_path)
            except Exception as exc:  # noqa: BLE001
                self._dwarf_result = {"__err__": str(exc)}
                self._dwarf_done.set()
                return
            self._dwarf_result = d
            self._dwarf_done.set()

        threading.Thread(target=worker, daemon=True).start()
        self._dwarf_timer.start(250)

    def _check_dwarf(self) -> None:
        if self.backend is None:
            self._dwarf_timer.stop()
            return
        if self._dwarf_done.is_set() and not self._dwarf_applied:
            self._dwarf_applied = True
            self._dwarf_timer.stop()
            err = self._dwarf_result.pop("__err__", None) if isinstance(self._dwarf_result, dict) else None
            if err:
                self._log(f"DWARF 失败: {err}", "warn")
            self._apply_dwarf_types(self._dwarf_result)

    def _apply_dwarf_types(self, d: dict) -> None:
        if not d:
            self._log("DWARF: 无类型信息", "info")
            return
        by_name = {v.name: v for v in self.symbols}
        n_struct = n_arr = n_refine = 0
        for name, node in d.items():
            var = by_name.get(name)
            if var is None:
                continue
            if node.kind in ("struct", "union"):
                var.is_struct = True
                var.layout = node
                var.dtype = "u8"
                var.count = max(1, node.size)
                n_struct += 1
            elif node.kind == "array" and node.elem is not None:
                var.layout = node
                if node.elem.kind == "base":
                    var.dtype = node.elem.dtype
                    var.count = node.count
                    var.is_struct = False
                else:
                    var.dtype = "u8"
                    var.count = node.count
                n_arr += 1
            elif node.kind == "base" and var.dtype != node.dtype:
                var.dtype = node.dtype
                var.count = max(1, var.size // node.size)
                var.layout = None
                n_refine += 1
        self._log(f"DWARF: {n_struct} 结构体 / {n_arr} 数组 / {n_refine} 修正", "info")
        for it in self.watch:
            nv = by_name.get(it.var.name)
            if nv is not None:
                it.var.is_struct = nv.is_struct
                it.var.layout = nv.layout
                it.var.dtype = nv.dtype
                it.var.count = nv.count
        self.hud.sync_watch_list(self.watch)
        if self._palette_dlg is not None and self._palette_dlg.isVisible():
            self._palette_dlg.refresh()

    # ------------------------------------------------------------------ Watch management
    def _use_archive(self) -> bool:
        return bool(self.cfg.get("archive", False))

    def _hist_limit(self) -> int:
        try:
            secs = float(self.cfg.get("hist_seconds", 80.0))
        except (TypeError, ValueError):
            secs = 80.0
        secs = min(600.0, max(10.0, secs))
        target_hz = max(250.0, 1000.0 / max(0.05, float(self._poll_val)))
        return int(min(HIST_LIMIT_MAX, max(HIST_LIMIT_MIN, secs * target_hz)))

    def _add_watch(self, var: Var) -> None:
        existing = next((w for w in self.watch if w.var.name == var.name), None)
        if existing is not None:
            if existing.is_sub:
                existing.is_sub = False
                self.hud.sync_watch_list(self.watch)
                self.wave_view.canvas.update()
            return
        color = PALETTE[self._color_idx % len(PALETTE)]
        self._color_idx += 1
        item = WatchItem(
            var=var,
            color=color,
            maxlen=None if not self._use_archive() else self._hist_limit(),
        )
        with self._state_lock:
            self.watch.append(item)
        self.hud.sync_watch_list(self.watch)
        self.wave_view.canvas.update()
        if self._hist_dlg is not None and self._hist_dlg.isVisible():
            self._hist_dlg.refresh_vars()
        self._log(f"+ {var.name}", "info")

    def _toggle_sub_watch(self, var: Var) -> None:
        """Toggle individual observation of a struct/array child item."""
        action: str | None = None
        with self._state_lock:
            existing = next((w for w in self.watch if w.var.name == var.name), None)
            if existing is not None:
                if existing.is_sub:
                    self.watch = [w for w in self.watch if w.var.name != var.name]
                    action = f"- {var.name}"
                else:
                    existing.visible = not existing.visible
            else:
                color = PALETTE[self._color_idx % len(PALETTE)]
                self._color_idx += 1
                self.watch.append(
                    WatchItem(
                        var=var,
                        color=color,
                        maxlen=None if not self._use_archive() else self._hist_limit(),
                        is_sub=True,
                    )
                )
                action = f"+ {var.name}"
        self.hud.sync_watch_list(self.watch)
        self.wave_view.canvas.update()
        if self._hist_dlg is not None and self._hist_dlg.isVisible():
            self._hist_dlg.refresh_vars()
        if action:
            self._log(action, "info")

    def _remove_watch(self, name: str) -> None:
        dot_prefix = f"{name}."
        idx_prefix = f"{name}["
        with self._state_lock:
            self.watch = [
                w
                for w in self.watch
                if w.var.name != name
                and not (
                    w.is_sub
                    and (w.var.name.startswith(dot_prefix) or w.var.name.startswith(idx_prefix))
                )
            ]
        self.hud.sync_watch_list(self.watch)
        self.wave_view.canvas.update()

    def _set_watch_color(self, name: str, color: str) -> None:
        it = next((w for w in self.watch if w.var.name == name), None)
        if it is not None:
            it.color = color
            self.hud.sync_watch_list(self.watch)
            self.wave_view.canvas.update()

    def _toggle_watch_vis(self, name: str) -> None:
        it = next((w for w in self.watch if w.var.name == name), None)
        if it is not None:
            it.visible = not it.visible
            self.hud.sync_watch_list(self.watch)
            self.wave_view.canvas.update()

    def _set_watch_subplot(self, name: str, subplot_idx: int) -> None:
        it = next((w for w in self.watch if w.var.name == name), None)
        if it is None:
            return
        sp = max(0, min(3, int(subplot_idx)))
        it.subplot_idx = sp
        if self.wave_view.canvas.subplot_count < sp + 1:
            self.wave_view.set_subplot_count(sp + 1)
        self.hud.sync_watch_list(self.watch)
        self.wave_view.canvas.update()

    def _toggle_watch_norm(self, name: str) -> None:
        it = next((w for w in self.watch if w.var.name == name), None)
        if it is None:
            return
        it.normalized = not it.normalized
        self.hud.sync_watch_list(self.watch)
        self.wave_view.canvas.update()

    def _on_hud_children(self, child_map: dict[str, Var]) -> None:
        with self._state_lock:
            self._child_vars = child_map

    def _reorder_watch(self, root_names: list[str]) -> None:
        rank = {name: i for i, name in enumerate(root_names)}
        with self._state_lock:
            roots = [w for w in self.watch if not w.is_sub]
            subs = [w for w in self.watch if w.is_sub]
            roots.sort(key=lambda w: rank.get(w.var.name, len(rank)))
            self.watch = roots + subs
        self.wave_view.canvas.update()

    def _write_var_value(self, var: Var, text: str) -> None:
        if self.backend is None or not self.backend.connected:
            QMessageBox.information(self, "提示", "请先连接设备")
            return
        try:
            parts = [p for p in text.replace(",", " ").split() if p]
            values = [float(p) for p in parts]
            if var.count > 1 and len(values) != var.count:
                raise ValueError(f"需 {var.count} 个值")
            if var.count == 1 and not values:
                raise ValueError("需 1 个值")
            if var.dtype in ("u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64"):
                values = [int(round(v)) for v in values]
            data = pack_value(var, values)
            self.backend.write(var.addr, data)
            self._pose_var_cache.pop(var.name, None)
            self._log(f"写入 {var.name} = {format_values(values)}", "ok")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.warning(self, "写入失败", str(exc))

    def _bind_pose_var(self, kind: str, var: Var) -> None:
        self.pose_view.bind_variable(kind, var.name)

    def _latest_var(self, name: str):
        name = (name or "").strip()
        if not name:
            return None
        for it in self.watch:
            if it.var.name == name:
                if it.last_vals:
                    vals = it.last_vals
                    self._pose_var_cache[name] = vals
                    return vals
                return self._pose_var_cache.get(name)
        if self._paused and name in self._pose_var_cache:
            return self._pose_var_cache[name]
        var = resolve_var(name, self.symbols, self._child_vars)
        if var is None or self.backend is None:
            return self._pose_var_cache.get(name)
        try:
            with self._state_lock:
                raw = self.backend.read(var.addr, var.total_bytes)
            vals = unpack_value(var, raw)
            self._pose_var_cache[name] = vals
            return vals
        except Exception:  # noqa: BLE001
            return self._pose_var_cache.get(name)

    # ------------------------------------------------------------------ Polling
    def _start_polling(self) -> None:
        if self._running:
            return
        if self.backend is None or not self.backend.connected:
            QMessageBox.information(self, "提示", "请先连接设备")
            return
        while True:
            try:
                self._queue.get_nowait()
            except queue.Empty:
                break
        self._running = True
        self._paused = False
        self._pause_t0 = None
        self._pose_var_cache.clear()
        self.pose_view.set_paused(False)
        self._t0 = time.monotonic()
        self._poll_val = max(0.1, float(self.poll_ms))
        self._smp_t0 = time.monotonic()
        self._smp_n = 0
        self._acq_mode = ""
        self._skip_count = 0
        self._skip_warned = False
        self._last_sample_t = 0.0
        self._thread = threading.Thread(target=self._poll_loop, daemon=True)
        self._thread.start()
        self._drain_timer.start(16)
        self.start_btn.setEnabled(False)
        self.pause_btn.setEnabled(True)
        self._sync_pause_btn()
        self.stop_btn.setEnabled(True)
        self._status_text = "采集中"
        self._update_status_bar()

    def _sync_pause_btn(self) -> None:
        if self._paused:
            self.pause_btn.setIcon(QIcon())
            self.pause_btn.setText("▶ 恢复")
        else:
            self.pause_btn.setIcon(make_pause_icon(self.cfg.get("fg", "#E2E6F2")))
            self.pause_btn.setIconSize(QSize(13, 13))
            self.pause_btn.setText("暂停")

    def _toggle_pause(self) -> None:
        if not self._running:
            return
        self._paused = not self._paused
        if self._paused:
            self._pause_t0 = time.monotonic()
            self.pose_view.set_paused(True)
        else:
            if self._pause_t0 is not None:
                self.pose_view.shift_trails(max(0.0, time.monotonic() - self._pause_t0))
                self._pause_t0 = None
            self.pose_view.set_paused(False)
            self._smp_t0 = time.monotonic()
            self._smp_n = 0
        self._sync_pause_btn()
        self._status_text = "已暂停" if self._paused else "采集中"
        self._update_status_bar()

    def _stop_polling(self) -> None:
        self._running = False
        self._paused = False
        self._pause_t0 = None
        self.pose_view.set_paused(False)
        self._drain_timer.stop()
        t = self._thread
        if t is not None and t.is_alive():
            t.join(timeout=0.5)
        self._thread = None
        self._acq_mode = ""
        connected = self.backend is not None and self.backend.connected
        self.start_btn.setEnabled(connected)
        self.pause_btn.setEnabled(False)
        self._sync_pause_btn()
        self.stop_btn.setEnabled(False)
        self._update_status_bar()

    def _stop_session(self) -> None:
        self._stop_polling()
        self._pose_var_cache.clear()
        if self.backend is not None:
            self.backend.disconnect()
            self.backend = None
        self.start_btn.setEnabled(False)
        self._status_text = "就绪"
        self.conn_btn.setObjectName("primary")
        self.conn_btn.setText("连接 ▾")
        self.conn_btn.style().unpolish(self.conn_btn)
        self.conn_btn.style().polish(self.conn_btn)
        self._update_status_bar()

    def _snapshot_read_plan(self) -> tuple[tuple, list[Var], set[str], set[str], list[ReadRegion]]:
        with self._state_lock:
            roots = [w.var for w in self.watch if w.var.total_bytes > 0]
            root_names = {v.name for v in roots}
            child_pairs = [(cid, v) for cid, v in self._child_vars.items()
                           if cid not in root_names and v.total_bytes > 0]
        child_names = {cid for cid, _ in child_pairs}
        all_vars = roots + [v for _, v in child_pairs]
        key = tuple((v.name, v.addr, v.total_bytes) for v in all_vars)
        regions = coalesce_read_regions(all_vars, max_gap=32, max_block_bytes=1024)
        return key, all_vars, root_names, child_names, regions

    @staticmethod
    def _unpack_regions(
        regions: list[ReadRegion],
        raw_blobs: list[bytes],
        root_names: set[str],
        child_names: set[str],
    ) -> tuple[list, list]:
        snapshots = []
        child_snaps = []
        seen_root: set[str] = set()
        seen_child: set[str] = set()
        for region, blob in zip(regions, raw_blobs):
            for var, off in region.slices:
                end = off + var.total_bytes
                if end > len(blob):
                    continue
                raw = blob[off:end]
                try:
                    vals = unpack_value(var, raw)
                except Exception:  # noqa: BLE001
                    continue
                nm = var.name
                if nm in root_names and nm not in seen_root:
                    seen_root.add(nm)
                    snapshots.append((nm, vals, raw))
                elif nm in child_names and nm not in seen_child:
                    seen_child.add(nm)
                    child_snaps.append((nm, vals, raw))
        return snapshots, child_snaps

    def _poll_loop(self) -> None:
        cached_key: tuple | None = None
        all_vars: list[Var] = []
        root_names: set[str] = set()
        child_names: set[str] = set()
        regions: list[ReadRegion] = []
        hss_disabled = False
        hss_caps: dict | None = None
        hss_caps_queried = False
        hss_key: tuple | None = None
        hss_regions: list[ReadRegion] = []
        hss_logged = False
        last_t = 0.0
        is_mock = isinstance(self.backend, MockBackend)
        is_jlink = isinstance(self.backend, JLinkBackend)
        next_t = time.monotonic()
        pacing_ready = False

        try:
            while self._running:
                period = max(0.0001, float(self._poll_val) / 1000.0)
                if self._paused:
                    if is_jlink and self.backend.hss_active:
                        self.backend.hss_stop()
                        hss_key = None
                    pacing_ready = False
                    next_t = time.monotonic() + period
                    time.sleep(0.02)
                    continue

                with self._state_lock:
                    cur_key = tuple(
                        (w.var.name, w.var.addr, w.var.total_bytes) for w in self.watch if w.var.total_bytes > 0
                    ) + tuple(
                        (cid, v.addr, v.total_bytes)
                        for cid, v in self._child_vars.items()
                        if v.total_bytes > 0
                    )
                if cur_key != cached_key:
                    cached_key, all_vars, root_names, child_names, regions = self._snapshot_read_plan()
                    if len(cur_key) != len(cached_key):
                        cached_key = cur_key

                if not regions:
                    if is_jlink and self.backend.hss_active:
                        self.backend.hss_stop()
                        hss_key = None
                    pacing_ready = False
                    time.sleep(0.02)
                    continue

                # Prefer SEGGER J-Link HSS hardware sampling when enabled & supported
                if is_jlink and self.cfg.get("jlink_hss", True) and not hss_disabled:
                    if not hss_caps_queried:
                        hss_caps_queried = True
                        hss_caps = self.backend.hss_get_caps()
                        if hss_caps is None:
                            hss_disabled = True
                            self._queue.put(("log", "当前 J-Link 不支持 HSS 接口，自动使用 SWD 块合并高速轮询", "info"))
                    if not hss_disabled and hss_caps is not None:
                        period_us = max(10, int(round(period * 1_000_000.0)))
                        want_hss_key = (cached_key, period_us)
                        if not self.backend.hss_active or hss_key != want_hss_key:
                            cand_regions = regions
                            if len(cand_regions) > hss_caps["max_blocks"]:
                                cand_regions = coalesce_read_regions(all_vars, max_gap=128, max_block_bytes=1024)
                            if len(cand_regions) > hss_caps["max_blocks"]:
                                hss_disabled = True
                                self._queue.put((
                                    "log",
                                    f"观测连续块数 ({len(cand_regions)}) 超出 HSS 上限 ({hss_caps['max_blocks']})，已切换 SWD 块合并轮询",
                                    "info",
                                ))
                            else:
                                anchor = max(time.monotonic() - self._t0, last_t + 1e-6)
                                ok, err = self.backend.hss_start(
                                    [(r.addr, r.size) for r in cand_regions], period_us, t_anchor=anchor
                                )
                                if not ok:
                                    hss_disabled = True
                                    self._queue.put(("log", f"{err}，自动切换为 SWD 块合并轮询", "warn"))
                                else:
                                    hss_regions = cand_regions
                                    hss_key = want_hss_key
                                    if not hss_logged:
                                        hss_logged = True
                                        self._queue.put((
                                            "log",
                                            f"已启用 J-Link HSS 硬件定时采样 ({len(hss_regions)} 块 · {period_us} µs)",
                                            "ok",
                                        ))

                    if not hss_disabled and self.backend.hss_active:
                        try:
                            batch = self.backend.hss_read()
                        except Exception as exc:  # noqa: BLE001
                            self.backend.hss_stop()
                            hss_disabled = True
                            self._queue.put(("log", f"HSS 读取中断 ({exc})，已切回 SWD 块合并轮询", "warn"))
                        else:
                            if batch:
                                frames = []
                                for t_s, block_parts in batch:
                                    if t_s < last_t:
                                        t_s = last_t
                                    last_t = t_s
                                    snaps, c_snaps = self._unpack_regions(
                                        hss_regions, block_parts, root_names, child_names
                                    )
                                    frames.append((t_s, snaps, c_snaps))
                                self._queue.put(("batch", frames, "HSS", 0))
                            else:
                                time.sleep(min(0.004, max(0.001, period * 0.5)))
                            continue

                # Coalesced SWD block polling / Mock backend
                try:
                    self.backend.tick()
                except Exception:  # noqa: BLE001
                    pass

                t_before = time.monotonic()
                try:
                    raw_map = self.backend.read_regions(regions)
                    blobs = [raw_map[id(r)] for r in regions]
                except Exception:  # noqa: BLE001
                    blobs = []
                    for r in regions:
                        try:
                            blobs.append(self.backend.read(r.addr, r.size))
                        except Exception:  # noqa: BLE001
                            blobs.append(b"")
                t_after = time.monotonic()
                t_s = max(last_t, ((t_before + t_after) * 0.5) - self._t0)
                last_t = t_s

                snaps, c_snaps = self._unpack_regions(regions, blobs, root_names, child_names)
                skip_inc = 0
                if pacing_ready and not is_mock and (t_after - next_t) > period * 0.5:
                    skip_inc = max(1, int((t_after - next_t) // period))
                mode_tag = "Mock" if is_mock else f"SWD×{len(regions)}"
                self._queue.put(("batch", [(t_s, snaps, c_snaps)], mode_tag, skip_inc))

                if not pacing_ready:
                    next_t = t_after + period
                    pacing_ready = True
                else:
                    next_t += period
                delay = next_t - time.monotonic()
                if delay < -4.0 * period:
                    next_t = time.monotonic()
                elif delay > 0.0:
                    time.sleep(delay)
        finally:
            if is_jlink:
                self.backend.hss_stop()

    def _drain_queue(self) -> None:
        if not self._running:
            return
        if self._paused:
            try:
                while True:
                    self._queue.get_nowait()
            except queue.Empty:
                pass
            return
        last_by_name = None
        last_children = []
        mode_changed = False
        try:
            while True:
                item_msg = self._queue.get_nowait()
                kind = item_msg[0]
                if kind == "log":
                    self._log(item_msg[1], item_msg[2])
                    continue
                _tag, frames, acq_mode, skip_inc = item_msg
                if acq_mode != self._acq_mode:
                    self._acq_mode = acq_mode
                    mode_changed = True
                if skip_inc:
                    self._skip_count += skip_inc
                    mode_changed = True
                for t, snapshots, child_snaps in frames:
                    self._smp_n += 1
                    self._last_sample_t = t
                    by_name = {name: (vals, raw) for name, vals, raw in snapshots}
                    for w in self.watch:
                        got = by_name.get(w.var.name)
                        if got is not None:
                            w.append_sample(t, got[0], got[1])
                    last_by_name = by_name
                    last_children = child_snaps
        except queue.Empty:
            pass

        if self._skip_count >= 10 and not self._skip_warned:
            self._skip_warned = True
            target_hz = 1000.0 / max(0.1, float(self._poll_val))
            self._log(
                f"采样跟不上设定频率 ({target_hz:.0f} Hz，累计跳拍 {self._skip_count})：建议调高 SWD 时钟、降低目标频率或减少分散变量",
                "warn",
            )

        now = time.monotonic()
        if now - self._smp_t0 >= 0.5:
            self._smp_last = int(round(self._smp_n / (now - self._smp_t0)))
            self._smp_n = 0
            self._smp_t0 = now
            self._update_status_bar()
        elif mode_changed:
            self._update_status_bar()

        if last_by_name is not None and now - self._last_hud_upd >= 1.0 / 30.0:
            self._last_hud_upd = now
            self.hud.update_values(last_by_name, last_children)

        hz = max(1.0, min(1000.0, self.wave_view.canvas.display_hz))
        gate_w = max(0.014, 1.0 / hz)
        if self.stack.currentIndex() == 0 and now - self._last_wave_draw >= gate_w:
            self._last_wave_draw = now
            self.wave_view.canvas.update()
        gate_p = max(0.014, min(0.25, self.pose_view.canvas.pose_cost * 1.15))
        if self.stack.currentIndex() == 1 and now - self._last_pose_draw >= gate_p:
            self._last_pose_draw = now
            self.pose_view.canvas.update()

    # ------------------------------------------------------------------ Actions & Dialogs
    def _clear_plots(self) -> None:
        for item in self.watch:
            item.clear_samples()
        self._pose_var_cache.clear()
        self.pose_view.obj_trails.clear()
        self.wave_view.canvas.reset_view()
        self.pose_view.canvas.update()

    def _open_symbol_palette(self) -> None:
        if self._palette_dlg is None:
            self._palette_dlg = SymbolPaletteDialog(
                self,
                get_symbols=lambda: self.symbols,
                on_add_watch=self._add_watch,
                on_bind_pose=self._bind_pose_var,
                get_cfg=lambda: self.cfg,
            )
        else:
            self._palette_dlg.refresh()
        self._palette_dlg.show()
        self._palette_dlg.raise_()
        self._palette_dlg.activateWindow()
        self._palette_dlg.search_edit.setFocus()

    def _open_history(self) -> None:
        if self._hist_dlg is None:
            self._hist_dlg = HistoryDialog(
                self,
                get_watch=lambda: self.watch,
                get_disp_hz=lambda: self.wave_view.canvas.display_hz,
                on_export_csv=self._export_csv,
            )
        else:
            self._hist_dlg.refresh_vars()
            self._hist_dlg.refresh_table()
        self._hist_dlg.show()
        self._hist_dlg.raise_()

    def _export_csv(self) -> None:
        items = [w for w in self.watch if not w.var.is_struct]
        if not items or all(w.sample_count < 1 and not w._arch for w in items):
            QMessageBox.information(self, "提示", "暂无可导出样本")
            return
        default_path = str(Path(self._last_dir("csv")) / "Ozone_DataSampling.csv")
        path = ask_save_file(self, "导出 CSV", default_path, "CSV (*.csv);;所有文件 (*)")
        if not path:
            return
        self._remember_dir(path, "csv")
        mode = str(self.cfg.get("csv_mode", "raw"))
        prec = int(self.cfg.get("csv_precision", 9))
        n, mode_txt = export_watch_csv(path, items, mode=mode, precision=prec)
        self._log(f"导出 CSV: {Path(path).name} ({n} 行 · {mode_txt})", "ok")

    def _open_settings(self) -> None:
        first = self._settings_dlg is None
        if self._settings_dlg is None:
            self._settings_dlg = SettingsDialog(self, self.cfg, self._apply_cfg, self._log)
        if first or not self._settings_dlg.isVisible():
            g = self.frameGeometry()
            cx = g.x() + max(20, (g.width() - self._settings_dlg.width()) // 2)
            cy = g.y() + max(20, (g.height() - self._settings_dlg.height()) // 2)
            self._settings_dlg.move(cx, cy)
        self._settings_dlg.sync_theme()
        self._settings_dlg.show()
        self._settings_dlg.raise_()

    def closeEvent(self, event) -> None:  # noqa: N802
        self._stop_polling()
        self._dwarf_timer.stop()
        t = self._thread
        if t is not None and t.is_alive():
            t.join(timeout=0.3)
        if self.backend is not None:
            try:
                self.backend.disconnect()
            except Exception:  # noqa: BLE001
                pass
            self.backend = None
        self.wave_view.canvas.cleanup()
        self.pose_view.cleanup()
        self.pose_view.store_current()
        self.cfg["pose_objects"] = self.pose_view.pose_objs[:10]
        if self.pose_view.pose_objs:
            try:
                self.cfg["trail_seconds"] = min(
                    60.0, max(0.1, float(self.pose_view.pose_objs[0].get("trail", 1.0)))
                )
            except (TypeError, ValueError):
                pass
        save_config(self.cfg)
        super().closeEvent(event)


def main() -> None:
    """CLI / GUI entry point for live-debug (PySide6)."""
    import argparse
    import sys

    parser = argparse.ArgumentParser(description="live_debug GUI")
    parser.add_argument("--elf", default="", help="ELF/AXF path")
    parser.add_argument("--device", default="STM32F407IG", help="J-Link device name")
    parser.add_argument("--theme", default="", choices=["", "light", "dark"],
                        help="startup theme override")
    args = parser.parse_args()

    app = QApplication(sys.argv)
    app.setApplicationName("live-debug")
    app.setApplicationDisplayName("Live Debug")
    app.setDesktopFileName("live-debug")
    win = LiveDebugMainWindow(elf_path=args.elf, device=args.device, theme_override=args.theme)
    win.show()
    sys.exit(app.exec())
