"""Material Design 3 overlays & dialogs: Target, Symbol Palette, History, Settings."""

from __future__ import annotations

from typing import Callable

import numpy as np

from pathlib import Path

from PySide6.QtCore import QAbstractTableModel, QModelIndex, QPointF, QRectF, Qt, QTimer
from PySide6.QtGui import QColor, QFont, QFontDatabase, QPainter, QPen
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QDialog,
    QDoubleSpinBox,
    QFormLayout,
    QGridLayout,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMenu,
    QMessageBox,
    QPushButton,
    QSpinBox,
    QTableView,
    QTabWidget,
    QTreeWidget,
    QTreeWidgetItem,
    QVBoxLayout,
    QWidget,
)

from .backend import _SIZES, Var, format_values
from .core import (
    DARK_THEME,
    LIGHT_THEME,
    THEME_PRESETS,
    WatchItem,
    children_of,
    expandable,
    hist_rate,
    save_config,
    type_label,
)
from .qt_hud import populate_pose_submenu
from .qt_theme import ask_open_file, hex_to_rgba, make_themed_menu, paint_frosted_glass


def _make_rate_spins(init_ms: float, min_w: int | None = None) -> tuple[QDoubleSpinBox, QDoubleSpinBox, QHBoxLayout]:
    """Create linked millisecond-period and Hz-frequency QDoubleSpinBoxes."""
    v_ms = max(0.10, min(5000.0, float(init_ms)))
    poll_spin = QDoubleSpinBox()
    poll_spin.setRange(0.10, 5000.0)
    poll_spin.setDecimals(2)
    poll_spin.setSingleStep(0.5)
    poll_spin.setSuffix(" ms")
    if min_w is not None:
        poll_spin.setMinimumWidth(min_w)
    poll_spin.setValue(v_ms)

    freq_spin = QDoubleSpinBox()
    freq_spin.setRange(0.2, 10000.0)
    freq_spin.setDecimals(1)
    freq_spin.setSingleStep(50.0)
    freq_spin.setSuffix(" Hz")
    if min_w is not None:
        freq_spin.setMinimumWidth(min_w)
    freq_spin.setValue(1000.0 / v_ms)

    def on_ms(val: float) -> None:
        freq_spin.blockSignals(True)
        freq_spin.setValue(1000.0 / max(0.10, float(val)))
        freq_spin.blockSignals(False)

    def on_hz(val: float) -> None:
        poll_spin.blockSignals(True)
        poll_spin.setValue(max(0.10, min(5000.0, 1000.0 / max(0.2, float(val)))))
        poll_spin.blockSignals(False)

    poll_spin.valueChanged.connect(on_ms)
    freq_spin.valueChanged.connect(on_hz)

    row = QHBoxLayout()
    row.addWidget(poll_spin, 1 if min_w is None else 0)
    row.addWidget(QLabel("≈"))
    row.addWidget(freq_spin, 1 if min_w is None else 0)
    if min_w is not None:
        row.addStretch(1)
    return poll_spin, freq_spin, row


