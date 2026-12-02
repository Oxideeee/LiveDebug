"""Integration tests for PySide6 Material Design 3 HUD main window and core logic."""

from __future__ import annotations

import os
import struct
import sys
import tempfile
import time
import unittest

from PySide6.QtCore import QPoint, Qt
from PySide6.QtGui import QColor, QPalette
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QFileDialog, QFrame

from live_debug.backend import Var
from live_debug.core import DARK_THEME, LIGHT_THEME, MODE_Q1, THEME_PRESETS, resolve_var, sample_at
from live_debug.elfsyms import TypeNode
from live_debug.qt_app import LiveDebugMainWindow
from live_debug.qt_dialogs import SettingsDialog, TargetPopover
from live_debug.qt_theme import FrostedMenu, frosted_gradient_css, make_themed_menu


def _ensure_app() -> QApplication:
    app = QApplication.instance()
    if app is None:
        app = QApplication(sys.argv[:1])
    return app


class TestQtAppIntegration(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._tmp_cfg = tempfile.TemporaryDirectory()
        cls._old_xdg = os.environ.get("XDG_CONFIG_HOME")
        os.environ["XDG_CONFIG_HOME"] = cls._tmp_cfg.name
        cls.qapp = _ensure_app()

    @classmethod
    def tearDownClass(cls) -> None:
        if cls._old_xdg is None:
            os.environ.pop("XDG_CONFIG_HOME", None)
        else:
            os.environ["XDG_CONFIG_HOME"] = cls._old_xdg
        cls._tmp_cfg.cleanup()

    def test_mock_connect_watch_hud_wave_and_pose(self) -> None:
        win = LiveDebugMainWindow(theme_override="dark")
        win.cfg["animations"] = False  # deterministic synchronous transitions in unit test
        win.show()
        self.qapp.processEvents()

        # Connect in Mock mode
        win.mock_mode = True
        win._toggle_connect("attach")
        self.assertIsNotNone(win.backend)
        self.assertTrue(win.backend.connected)

        # Add watches (vector, scalar, struct, plus a 3-level nested struct)
        for name in ("imu_quat", "euler_xyz", "counter", "demo_pid"):
            var = resolve_var(name, win.symbols)
            self.assertIsNotNone(var)
            win._add_watch(var)

        f32 = TypeNode("base", "float", 4, dtype="f32")
        inner = TypeNode("struct", "inner", 8, members=[("kp", 0, f32), ("ki", 4, f32)])
        outer = TypeNode("struct", "outer", 8, members=[("sub", 0, inner)])
        nested_var = Var("nested_ctrl", 0x2000_0400, 8, "u8", 8, is_struct=True, layout=outer)
        win._add_watch(nested_var)

        # Expand level 1: demo_pid -> demo_pid.out (array), then level 2: demo_pid.out[0]
        pid_var = resolve_var("demo_pid", win.symbols)
        pid_row = win.hud._root_rows["demo_pid"]
        win.hud._toggle_expand(pid_var, pid_row)
        self.assertTrue(pid_row._expanded)
        self.assertIn("demo_pid.out", win.hud._all_child_by_name)
        out_row = win.hud._all_child_by_name["demo_pid.out"]
        win.hud._toggle_expand(out_row.var, out_row)
        self.assertTrue(out_row._expanded)
        self.assertIn("demo_pid.out[0]", win.hud._all_child_by_name)

        # Expand 3-level nested struct: nested_ctrl -> nested_ctrl.sub -> nested_ctrl.sub.kp
        n_row = win.hud._root_rows["nested_ctrl"]
        win.hud._toggle_expand(nested_var, n_row)
        sub_row = win.hud._all_child_by_name["nested_ctrl.sub"]
        win.hud._toggle_expand(sub_row.var, sub_row)
        self.assertIn("nested_ctrl.sub.kp", win.hud._all_child_by_name)

        # Collapse root should recursively clean up all descendants
        win.hud._toggle_expand(nested_var, n_row)
        self.assertNotIn("nested_ctrl.sub", win.hud._all_child_by_name)
        self.assertNotIn("nested_ctrl.sub.kp", win.hud._all_child_by_name)

        # HUD title must strictly stay "变量" without numeric suffix
        self.assertEqual(win.hud.title_lbl.text(), "变量")

        # Sub-unit observation inside struct/array creates an is_sub WatchItem without top-level card
        sub_out0 = win.hud._all_child_by_name["demo_pid.out[0]"]
        sub_out0.obs_btn.click()
        sub_item = next((w for w in win.watch if w.var.name == "demo_pid.out[0]"), None)
        self.assertIsNotNone(sub_item)
        self.assertTrue(sub_item.is_sub)
        self.assertNotIn("demo_pid.out[0]", win.hud._root_rows)

        # Start polling briefly and verify samples flow to both root and observed sub-units
        win._start_polling()
        t0 = time.monotonic()
        while time.monotonic() - t0 < 0.25:
            self.qapp.processEvents()
            time.sleep(0.01)
        win._stop_polling()
        self.qapp.processEvents()
        self.assertGreater(len(sub_item.history), 1)
        self.assertIsNotNone(sample_at(sub_item, sub_item.history[-1][0], "阶跃"))
        self.assertNotEqual(sub_out0.val_lbl.text(), "-")

        # Hover cursor intersection & middle-click pinned time marker (add / toggle-off / reset)
        win.wave_view.fit_chk.setChecked(True)
        win.wave_view.canvas._hover_x = win.wave_view.canvas.width() * 0.65
        win.wave_view.canvas.repaint()
        cw = win.wave_view.canvas
        m_pos = QPoint(int(cw.width() * 0.55), int(cw.height() * 0.5))
        QTest.mouseClick(cw, Qt.MiddleButton, Qt.NoModifier, m_pos)
        self.assertEqual(len(cw._markers), 1)
        cw.repaint()
        QTest.mouseClick(cw, Qt.MiddleButton, Qt.NoModifier, m_pos)
        self.assertEqual(len(cw._markers), 0)
        QTest.mouseClick(cw, Qt.MiddleButton, Qt.NoModifier, m_pos)
        self.assertEqual(len(cw._markers), 1)
        cw.reset_view()
        self.assertEqual(len(cw._markers), 0)
        win.wave_view.fit_chk.setChecked(False)

        # HUD variable capsule drag reposition (and double-click reset) + root row reorder
        g0 = win.hud.mapToGlobal(QPoint(18, 12))
        win.hud._begin_capsule_drag(g0)
        win.hud._step_capsule_drag(g0 + QPoint(180, 120))
        win.hud._end_capsule_drag()
        self.assertGreater(win.hud.x(), 100)
        self.assertGreater(win.hud.y(), 80)
        self.assertEqual(win.cfg["hud_x"], win.hud.x())
        self.assertEqual(win.cfg["hud_y"], win.hud.y())
        win.hud._custom_pos = None
        win.cfg["hud_x"] = -1
        win.cfg["hud_y"] = -1
        win.hud.reposition()
        self.assertEqual((win.hud.x(), win.hud.y()), (12, 10))

        roots_before = [r.var.name for r in win.hud._ordered_root_rows()]
        if len(roots_before) >= 2:
            last_row = win.hud._root_rows[roots_before[-1]]
            first_row = win.hud._root_rows[roots_before[0]]
            start_g = last_row.mapToGlobal(QPoint(20, 12))
            dest_g = first_row.mapToGlobal(QPoint(20, 2))
            win.hud._handle_row_drag("start", last_row.var.name, dest_g, start_g)
            win.hud._handle_row_drag("move", last_row.var.name, dest_g, start_g)
            win.hud._handle_row_drag("end", last_row.var.name, dest_g, start_g)
            roots_after = [r.var.name for r in win.hud._ordered_root_rows()]
            self.assertEqual(roots_after[0], roots_before[-1])

        # Toggling obs_btn off removes is_sub item cleanly
        sub_out0.obs_btn.click()
        self.assertIsNone(next((w for w in win.watch if w.var.name == "demo_pid.out[0]"), None))

        # Re-observe sub-unit then remove parent root struct -> cascades sub-unit removal
        sub_out0.obs_btn.click()
        self.assertIsNotNone(next((w for w in win.watch if w.var.name == "demo_pid.out[0]"), None))
        win._remove_watch("demo_pid")
        self.assertIsNone(next((w for w in win.watch if w.var.name == "demo_pid.out[0]"), None))

        counter_item = next(w for w in win.watch if w.var.name == "counter")
        self.assertGreater(len(counter_item.history), 2)

        # Inline write
        win._write_var_value(counter_item.var, "42")
        self.assertIsNotNone(win._latest_var("counter"))

        # Test all 3 waveform styles (阶跃 / 折线 / 散点)
        for style in ("阶跃", "折线", "散点"):
            win.wave_view.style_combo.setCurrentText(style)
            win.wave_view.canvas.repaint()

        # Bind 3D pose variable and test animated stage transitions without QGraphicsOpacityEffect blackouts
        self.assertIsNone(win.stack.graphicsEffect())
        quat_var = resolve_var("imu_quat", win.symbols)
        win._bind_pose_var("q_single", quat_var)
        self.assertEqual(win.pose_view.mode_cb.currentText(), MODE_Q1)
        win.cfg["animations"] = True
        win._switch_stage(1, animate=True)
        t_anim = time.monotonic()
        while time.monotonic() - t_anim < 0.22:
            self.qapp.processEvents()
            time.sleep(0.01)
        self.assertFalse(win._fade_veil.isVisible())
        self.assertIsNotNone(win.pose_view.pose_R)
        win.cfg["animations"] = False

        # Camera follow selector + orientation follow checkbox across multiple objects
        self.assertEqual(win.pose_view.follow_cb.count(), 2)
        self.assertFalse(win.pose_view.follow_rot_chk.isEnabled())
        win.pose_view._obj_add()
        self.assertEqual(win.pose_view.follow_cb.count(), 3)
        win.pose_view.follow_cb.setCurrentIndex(2)  # Follow 物体 2
        self.assertEqual(win.pose_view.follow_idx, 1)
        self.assertTrue(win.pose_view.follow_rot_chk.isEnabled())
        win.pose_view.follow_rot_chk.setChecked(True)
        self.assertTrue(win.pose_view.follow_rot)
        win.pose_view.canvas.repaint()
        win.pose_view.follow_rot_chk.setChecked(False)
        win.pose_view._obj_del()  # Deleting 物体 2 resets follow_idx to -1
        self.assertEqual(win.pose_view.follow_idx, -1)
        self.assertFalse(win.pose_view.follow_rot_chk.isEnabled())

        # Clicking QComboBox (both follow_cb & style_combo) opens blurred frosted popup without stuck grab
        for cb in (win.wave_view.style_combo, win.pose_view.follow_cb):
            cont = cb.view().parentWidget()
            QTest.mouseClick(cb, Qt.LeftButton)
            self.qapp.processEvents()
            self.assertEqual(cont.objectName(), "comboPopupFrame")
            self.assertTrue(cont.testAttribute(Qt.WA_TranslucentBackground))
            self.assertTrue(cont.property("_glass_filter_installed"))
            self.assertEqual(cb.view().frameShape(), QFrame.NoFrame)
            self.assertTrue(cont.isVisible())
            pix_c = cont.grab().toImage()
            self.assertEqual(pix_c.pixelColor(0, 0).alpha(), 0)
            self.assertGreater(pix_c.pixelColor(cont.width() // 2, cont.height() - 8).alpha(), 130)
            cb.hidePopup()
            self.qapp.processEvents()
            self.assertFalse(cont.isVisible())
            self.assertIsNone(self.qapp.activePopupWidget())

        # 3D sphere solid + wireframe + docked pose drawer handle (zero overlap)
        win.pose_view._toggle_drawer()
        self.qapp.processEvents()
        if win.pose_view.drawer.width() > 0:
            self.assertLessEqual(
                win.pose_view.toggle_btn.x() + win.pose_view.toggle_btn.width(),
                win.pose_view.drawer.x() + 2,
            )
        # Pause button uses crisp two-bars vector icon instead of emoji
        self.assertEqual(win.pause_btn.text(), "暂停")
        self.assertFalse(win.pause_btn.icon().isNull())

        for fill_mode in ("实心", "边框"):
            win.pose_view.model_cb.setCurrentText("球")
            win.pose_view.fill_cb.setCurrentText(fill_mode)
            for az, el in ((-90.0, 0.0), (90.0, 0.0), (180.0, 0.0), (0.0, 0.0), (0.0, 89.0), (0.0, -89.0)):
                win.pose_view.canvas.az = az
                win.pose_view.canvas.el = el
                win.pose_view.canvas.repaint()

        # STL imported model rendering (solid + wireframe, GPU FBO / software fallback)
        stl_fd, stl_path = tempfile.mkstemp(suffix=".stl")
        os.close(stl_fd)
        try:
            with open(stl_path, "wb") as fp:
                fp.write(b"\0" * 80 + struct.pack("<I", 2))
                for pts in (
                    (0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                    (0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
                ):
                    fp.write(struct.pack("<12fH", 0.0, 0.0, 1.0, *pts, 0))
            win.pose_view.file_path = stl_path
            win.pose_view.model_cb.setCurrentText("文件")
            for fill_mode in ("实心", "边框"):
                win.pose_view.fill_cb.setCurrentText(fill_mode)
                win.pose_view.canvas.repaint()
                self.assertIsNotNone(win.pose_view.canvas._frame_pix)
        finally:
            if os.path.exists(stl_path):
                os.remove(stl_path)

        win.pose_view._toggle_drawer()
        self.qapp.processEvents()

        # Pausing in 3D Pose freezes non-watched backend reads, trails & supports Space shortcut
        win.pose_view.bind_variable("pos_x", "pos_x")
        QTest.mouseClick(win.btn_tab_pose, Qt.LeftButton)
        self.qapp.processEvents()
        win._start_polling()
        for _ in range(12):
            self.qapp.processEvents()
            time.sleep(0.01)
        pos_before = win.pose_view.pose_pos.copy()
        trails_before = len(win.pose_view.obj_trails.get(0, ()))
        self.assertEqual(win.pose_view.px_cb.currentText(), "pos_x")
        # Pressing Space on focus widget (without extra canvas click) must pause cleanly
        QTest.keyClick(win.focusWidget() or win.pose_view.canvas, Qt.Key_Space)
        self.qapp.processEvents()
        self.assertTrue(win._paused)
        self.assertTrue(win.pose_view._paused)
        # Mutate backend memory while paused (simulating live MCU firmware running)
        px_sym = resolve_var("pos_x", win.symbols)
        from live_debug.backend import pack_value
        win.backend.write(px_sym.addr, pack_value(px_sym, [9.876]))
        win.pose_view.canvas.az += 15.0
        win.pose_view.canvas.repaint()
        self.assertAlmostEqual(float(win.pose_view.pose_pos[0]), float(pos_before[0]), places=5)
        self.assertEqual(len(win.pose_view.obj_trails.get(0, ())), trails_before)
        QTest.mouseClick(win.pause_btn, Qt.LeftButton)
        self.qapp.processEvents()
        self.assertFalse(win._paused)
        self.assertFalse(win.pose_view._paused)
        win._stop_polling()
        # With polling stopped (and _paused=False), writing backend is immediately read live
        win.backend.write(px_sym.addr, pack_value(px_sym, [9.876]))
        win.pose_view.canvas.repaint()
        self.assertAlmostEqual(float(win.pose_view.pose_pos[0]), 9.876, places=2)

        # Frosted gradient uses theme tint -> clear transparency (not opaque gray #2B303A/#CBD0DA)
        self.assertNotIn("43, 48, 58", frosted_gradient_css(DARK_THEME))
        self.assertNotIn("203, 208, 218", frosted_gradient_css(LIGHT_THEME))

        # Context menu uses FrostedMenu with rounded ARGB frosted blur (not opaque black box)
        dmenu = make_themed_menu(win, DARK_THEME)
        self.assertIsInstance(dmenu, FrostedMenu)
        self.assertEqual(dmenu.objectName(), "frostedMenu")
        self.assertTrue(dmenu.testAttribute(Qt.WA_TranslucentBackground))
        self.assertGreater(dmenu.palette().color(QPalette.Window).lightness(), 15)
        lmenu = make_themed_menu(win, LIGHT_THEME)
        self.assertGreater(lmenu.palette().color(QPalette.Window).lightness(), 180)
        self.assertLess(QColor(LIGHT_THEME["win_bg"]).lightness(), 240)

        # Toggle HUD collapse, log drawer, symbol palette, history, settings
        win.hud.toggle_collapse()
        self.assertTrue(win.hud._collapsed)
        win.hud.toggle_collapse()
        self.assertFalse(win.hud._collapsed)

        win._toggle_log_drawer()
        self.assertTrue(win._log_visible)
        win._toggle_log_drawer()
        self.assertFalse(win._log_visible)

        win._open_symbol_palette()
        self.assertIsNotNone(win._palette_dlg)
        win._palette_dlg.search_edit.setText("demo_pid")
        self.qapp.processEvents()
        self.assertEqual(win._palette_dlg.tree.topLevelItemCount(), 1)
        win._palette_dlg.close()

        win._open_history()
        self.assertIsNotNone(win._hist_dlg)
        win._hist_dlg.close()

        sdlg = SettingsDialog(win, win.cfg, win._apply_cfg, win._log)
        self.assertTrue(bool(sdlg.windowFlags() & Qt.FramelessWindowHint))
        self.assertTrue(sdlg.testAttribute(Qt.WA_TranslucentBackground))
        self.assertFalse(hasattr(sdlg, "_color_btns"))
        self.assertGreaterEqual(len(THEME_PRESETS), 12)
        self.assertEqual(len(sdlg._theme_cards), len(THEME_PRESETS))
        sdlg.select_theme("cyber", live=True)
        self.assertEqual(win.cfg["theme_id"], "cyber")
        self.assertEqual(win.cfg["accent"], "#66FCF1")
        sdlg.select_theme("paper", live=True)
        self.assertEqual(win.cfg["theme_id"], "paper")
        self.assertEqual(win.cfg["theme"], "light")
        sdlg.line_w_spin.setValue(2.4)
        sdlg._apply()
        self.assertAlmostEqual(win.cfg["wave_line_width"], 2.4)
        sdlg.repaint()
        sdlg._reset()
        self.assertEqual(win.cfg["theme_id"], "dark")
        sdlg.close()

        # Dark mode palette check for non-native QFileDialog (must NOT be white #ffffff)
        win.cfg.update(DARK_THEME)
        win._apply_cfg()
        fd = QFileDialog(win)
        fd.setOption(QFileDialog.DontUseNativeDialog, True)
        base_col = fd.palette().color(QPalette.Base)
        self.assertLess(base_col.lightness(), 80)
        fd.close()

        win.cfg.update(LIGHT_THEME)
        win._apply_cfg()
        win.cfg.update(DARK_THEME)
        win._apply_cfg()

        dlg = TargetPopover(
            win,
            get_state=lambda: {
                "elf": win.elf_path, "device": win.device_name,
                "speed": win.speed_khz, "poll_ms": win.poll_ms, "mock": win.mock_mode,
            },
            on_apply=win._apply_target_state,
            last_dir=win._last_dir,
            remember_dir=win._remember_dir,
        )
        self.assertEqual(dlg.windowType(), Qt.Dialog)
        dlg.elf_edit.setText("/tmp/demo_fw.elf")
        dlg.mock_chk.setChecked(False)
        dlg._finish()
        self.assertEqual(win.elf_path, "/tmp/demo_fw.elf")
        self.assertIn("demo_fw.elf", win.target_btn.text())

        # #6 Multi-subplot routing & single-channel normalization integration in MainWindow + HUD
        win._set_watch_subplot("counter", 2)
        c_item = next(w for w in win.watch if w.var.name == "counter")
        self.assertEqual(c_item.subplot_idx, 2)
        self.assertEqual(win.wave_view.canvas.subplot_count, 3)
        self.assertEqual(win.wave_view.subplot_combo.currentIndex(), 2)
        c_row = win.hud._root_rows["counter"]
        self.assertTrue(c_row.tag_lbl.isVisible())
        self.assertIn("图3", c_row.tag_lbl.text())

        win._toggle_watch_norm("counter")
        self.assertTrue(c_item.normalized)
        self.assertIn("归", c_row.tag_lbl.text())

        win.wave_view.norm_chk.setChecked(True)
        self.assertTrue(win.wave_view.canvas.force_normalize)
        self.assertTrue(win.cfg["wave_normalize"])
        win.wave_view.subplot_combo.setCurrentIndex(3)
        self.assertEqual(win.wave_view.canvas.subplot_count, 4)
        self.assertEqual(win.cfg["wave_subplots"], 4)
        win.wave_view.rem_subplot_btn.click()
        self.assertEqual(win.wave_view.canvas.subplot_count, 3)
        win.wave_view.add_subplot_btn.click()
        self.assertEqual(win.wave_view.canvas.subplot_count, 4)

        # Empty-sample canvas must immediately split into 2 grid panes when adding a subplot
        win._clear_plots()
        win.wave_view.set_subplot_count(1)
        win.wave_view.add_subplot_btn.click()
        win.wave_view.canvas.grab()
        self.assertEqual(len(win.wave_view.canvas._panes), 2)

        win.close()

    def test_pose_batched_mesh_occlusion_and_cleanup(self) -> None:
        from pathlib import Path
        from live_debug.qt_pose import PoseView, default_pose_obj

        def _write_unit_cube_stl(path: Path) -> None:
            pts = [
                (-0.5, -0.5, -0.5), (0.5, -0.5, -0.5), (0.5, 0.5, -0.5), (-0.5, 0.5, -0.5),
                (-0.5, -0.5, 0.5), (0.5, -0.5, 0.5), (0.5, 0.5, 0.5), (-0.5, 0.5, 0.5),
            ]
            faces = [
                (0, 2, 1), (0, 3, 2),  # -Z
                (4, 5, 6), (4, 6, 7),  # +Z
                (0, 1, 5), (0, 5, 4),  # -Y
                (2, 3, 7), (2, 7, 6),  # +Y
                (0, 4, 7), (0, 7, 3),  # -X
                (1, 2, 6), (1, 6, 5),  # +X
            ]
            buf = bytearray(80 + 4 + len(faces) * 50)
            struct.pack_into("<I", buf, 80, len(faces))
            off = 84
            for i0, i1, i2 in faces:
                v0, v1, v2 = pts[i0], pts[i1], pts[i2]
                struct.pack_into("<12fH", buf, off, 0.0, 0.0, 0.0, *v0, *v1, *v2, 0)
                off += 50
            path.write_bytes(buf)

        with tempfile.TemporaryDirectory() as td:
            stl_path = Path(td) / "cube.stl"
            _write_unit_cube_stl(stl_path)
            cfg = dict(DARK_THEME)
            o_back = default_pose_obj()
            o_back.update({"model": "文件", "file": str(stl_path), "max_tris": "8000", "color": "#ff2020", "size": "0.8"})
            o_front = default_pose_obj()
            o_front.update({"model": "文件", "file": str(stl_path), "max_tris": "8000", "color": "#2060ff", "size": "0.8"})

            pos_map = {
                "bx": [0.0], "by": [0.5], "bz": [0.0],
                "fx": [0.0], "fy": [-0.5], "fz": [0.0],
                "idq": [1.0, 0.0, 0.0, 0.0],
            }
            o_back.update({"q": "idq", "px": "bx", "py": "by", "pz": "bz"})
            o_front.update({"q": "idq", "px": "fx", "py": "fy", "pz": "fz"})

            pv = PoseView(
                get_symbol_names=lambda: list(pos_map),
                get_latest_var=pos_map.get,
                get_cfg=lambda: cfg,
                remember_dir=lambda _p, _k="model": None,
                last_dir=lambda _k="model": "",
                log_fn=lambda _m, _l="info": None,
            )
            try:
                pv.resize(480, 360)
                pv.pose_objs = [o_back, o_front]
                pv.pose_sel = 0
                pv._refresh_obj_cb()
                pv._obj_load(0)
                pv.canvas.az = 0.0
                pv.canvas.el = 0.0
                img = pv.canvas.grab().toImage()
                dpr = float(img.devicePixelRatioF()) or 1.0
                cx_px, cy_px = img.width() // 2, img.height() // 2
                # Slightly offset from center axis origin so body-axis lines do not dominate sample
                off = int(round(18 * dpr))
                sample_c = img.pixelColor(cx_px - off, cy_px - off)
                self.assertGreater(
                    sample_c.blue(),
                    sample_c.red() + 40,
                    f"closer blue mesh should occlude farther red mesh, got {sample_c.name()}",
                )
            finally:
                pv.cleanup()
                pv.close()

    def test_pose_large_mesh_async_load_and_disk_cache(self) -> None:
        from pathlib import Path
        from PySide6.QtTest import QTest
        from live_debug.qt_pose import PoseView

        # Write a binary STL > 512 KB (>10,500 tris) to trigger non-blocking spawned worker + .npz cache
        n_tris = 10_500
        buf = bytearray(80 + 4 + n_tris * 50)
        struct.pack_into("<I", buf, 80, n_tris)
        off = 84
        for i in range(n_tris):
            dx = (i % 100) * 0.01
            dy = (i // 100) * 0.01
            struct.pack_into(
                "<12fH", buf, off,
                0.0, 0.0, 1.0,
                dx, dy, 0.0,
                dx + 0.008, dy, 0.0,
                dx, dy + 0.008, 0.0,
                0,
            )
            off += 50

        with tempfile.TemporaryDirectory() as td:
            stl_path = Path(td) / "big_grid.stl"
            stl_path.write_bytes(buf)
            self.assertGreater(stl_path.stat().st_size, 512_000)

            cfg = dict(DARK_THEME)
            pv1 = PoseView(
                get_symbol_names=lambda: [],
                get_latest_var=lambda _n: None,
                get_cfg=lambda: cfg,
                remember_dir=lambda _p, _k="model": None,
                last_dir=lambda _k="model": "",
                log_fn=lambda _m, _l="info": None,
            )
            try:
                t0 = time.perf_counter()
                res0 = pv1.mesh_for(str(stl_path), max_tris=2000)
                dt_ms = (time.perf_counter() - t0) * 1000.0
                self.assertIsNone(res0)
                self.assertLess(dt_ms, 200.0)
                self.assertEqual(len(pv1._mesh_pending), 1)

                t_wait = time.perf_counter()
                while pv1._mesh_pending and (time.perf_counter() - t_wait) < 15.0:
                    QTest.qWait(30)
                self.assertEqual(len(pv1._mesh_pending), 0)
                loaded = pv1.mesh_for(str(stl_path), max_tris=2000)
                self.assertIsNotNone(loaded)
                self.assertLessEqual(len(loaded[1]), 2000 * 1.3)
            finally:
                pv1.cleanup()
                pv1.close()

            # Fresh PoseView must hit persisted .npz disk cache synchronously
            pv2 = PoseView(
                get_symbol_names=lambda: [],
                get_latest_var=lambda _n: None,
                get_cfg=lambda: cfg,
                remember_dir=lambda _p, _k="model": None,
                last_dir=lambda _k="model": "",
                log_fn=lambda _m, _l="info": None,
            )
            try:
                cached = pv2.mesh_for(str(stl_path), max_tris=2000)
                self.assertIsNotNone(cached)
                self.assertEqual(len(pv2._mesh_pending), 0)
            finally:
                pv2.cleanup()
                pv2.close()


if __name__ == "__main__":
    unittest.main()
