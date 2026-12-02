"""Tests for #4 (NumPy storage & decimation) and #5 (precision & lossless CSV export)."""

from __future__ import annotations

import csv
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path

import numpy as np
from PySide6.QtWidgets import QApplication

from live_debug.backend import Var
from live_debug.core import (
    WatchItem,
    _fmt_probe_val,
    _fmt_y,
    decimate_watch_item,
    export_watch_csv,
    hist_rate,
    sample_at,
)
from live_debug.qt_dialogs import HistoryDialog


def _ensure_app() -> QApplication:
    app = QApplication.instance()
    if app is None:
        app = QApplication(sys.argv[:1])
    return app


class TestWaveAndHistoryPrecision(unittest.TestCase):
    def test_u64_exact_and_raw_csv_export(self) -> None:
        v_u64 = Var("big_ts", 0x2000_0000, 8, "u64", 1)
        v_f32 = Var("val_f", 0x2000_0008, 4, "f32", 1)
        w1 = WatchItem(v_u64)
        w2 = WatchItem(v_f32)

        big1 = (1 << 60) + 1234567
        big2 = (1 << 60) + 1234568  # differs only in lowest bit (beyond float64 53-bit precision)
        # Non-uniform sub-ms timestamps (e.g. 2 kHz -> 0.5 ms apart)
        w1.append_sample(0.000500, [big1], b"")
        w2.append_sample(0.000500, [10000.125], b"")
        w1.append_sample(0.001000, [big2], b"")
        w2.append_sample(0.001000, [10000.130859375], b"")
        w1.append_sample(0.001800, [big2], b"")  # irregular jittered dt

        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "raw.csv"
            nrows, info = export_watch_csv(p, [w1, w2], mode="raw", precision=9)
            self.assertEqual(nrows, 3)
            self.assertIn("原始", info)
            with p.open("r", encoding="utf-8") as fp:
                rows = list(csv.reader(fp))
            self.assertEqual(rows[0], ["Index", "Time", "big_ts", "val_f"])
            self.assertEqual(rows[1][2], str(big1))
            self.assertEqual(rows[2][2], str(big2))
            self.assertNotEqual(rows[1][2], rows[2][2])
            self.assertAlmostEqual(float(rows[1][1]), 0.0005, places=6)
            self.assertAlmostEqual(float(rows[3][1]), 0.0018, places=6)
            self.assertAlmostEqual(float(rows[2][3]), 10000.130859375, places=6)

            # Resample mode must use actual capture rate (~1538 Hz), not clamped to display_hz=60
            p_res = Path(td) / "resample.csv"
            n_res, info_res = export_watch_csv(p_res, [w1, w2], mode="resample", precision=9)
            self.assertIn("等间隔", info_res)
            self.assertGreaterEqual(n_res, 3)

    def test_million_point_decimation_preserves_spike_and_is_fast(self) -> None:
        var = Var("sig", 0x2000_0000, 4, "f32", 1)
        item = WatchItem(var)
        n = 1_000_000
        # Bulk populate 1,000,000 samples cleanly to test rendering decimation
        t_arr = np.linspace(0.0, 1000.0, n, dtype=np.float64)
        y_arr = np.sin(t_arr * 2.0)
        y_arr[500_123] = 999.0  # narrow 1-sample spike
        item._cap = n + 1024
        item._t_buf = np.empty(item._cap, dtype=np.float64)
        item._y_buf = np.empty(item._cap, dtype=np.float64)
        item._t_buf[:n] = t_arr
        item._y_buf[:n] = y_arr
        item._len = n
        item._ylo = float(y_arr.min())
        item._yhi = float(y_arr.max())
        item._yinit = True

        # Build L1 pyramid + decimate full 1,000,000-sample span across both step & line styles
        t_dec0 = time.perf_counter()
        t_p, mn_p, mx_p, ls_p, wlo, whi = decimate_watch_item(item, 0.0, 1000.0, 1200, "阶跃")
        dt_step = time.perf_counter() - t_dec0
        self.assertLessEqual(len(t_p), 1205)
        self.assertAlmostEqual(whi, 999.0)
        self.assertGreater(float(np.max(mx_p)), 998.0)

        t_dec1 = time.perf_counter()
        t_l, mn_l, mx_l, _ls_l, _wlo2, whi2 = decimate_watch_item(item, 0.0, 1000.0, 1200, "折线")
        dt_line = time.perf_counter() - t_dec1
        self.assertLessEqual(len(t_l), 2410)
        self.assertAlmostEqual(whi2, 999.0)
        self.assertGreater(float(np.max(mx_l)), 998.0)

        # Warm pyramid pass must be sub-50ms even on busy CI
        t_warm0 = time.perf_counter()
        decimate_watch_item(item, 0.0, 1000.0, 1200, "阶跃")
        dt_warm = time.perf_counter() - t_warm0
        self.assertLess(dt_warm, 0.05, f"warm 1M-point decimation took {dt_warm*1000:.2f}ms")
        self.assertLess(dt_step, 0.5)
        self.assertLess(dt_line, 0.5)

        # Zoomed-in window returns exact samples without pyramid compression
        t_z, _, _, _, _, _ = decimate_watch_item(item, 500.0, 500.2, 1200, "阶跃")
        self.assertGreater(len(t_z), 150)
        self.assertLess(len(t_z), 300)

    def test_bounded_archive_and_axis_formatting(self) -> None:
        var = Var("offset_sig", 0x2000_0000, 4, "f32", 1)
        item = WatchItem(var, maxlen=50)
        for i in range(120):
            item.append_sample(i * 0.01, [10000.1 + i * 0.0002], b"")
        self.assertEqual(item.sample_count, 50)
        self.assertGreater(len(item._arch), 0)
        self.assertIsNotNone(sample_at(item, 0.05, "阶跃"))
        # _fmt_y & _fmt_probe_val preserve fine variations over large DC offsets
        lbl_a = _fmt_y(10000.10, 0.05)
        lbl_b = _fmt_y(10000.14, 0.05)
        self.assertNotEqual(lbl_a, lbl_b)
        self.assertEqual(_fmt_probe_val(10000.1234, 0.05), "10000.1234")

        eff, act = hist_rate(item, 60.0)
        self.assertAlmostEqual(act, 100.0, places=2)
        self.assertAlmostEqual(eff, 100.0, places=2)

    def test_history_dialog_raw_and_resample_modes(self) -> None:
        _ensure_app()
        var = Var("x", 0x2000_0000, 4, "f32", 1)
        item = WatchItem(var)
        item.append_sample(0.001, [1.234567], b"")
        item.append_sample(0.002, [2.345678], b"")
        item.append_sample(0.004, [3.456789], b"")
        dlg = HistoryDialog(
            parent=None,  # type: ignore[arg-type]
            get_watch=lambda: [item],
            get_disp_hz=lambda: 60.0,
            on_export_csv=lambda: None,
        )
        try:
            self.assertEqual(dlg.mode_cb.currentText(), "原始样本")
            self.assertEqual(dlg.model.rowCount(), 3)
            self.assertEqual(dlg.model.data(dlg.model.index(2, 0)), "0.004000")
            dlg.mode_cb.setCurrentText("等间隔重采样")
            self.assertGreaterEqual(dlg.model.rowCount(), 3)
        finally:
            dlg.close()


if __name__ == "__main__":
    unittest.main()