class TargetPopover(QDialog):
    """Target/ELF/SWD configuration dialog with workspace presets and M3 file picker."""

    def __init__(
        self,
        parent: QWidget,
        get_state: Callable[[], dict],
        on_apply: Callable[[dict], None],
        last_dir: Callable[[str], str],
        remember_dir: Callable[[str, str], None],
        get_presets: Callable[[], dict[str, dict]] | None = None,
        active_preset: str = "",
        on_save_preset: Callable[[str, dict], None] | None = None,
        on_apply_preset: Callable[[str], None] | None = None,
        on_delete_preset: Callable[[str], None] | None = None,
    ) -> None:
        super().__init__(parent)
        self.setWindowTitle("目标配置")
        self.setModal(True)
        self.setFixedWidth(510)
        self._on_apply = on_apply
        self._last_dir = last_dir
        self._remember_dir = remember_dir
        self._get_presets = get_presets or (lambda: {})
        self._on_save_preset = on_save_preset
        self._on_apply_preset = on_apply_preset
        self._on_delete_preset = on_delete_preset
        self._loading_preset = False
        self._preset_pending_apply = False

        st = get_state()
        lay = QVBoxLayout(self)
        lay.setContentsMargins(20, 18, 20, 16)
        lay.setSpacing(12)

        hdr = QLabel("目标配置")
        hdr.setObjectName("section")
        lay.addWidget(hdr)

        form = QFormLayout()
        form.setSpacing(10)

        preset_row = QHBoxLayout()
        preset_row.setSpacing(6)
        self.preset_cb = QComboBox()
        self.preset_cb.setToolTip("工作区预设：包含目标 ELF/芯片/SWD、3D 模型与窗口/波形设置")
        preset_row.addWidget(self.preset_cb, 1)

        self.apply_preset_btn = QPushButton("应用")
        self.apply_preset_btn.setAutoDefault(False)
        self.apply_preset_btn.setToolTip("加载选中预设的目标配置与全部桌面组件")
        self.apply_preset_btn.clicked.connect(self._apply_selected_preset)
        preset_row.addWidget(self.apply_preset_btn)

        self.save_preset_btn = QPushButton("保存预设")
        self.save_preset_btn.setObjectName("primary")
        self.save_preset_btn.setAutoDefault(False)
        self.save_preset_btn.setToolTip("将当前目标参数、3D 物体及全部桌面组件与观测波形存为预设")
        self.save_preset_btn.clicked.connect(self._save_current_as_preset)
        preset_row.addWidget(self.save_preset_btn)

        self.del_preset_btn = QPushButton("删除")
        self.del_preset_btn.setObjectName("ghost")
        self.del_preset_btn.setAutoDefault(False)
        self.del_preset_btn.clicked.connect(self._delete_selected_preset)
        preset_row.addWidget(self.del_preset_btn)
        form.addRow("工作区预设", preset_row)

        elf_row = QHBoxLayout()
        self.elf_edit = QLineEdit(st["elf"])
        self.elf_edit.setPlaceholderText("固件 .elf / .axf")
        browse_b = QPushButton("浏览…")
        browse_b.setAutoDefault(False)
        browse_b.clicked.connect(self._browse_elf)
        elf_row.addWidget(self.elf_edit, 1)
        elf_row.addWidget(browse_b)
        form.addRow("固件 ELF", elf_row)

        self.dev_cb = QComboBox()
        self.dev_cb.setEditable(True)
        self.dev_cb.addItems([
            "STM32F407IG", "STM32F407VG", "STM32F427IG",
            "STM32F103C8", "STM32F103ZE", "STM32H723VGT6",
            "STM32H743VIT6", "Cortex-M4", "Cortex-M7",
        ])
        self.dev_cb.setCurrentText(st["device"])
        form.addRow("目标芯片", self.dev_cb)

        sr_row = QHBoxLayout()
        self.speed_spin = QSpinBox()
        self.speed_spin.setRange(100, 50000)
        self.speed_spin.setSingleStep(500)
        self.speed_spin.setSuffix(" kHz")
        self.speed_spin.setValue(int(st["speed"]))
        sr_row.addWidget(self.speed_spin, 1)
        form.addRow("SWD 时钟", sr_row)

        self.poll_spin, self.freq_spin, rate_row = _make_rate_spins(float(st["poll_ms"]))
        form.addRow("采样周期 / 频率", rate_row)

        self.mock_chk = QCheckBox("离线模拟 (Mock)")
        self.mock_chk.setChecked(st["mock"])
        form.addRow("", self.mock_chk)
        lay.addLayout(form)

        self._refresh_presets(active_preset)
        self.preset_cb.currentIndexChanged.connect(self._on_preset_changed)
        for sig in (
            self.elf_edit.textEdited,
            self.dev_cb.currentTextChanged,
            self.speed_spin.valueChanged,
            self.poll_spin.valueChanged,
            self.mock_chk.toggled,
        ):
            sig.connect(self._mark_manual_edit)

        btns = QHBoxLayout()
        btns.addStretch(1)
        cancel_b = QPushButton("取消")
        cancel_b.setObjectName("ghost")
        cancel_b.setAutoDefault(False)
        cancel_b.clicked.connect(self.reject)
        ok_b = QPushButton("确定")
        ok_b.setObjectName("primary")
        ok_b.setAutoDefault(False)
        ok_b.clicked.connect(self._finish)
        btns.addWidget(cancel_b)
        btns.addWidget(ok_b)
        lay.addLayout(btns)

    def _mark_manual_edit(self, *_args) -> None:
        if not self._loading_preset:
            self._preset_pending_apply = False

    def _current_target_dict(self) -> dict:
        return {
            "elf": self.elf_edit.text().strip(),
            "device": self.dev_cb.currentText().strip() or "STM32F407IG",
            "speed": int(self.speed_spin.value()),
            "poll_ms": float(self.poll_spin.value()),
            "mock": bool(self.mock_chk.isChecked()),
        }

    def _refresh_presets(self, select_name: str = "") -> None:
        presets = self._get_presets()
        self._loading_preset = True
        try:
            self.preset_cb.blockSignals(True)
            self.preset_cb.clear()
            self.preset_cb.addItem("(当前 / 自定义)", "")
            for name in sorted(presets.keys()):
                self.preset_cb.addItem(name, name)
            idx = self.preset_cb.findData(select_name) if select_name else 0
            self.preset_cb.setCurrentIndex(max(0, idx))
            self.preset_cb.blockSignals(False)
            self._sync_preset_buttons()
        finally:
            self._loading_preset = False

    def _sync_preset_buttons(self) -> None:
        has_sel = bool(self.preset_cb.currentData())
        self.apply_preset_btn.setEnabled(has_sel and self._on_apply_preset is not None)
        self.del_preset_btn.setEnabled(has_sel and self._on_delete_preset is not None)
        self.save_preset_btn.setEnabled(self._on_save_preset is not None)

    def _on_preset_changed(self, _idx: int) -> None:
        self._sync_preset_buttons()
        name = str(self.preset_cb.currentData() or "")
        if not name:
            self._preset_pending_apply = False
            return
        preset = self._get_presets().get(name)
        if not isinstance(preset, dict):
            return
        t = preset.get("target") or {}
        self._loading_preset = True
        try:
            self.elf_edit.setText(str(t.get("elf", "")))
            self.dev_cb.setCurrentText(str(t.get("device", "STM32F407IG")))
            self.speed_spin.setValue(max(100, min(50000, int(t.get("speed", 4000)))))
            self.poll_spin.setValue(max(0.10, min(5000.0, float(t.get("poll_ms", 4.0)))))
            self.mock_chk.setChecked(bool(t.get("mock", False)))
        finally:
            self._loading_preset = False
        self._preset_pending_apply = True

    def _apply_selected_preset(self) -> None:
        name = str(self.preset_cb.currentData() or "")
        if not name or self._on_apply_preset is None:
            return
        self._on_apply_preset(name)
        self.accept()

    def _save_current_as_preset(self) -> None:
        if self._on_save_preset is None:
            return
        cur_name = str(self.preset_cb.currentData() or "")
        if not cur_name:
            elf = self.elf_edit.text().strip()
            cur_name = Path(elf).stem if elf else (f"Mock-{self.dev_cb.currentText().strip() or 'Demo'}")
        name, ok = QInputDialog.getText(
            self,
            "保存工作区预设",
            "输入预设名称（将保存目标 ELF/芯片/SWD、3D 模型与观测窗口）：",
            text=cur_name,
        )
        name = name.strip()
        if not ok or not name:
            return
        self._on_save_preset(name, self._current_target_dict())
        self._refresh_presets(name)
        self._preset_pending_apply = False

    def _delete_selected_preset(self) -> None:
        name = str(self.preset_cb.currentData() or "")
        if not name or self._on_delete_preset is None:
            return
        self._on_delete_preset(name)
        self._refresh_presets("")
        self._preset_pending_apply = False

    def _browse_elf(self) -> None:
        path = ask_open_file(
            self, "选择固件 ELF", self._last_dir("elf"),
            "ELF/AXF (*.elf *.axf *.out);;所有文件 (*)",
        )
        if path:
            self._remember_dir(path, "elf")
            self.elf_edit.setText(path)
            self.mock_chk.setChecked(False)
            self._preset_pending_apply = False

    def _finish(self) -> None:
        sel_name = str(self.preset_cb.currentData() or "")
        if self._preset_pending_apply and sel_name and self._on_apply_preset is not None:
            self._on_apply_preset(sel_name)
        else:
            self._on_apply(self._current_target_dict())
        self.accept()


class SymbolPaletteDialog(QDialog):
    """Ctrl+K command-palette style symbol index with DWARF tree & manual address add."""

    def __init__(
        self,
        parent: QWidget,
        get_symbols: Callable[[], list[Var]],
        on_add_watch: Callable[[Var], None],
        on_bind_pose: Callable[[str, Var], None],
        get_cfg: Callable[[], dict] | None = None,
    ) -> None:
        super().__init__(parent)
        self.setWindowTitle("变量索引")
        self.resize(620, 500)
        self._get_symbols = get_symbols
        self._on_add_watch = on_add_watch
        self._on_bind_pose = on_bind_pose
        self._get_cfg = get_cfg
        self._nodes: dict[int, Var] = {}

        lay = QVBoxLayout(self)
        lay.setContentsMargins(16, 14, 16, 14)
        lay.setSpacing(10)

        self.search_edit = QLineEdit()
        self.search_edit.setPlaceholderText("搜索符号 (Ctrl+K)…")
        self.search_edit.textChanged.connect(self.refresh)
        self.search_edit.returnPressed.connect(self._add_selected)
        lay.addWidget(self.search_edit)

        self.tree = QTreeWidget()
        self.tree.setHeaderLabels(["符号", "地址", "大小", "类型"])
        self.tree.setColumnWidth(0, 260)
        self.tree.setColumnWidth(1, 110)
        self.tree.setColumnWidth(2, 60)
        self.tree.setAlternatingRowColors(True)
        self.tree.itemExpanded.connect(self._on_expand)
        self.tree.itemDoubleClicked.connect(self._on_double)
        self.tree.setContextMenuPolicy(Qt.CustomContextMenu)
        self.tree.customContextMenuRequested.connect(self._on_context)
        lay.addWidget(self.tree, 1)

        man = QHBoxLayout()
        self.man_edit = QLineEdit()
        self.man_edit.setPlaceholderText("地址 0x20000000 或符号")
        self.man_edit.returnPressed.connect(self._add_manual)
        self.man_dtype = QComboBox()
        self.man_dtype.addItems(["auto", "f32", "f64", "u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64"])
        self.man_cnt = QSpinBox()
        self.man_cnt.setRange(1, 256)
        self.man_cnt.setValue(1)
        man_btn = QPushButton("添加")
        man_btn.setObjectName("primary")
        man_btn.setAutoDefault(False)
        man_btn.clicked.connect(self._add_manual)
        man.addWidget(self.man_edit, 1)
        man.addWidget(self.man_dtype)
        man.addWidget(QLabel("×"))
        man.addWidget(self.man_cnt)
        man.addWidget(man_btn)
        lay.addLayout(man)

        self.refresh()
        self.search_edit.setFocus()

    def refresh(self) -> None:
        filt = self.search_edit.text().strip().lower()
        self.tree.clear()
        self._nodes.clear()
        for v in self._get_symbols():
            if filt and filt not in v.name.lower():
                continue
            self._insert_item(None, v)
        if self.tree.topLevelItemCount() > 0:
            self.tree.setCurrentItem(self.tree.topLevelItem(0))

    def _insert_item(self, parent: QTreeWidgetItem | None, var: Var) -> QTreeWidgetItem:
        cols = [var.name, f"0x{var.addr:08X}", str(var.size), type_label(var)]
        item = QTreeWidgetItem(self.tree, cols) if parent is None else QTreeWidgetItem(parent, cols)
        self._nodes[id(item)] = var
        if expandable(var):
            item.setChildIndicatorPolicy(QTreeWidgetItem.ShowIndicator)
            QTreeWidgetItem(item, ["…", "", "", ""])
        return item

    def _on_expand(self, item: QTreeWidgetItem) -> None:
        var = self._nodes.get(id(item))
        if var is None:
            return
        if item.childCount() == 1 and item.child(0).text(0) == "…":
            item.takeChildren()
            for child in children_of(var):
                self._insert_item(item, child)

    def _on_double(self, item: QTreeWidgetItem, _col: int) -> None:
        var = self._nodes.get(id(item))
        if var is not None:
            self._on_add_watch(var)

    def _add_selected(self) -> None:
        item = self.tree.currentItem()
        if item is not None:
            var = self._nodes.get(id(item))
            if var is not None:
                self._on_add_watch(var)

    def _on_context(self, pos) -> None:
        item = self.tree.itemAt(pos)
        if item is None:
            return
        var = self._nodes.get(id(item))
        if var is None:
            return
        cfg = self._get_cfg() if self._get_cfg is not None else DARK_THEME
        menu = make_themed_menu(self.tree, cfg)
        menu.addAction("加入监视", lambda: self._on_add_watch(var))
        menu.addSeparator()
        populate_pose_submenu(menu, lambda kind: self._on_bind_pose(kind, var), cfg=cfg)
        menu.exec(self.tree.viewport().mapToGlobal(pos))

    def _add_manual(self) -> None:
        text = self.man_edit.text().strip()
        if not text:
            return
        try:
            if text.lower().startswith("0x"):
                addr = int(text, 16)
            elif all(ch in "0123456789abcdefABCDEF" for ch in text) and len(text) >= 4:
                addr = int(text, 16)
            else:
                var = next((v for v in self._get_symbols() if v.name == text), None)
                if var is None:
                    raise ValueError(f"未找到符号 '{text}'")
                self._on_add_watch(var)
                self.man_edit.clear()
                return
            count = self.man_cnt.value()
            dtype = self.man_dtype.currentText()
            if dtype == "auto":
                dtype = "f32"
            if dtype not in _SIZES:
                raise ValueError(f"无效类型 {dtype}")
            var = Var(name=f"@{addr:08X}", addr=addr, size=count * _SIZES[dtype], dtype=dtype, count=count)
            self._on_add_watch(var)
            self.man_edit.clear()
        except Exception as exc:  # noqa: BLE001
            QMessageBox.warning(self, "添加失败", str(exc))


class _HistoryTableModel(QAbstractTableModel):
    """Virtual zero-allocation table model over WatchItem samples (handles 1M+ rows at O(1))."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._item: WatchItem | None = None
        self._mode: str = "原始样本"
        self._t_fmt: str = "{:.6f}"
        self._rows: int = 0
        self._k0: int = 0
        self._t0: float = 0.0
        self._rate: float = 200.0

    def set_snapshot(
        self,
        item: WatchItem | None,
        mode: str,
        t_fmt: str,
        rows: int,
        k0: int,
        t0: float,
        rate: float,
    ) -> None:
        changed_shape = (
            self._item is not item
            or self._mode != mode
            or self._k0 != k0
            or rows < self._rows
        )
        if changed_shape:
            self.beginResetModel()
            self._item = item
            self._mode = mode
            self._t_fmt = t_fmt
            self._rows = rows
            self._k0 = k0
            self._t0 = t0
            self._rate = rate
            self.endResetModel()
            return
        self._t_fmt = t_fmt
        self._t0 = t0
        self._rate = rate
        if rows > self._rows:
            self.beginInsertRows(QModelIndex(), self._rows, rows - 1)
            self._rows = rows
            self.endInsertRows()

    def rowCount(self, parent: QModelIndex = QModelIndex()) -> int:  # noqa: N802
        return 0 if parent.isValid() else self._rows

    def columnCount(self, parent: QModelIndex = QModelIndex()) -> int:  # noqa: N802
        return 0 if parent.isValid() else 2

    def headerData(self, section: int, orientation: Qt.Orientation, role: int = Qt.DisplayRole):  # noqa: N802
        if role == Qt.DisplayRole and orientation == Qt.Horizontal:
            return "时间 (s)" if section == 0 else "数值"
        return None

    def data(self, index: QModelIndex, role: int = Qt.DisplayRole):
        if role != Qt.DisplayRole or not index.isValid() or self._item is None:
            return None
        r = index.row()
        c = index.column()
        ts = self._item.times_view()
        n_total = len(ts)
        if n_total == 0 or r < 0 or r >= self._rows:
            return None
        if self._mode == "原始样本":
            src_idx = min(n_total - 1, self._k0 + r)
            if c == 0:
                return self._t_fmt.format(float(ts[src_idx]))
            return format_values(self._item.row_values(src_idx), float_sig=10)
        k = self._k0 + r
        t = self._t0 + k / self._rate
        if c == 0:
            return self._t_fmt.format(t)
        src_idx = int(np.searchsorted(ts, t, side="right")) - 1
        src_idx = max(0, min(n_total - 1, src_idx))
        return format_values(self._item.row_values(src_idx), float_sig=10)


class HistoryDialog(QDialog):
    """Virtual live history table viewer + CSV export (O(1) memory even for 1M+ samples)."""

    def __init__(
        self,
        parent: QWidget,
        get_watch: Callable[[], list[WatchItem]],
        get_disp_hz: Callable[[], float],
        on_export_csv: Callable[[], None],
    ) -> None:
        super().__init__(parent)
        self.setWindowTitle("历史数据")
        self.resize(740, 510)
        self._get_watch = get_watch
        self._get_disp_hz = get_disp_hz

        lay = QVBoxLayout(self)
        lay.setContentsMargins(16, 14, 16, 14)
        lay.setSpacing(10)

        top = QHBoxLayout()
        top.addWidget(QLabel("变量"))
        self.var_cb = QComboBox()
        self.var_cb.setMinimumWidth(160)
        self.var_cb.currentTextChanged.connect(lambda _: self.refresh_table())
        top.addWidget(self.var_cb)

        self.mode_cb = QComboBox()
        self.mode_cb.addItems(["原始样本", "等间隔重采样"])
        self.mode_cb.currentTextChanged.connect(lambda _: self.refresh_table())
        top.addWidget(self.mode_cb)

        ref_b = QPushButton("刷新")
        ref_b.setAutoDefault(False)
        ref_b.clicked.connect(self.refresh_table)
        csv_b = QPushButton("导出 CSV")
        csv_b.setObjectName("primary")
        csv_b.setAutoDefault(False)
        csv_b.clicked.connect(on_export_csv)
        self.info_lbl = QLabel("")
        self.info_lbl.setObjectName("muted")
        top.addWidget(ref_b)
        top.addWidget(csv_b)
        top.addWidget(self.info_lbl, 1)
        lay.addLayout(top)

        self.model = _HistoryTableModel(self)
        self.table = QTableView(self)
        self.table.setModel(self.model)
        self.table.setColumnWidth(0, 145)
        self.table.horizontalHeader().setStretchLastSection(True)
        self.table.setEditTriggers(QTableView.NoEditTriggers)
        self.table.setAlternatingRowColors(True)
        lay.addWidget(self.table, 1)

        self._timer = QTimer(self)
        self._timer.timeout.connect(self.refresh_table)
        self._timer.start(400)
        self.refresh_vars()
        self.refresh_table()

    def refresh_vars(self) -> None:
        names = [w.var.name for w in self._get_watch() if not w.var.is_struct]
        cur = self.var_cb.currentText()
        self.var_cb.blockSignals(True)
        self.var_cb.clear()
        self.var_cb.addItems(names)
        if cur in names:
            self.var_cb.setCurrentText(cur)
        self.var_cb.blockSignals(False)

    def refresh_table(self) -> None:
        name = self.var_cb.currentText()
        item = next((w for w in self._get_watch() if w.var.name == name), None)
        ts = item.times_view() if item is not None else None
        if item is None or ts is None or len(ts) == 0:
            self.model.set_snapshot(None, "原始样本", "{:.6f}", 0, 0, 0.0, 200.0)
            self.info_lbl.setText("")
            return
        mode = self.mode_cb.currentText()
        n_total = len(ts)
        t0, t1 = float(ts[0]), float(ts[-1])
        span = max(0.0, t1 - t0)
        eff_hz, actual_hz = hist_rate(item, self._get_disp_hz())
        rate = actual_hz if actual_hz > 0 else eff_hz
        t_fmt = "{:.7f}" if rate > 1500.0 else "{:.6f}"

        if mode == "原始样本":
            self.model.set_snapshot(item, mode, t_fmt, n_total, 0, t0, rate)
            self.info_lbl.setText(f"{rate:.1f} Hz · {n_total} 点 · {span:.1f}s")
            return

        f = max(1.0, rate)
        n_res = int(span * f) + 1
        self.model.set_snapshot(item, mode, t_fmt, n_res, 0, t0, f)
        self.info_lbl.setText(f"{f:.1f} Hz · {n_res} 点 · {span:.1f}s")


class ThemeSwatchCard(QPushButton):
    """Compact rounded theme preset card with multi-dot palette swatch preview."""

    def __init__(self, theme_id: str, title: str, preset: dict, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.theme_id = theme_id
        self.title = title
        self.preset = preset
        self._selected = False
        self.setFixedHeight(48)
        self.setCursor(Qt.PointingHandCursor)
        self.setAutoDefault(False)
        self.setToolTip(title)

    def set_selected(self, sel: bool) -> None:
        if self._selected != sel:
            self._selected = sel
            self.update()

    def paintEvent(self, _event) -> None:  # noqa: N802
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing, True)
        w, h = float(self.width()), float(self.height())
        rect = QRectF(1.5, 1.5, w - 3.0, h - 3.0)

        bg = QColor(self.preset["plot_bg"])
        bg.setAlpha(232 if self._selected else 198)
        accent = QColor(self.preset["accent"])
        border = accent if self._selected else QColor(self.preset["border"])
        border_w = 2.0 if self._selected else 1.0

        p.setBrush(bg)
        p.setPen(QPen(border, border_w))
        p.drawRoundedRect(rect, 11.0, 11.0)

        # Palette swatch dots (container, accent, side_bg)
        dot_y = h * 0.5
        for idx, c_hex in enumerate((
            self.preset["primary_container"],
            self.preset["accent"],
            self.preset["side_bg"],
        )):
            cx = 15.0 + idx * 9.0
            dc = QColor(c_hex)
            p.setBrush(dc)
            p.setPen(QPen(bg, 1.4))
            p.drawEllipse(QPointF(cx, dot_y), 6.0, 6.0)

        # Label + active badge
        short_name = self.title.split(" · ")[0]
        sub_name = self.title.split(" · ")[-1] if " · " in self.title else ""
        fg = QColor(self.preset["fg"])
        muted = QColor(self.preset["muted"])

        p.setPen(fg)
        p.setFont(QFont(self.font().family(), 9, QFont.DemiBold))
        p.drawText(QRectF(42.0, 5.0, w - 62.0, h * 0.52), Qt.AlignLeft | Qt.AlignVCenter, short_name)
        if sub_name:
            p.setPen(accent if self._selected else muted)
            p.setFont(QFont(self.font().family(), 8))
            p.drawText(QRectF(42.0, h * 0.48, w - 62.0, h * 0.44), Qt.AlignLeft | Qt.AlignVCenter, sub_name)

        if self._selected:
            p.setBrush(accent)
            p.setPen(Qt.NoPen)
            p.drawEllipse(QPointF(w - 13.0, dot_y), 4.0, 4.0)


class SettingsDialog(QDialog):
    """Frosted-glass M3 Settings dialog with curated UI themes & capture preferences."""

    def __init__(self, parent: QWidget, cfg: dict, on_apply: Callable[[], None],
                 log_fn: Callable[[str, str], None]) -> None:
        super().__init__(parent)
        self.setWindowTitle("设置")
        self.setWindowFlags(Qt.Dialog | Qt.FramelessWindowHint)
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setObjectName("settingsCard")
        self.resize(620, 590)
        self.cfg = cfg
        self._on_apply = on_apply
        self._log = log_fn
        self._drag_offset = None

        cur_tid = str(cfg.get("theme_id") or cfg.get("theme") or "dark")
        if cur_tid not in THEME_PRESETS:
            cur_tid = "dark" if cfg.get("theme", "dark") == "dark" else "light"
        self._theme_id = cur_tid
        self._theme_cards: dict[str, ThemeSwatchCard] = {}

        lay = QVBoxLayout(self)
        lay.setContentsMargins(18, 14, 18, 16)
        lay.setSpacing(10)

        # Draggable frosted header bar
        self.hdr_bar = QWidget()
        self.hdr_bar.setStyleSheet("background: transparent;")
        hl = QHBoxLayout(self.hdr_bar)
        hl.setContentsMargins(2, 0, 0, 2)
        hl.setSpacing(8)
        title_lbl = QLabel("设置")
        title_lbl.setObjectName("section")
        sub_lbl = QLabel("主题 · 外观 · 采集")
        sub_lbl.setObjectName("muted")
        cls_top = QPushButton("✕")
        cls_top.setObjectName("ghost")
        cls_top.setFixedSize(26, 26)
        cls_top.setStyleSheet("padding: 0px; border-radius: 13px;")
        cls_top.setAutoDefault(False)
        cls_top.clicked.connect(self.close)
        hl.addWidget(title_lbl)
        hl.addWidget(sub_lbl)
        hl.addStretch(1)
        hl.addWidget(cls_top)
        lay.addWidget(self.hdr_bar)

        self.tabs = QTabWidget()

        # Tab 1: Themes, Appearance & Waveform (no manual color pickers)
        tab_ui = QWidget()
        tab_ui.setStyleSheet("background: transparent;")
        ui_lay = QVBoxLayout(tab_ui)
        ui_lay.setContentsMargins(14, 14, 14, 14)
        ui_lay.setSpacing(10)

        theme_hdr = QHBoxLayout()
        t_lbl = QLabel("配色主题")
        t_lbl.setStyleSheet("font-weight: 600;")
        t_hint = QLabel("UI 精选搭配")
        t_hint.setObjectName("muted")
        theme_hdr.addWidget(t_lbl)
        theme_hdr.addStretch(1)
        theme_hdr.addWidget(t_hint)
        ui_lay.addLayout(theme_hdr)

        grid = QGridLayout()
        grid.setHorizontalSpacing(8)
        grid.setVerticalSpacing(8)
        for idx, (tid, (tname, preset)) in enumerate(THEME_PRESETS.items()):
            card = ThemeSwatchCard(tid, tname, preset, self)
            card.set_selected(tid == self._theme_id)
            card.clicked.connect(lambda _=False, k=tid: self.select_theme(k, live=True))
            self._theme_cards[tid] = card
            grid.addWidget(card, idx // 3, idx % 3)
        ui_lay.addLayout(grid)

        f1 = QFormLayout()
        f1.setContentsMargins(0, 6, 0, 0)
        f1.setSpacing(9)

        self.fam_cb = QComboBox()
        self.fam_cb.setEditable(True)
        self.fam_cb.addItems(sorted(QFontDatabase.families()))
        self.fam_cb.setCurrentText(cfg["font_family"])
        self.fam_cb.currentTextChanged.connect(self._update_preview)
        f1.addRow("字体", self.fam_cb)

        self.preview_lbl = QLabel("Aa 123 中文 0x20000000")
        f1.addRow("", self.preview_lbl)
        self._update_preview()

        sz_row = QHBoxLayout()
        self.size_spin = QSpinBox()
        self.size_spin.setRange(8, 24)
        self.size_spin.setFixedWidth(92)
        self.size_spin.setValue(int(cfg["font_size"]))
        self.log_spin = QSpinBox()
        self.log_spin.setRange(8, 20)
        self.log_spin.setFixedWidth(92)
        self.log_spin.setValue(int(cfg["log_size"]))
        sz_row.addWidget(QLabel("界面"))
        sz_row.addWidget(self.size_spin)
        sz_row.addSpacing(8)
        sz_row.addWidget(QLabel("日志"))
        sz_row.addWidget(self.log_spin)
        sz_row.addStretch(1)
        f1.addRow("字号 (pt)", sz_row)

        wave_row = QHBoxLayout()
        self.wave_style_cb = QComboBox()
        self.wave_style_cb.addItems(["阶跃", "折线", "散点"])
        self.wave_style_cb.setCurrentText(str(cfg.get("wave_style", "阶跃")))
        self.line_w_spin = QDoubleSpinBox()
        self.line_w_spin.setRange(1.0, 4.0)
        self.line_w_spin.setSingleStep(0.2)
        self.line_w_spin.setSuffix(" px")
        self.line_w_spin.setFixedWidth(118)
        self.line_w_spin.setValue(float(cfg.get("wave_line_width", 1.8)))
        wave_row.addWidget(self.wave_style_cb, 1)
        wave_row.addWidget(QLabel("线宽"))
        wave_row.addWidget(self.line_w_spin)
        f1.addRow("默认波形", wave_row)

        self.anim_chk = QCheckBox("启用界面平滑动效")
        self.anim_chk.setChecked(bool(cfg.get("animations", True)))
        f1.addRow("", self.anim_chk)
        ui_lay.addLayout(f1)
        ui_lay.addStretch(1)

        # Tab 2: Capture & Storage
        tab_cap = QWidget()
        tab_cap.setStyleSheet("background: transparent;")
        f2 = QFormLayout(tab_cap)
        f2.setContentsMargins(16, 16, 16, 16)
        f2.setSpacing(10)

        self.swd_spin = QSpinBox()
        self.swd_spin.setRange(100, 50000)
        self.swd_spin.setSingleStep(500)
        self.swd_spin.setSuffix(" kHz")
        self.swd_spin.setMinimumWidth(140)
        self.swd_spin.setValue(int(cfg.get("default_speed_khz", 4000)))
        f2.addRow("默认 SWD 时钟", self.swd_spin)

        self.poll_spin, self.freq_spin, def_rate_row = _make_rate_spins(
            float(cfg.get("default_poll_ms", 4.0)), min_w=115
        )
        f2.addRow("默认采样周期", def_rate_row)

        self.hss_chk = QCheckBox("优先使用 J-Link HSS 硬件高速采样 (支持探针自动开启)")
        self.hss_chk.setChecked(bool(cfg.get("jlink_hss", True)))
        f2.addRow("", self.hss_chk)

        self.whz_spin = QSpinBox()
        self.whz_spin.setRange(1, 1000)
        self.whz_spin.setSingleStep(10)
        self.whz_spin.setSuffix(" Hz")
        self.whz_spin.setMinimumWidth(140)
        self.whz_spin.setValue(int(cfg.get("default_wave_hz", 200)))
        f2.addRow("波形刷新上限", self.whz_spin)

        self.hist_spin = QSpinBox()
        self.hist_spin.setRange(10, 600)
        self.hist_spin.setSuffix(" s")
        self.hist_spin.setMinimumWidth(140)
        self.hist_spin.setValue(int(cfg.get("hist_seconds", 80)))
        f2.addRow("精确缓存时长", self.hist_spin)

        self.archive_chk = QCheckBox("开启归档压缩 (长时采集降内存)")
        self.archive_chk.setChecked(bool(cfg.get("archive", False)))
        f2.addRow("", self.archive_chk)

        self.csv_mode_cb = QComboBox()
        self.csv_mode_cb.addItem("原始无损 (真实时间戳)", "raw")
        self.csv_mode_cb.addItem("等间隔重采样 (Ozone)", "resample")
        idx_cm = self.csv_mode_cb.findData(str(cfg.get("csv_mode", "raw")))
        self.csv_mode_cb.setCurrentIndex(max(0, idx_cm))
        self.csv_mode_cb.setMinimumWidth(180)
        f2.addRow("CSV 导出模式", self.csv_mode_cb)

        self.csv_prec_spin = QSpinBox()
        self.csv_prec_spin.setRange(1, 15)
        self.csv_prec_spin.setSuffix(" 位")
        self.csv_prec_spin.setMinimumWidth(140)
        self.csv_prec_spin.setValue(int(cfg.get("csv_precision", 9)))
        f2.addRow("CSV 小数精度", self.csv_prec_spin)

        self.tabs.addTab(tab_ui, "主题与外观")
        self.tabs.addTab(tab_cap, "采集与存储")
        self.tabs.currentChanged.connect(lambda _: self.update())
        lay.addWidget(self.tabs, 1)

        btns = QHBoxLayout()
        rst_b = QPushButton("恢复默认")
        rst_b.setObjectName("ghost")
        rst_b.setAutoDefault(False)
        rst_b.clicked.connect(self._reset)
        cls_b = QPushButton("关闭")
        cls_b.setObjectName("ghost")
        cls_b.setAutoDefault(False)
        cls_b.clicked.connect(self.close)
        app_b = QPushButton("应用")
        app_b.setObjectName("primary")
        app_b.setAutoDefault(False)
        app_b.clicked.connect(self._apply)
        btns.addWidget(rst_b)
        btns.addStretch(1)
        btns.addWidget(cls_b)
        btns.addWidget(app_b)
        lay.addLayout(btns)
        self.sync_theme()

    def paintEvent(self, _event) -> None:  # noqa: N802
        p = QPainter(self)
        paint_frosted_glass(
            self,
            p,
            backdrop=self.parentWidget(),
            cfg=self.cfg,
            radius=18.0,
            round_right=True,
            use_cache=True,
        )

    def moveEvent(self, event) -> None:  # noqa: N802
        super().moveEvent(event)
        self.update()

    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        self.sync_theme()
        QTimer.singleShot(25, self.update)

    def mousePressEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.LeftButton and event.position().y() <= 46:
            self._drag_offset = event.globalPosition().toPoint() - self.frameGeometry().topLeft()
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event) -> None:  # noqa: N802
        if self._drag_offset is not None:
            self.move(event.globalPosition().toPoint() - self._drag_offset)
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # noqa: N802
        self._drag_offset = None
        super().mouseReleaseEvent(event)

    def sync_theme(self) -> None:
        is_dark = self.cfg.get("theme", "dark") == "dark"
        pane_bg = hex_to_rgba(self.cfg.get("side_bg", "#191E2B" if is_dark else "#D5DBE8"), 72 if is_dark else 96)
        bd = hex_to_rgba(self.cfg.get("border", "#3E4761"), 110)
        self.tabs.setStyleSheet(
            f"QTabWidget::pane {{ background-color: {pane_bg}; border: 1px solid {bd}; "
            f"border-radius: 14px; top: -1px; }}"
        )
        cur_tid = str(self.cfg.get("theme_id") or ("dark" if is_dark else "light"))
        if cur_tid in self._theme_cards:
            self._theme_id = cur_tid
            for tid, card in self._theme_cards.items():
                card.set_selected(tid == cur_tid)
        self.update()

    def select_theme(self, theme_id: str, live: bool = True) -> None:
        """Select a preset theme card; apply immediately when live=True."""
        if theme_id not in THEME_PRESETS:
            return
        self._theme_id = theme_id
        for tid, card in self._theme_cards.items():
            card.set_selected(tid == theme_id)
        if live:
            preset = THEME_PRESETS[theme_id][1]
            for k, v in preset.items():
                self.cfg[k] = v
            self._on_apply()
            save_config(self.cfg)
            self.sync_theme()

    def _update_preview(self) -> None:
        self.preview_lbl.setFont(QFont(self.fam_cb.currentText(), 10))

    def _apply(self) -> None:
        preset = THEME_PRESETS.get(self._theme_id, ("", DARK_THEME))[1]
        for k, v in preset.items():
            self.cfg[k] = v
        self.cfg["font_family"] = self.fam_cb.currentText()
        self.cfg["font_size"] = self.size_spin.value()
        self.cfg["log_size"] = self.log_spin.value()
        self.cfg["wave_style"] = self.wave_style_cb.currentText()
        self.cfg["wave_line_width"] = float(self.line_w_spin.value())
        self.cfg["animations"] = self.anim_chk.isChecked()
        self.cfg["default_speed_khz"] = self.swd_spin.value()
        self.cfg["default_poll_ms"] = float(self.poll_spin.value())
        self.cfg["jlink_hss"] = self.hss_chk.isChecked()
        self.cfg["default_wave_hz"] = self.whz_spin.value()
        self.cfg["hist_seconds"] = float(self.hist_spin.value())
        self.cfg["archive"] = self.archive_chk.isChecked()
        self.cfg["csv_mode"] = str(self.csv_mode_cb.currentData() or "raw")
        self.cfg["csv_precision"] = self.csv_prec_spin.value()
        self._on_apply()
        self.sync_theme()
        save_config(self.cfg)
        self._log("配置已应用", "ok")

    def _reset(self) -> None:
        self._theme_id = "dark"
        self.fam_cb.setCurrentText("Noto Sans CJK SC")
        self.size_spin.setValue(10)
        self.log_spin.setValue(9)
        self.wave_style_cb.setCurrentText("阶跃")
        self.line_w_spin.setValue(1.8)
        self.anim_chk.setChecked(True)
        self.swd_spin.setValue(4000)
        self.poll_spin.setValue(4.0)
        self.hss_chk.setChecked(True)
        self.whz_spin.setValue(200)
        self.hist_spin.setValue(80)
        self.archive_chk.setChecked(False)
        self.csv_mode_cb.setCurrentIndex(0)
        self.csv_prec_spin.setValue(9)
        self._apply()
