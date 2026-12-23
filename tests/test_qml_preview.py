import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from live_debug.qml_preview import Trace, load_trace


class PreviewTest(unittest.TestCase):
    def test_export_and_peak_order(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "test.csv"
            path.write_text("Index,Time,A,B\n0,0,1,5\n1,0.1,,2\n2,0.2,1,3\n3,1,1,4\n")
            t, v, label = load_trace(path, 3)
            self.assertEqual(label, "B")
            trace = Trace(t, v)
            expected = trace.points(2, 1, 0)
            self.assertEqual(expected[:4], [0, 1, 0.1, 0])
            with patch("live_debug.qml_preview.core", None):
                self.assertEqual(trace.points(2, 1, 0), expected)
            self.assertEqual(trace.points(2, 2, 1), [1, 0.5])

    def test_window(self):
        result = subprocess.run([sys.executable, "-c", """
from live_debug.qml_preview import QGuiApplication, Trace, load_trace, create_engine
from PySide6.QtTest import QTest
from PySide6.QtQuick import QQuickWindow
app = QGuiApplication([])
t, v, label = load_trace(None, 2)
trace = Trace(t, v)
engine = create_engine(trace, label)
window, = engine.rootObjects()
QTest.qWait(250)
image = window.grabWindow()
assert not image.isNull()
assert any(image.pixelColor(x, y).green() > 170
           for x in range(100, image.width()-100, 5) for y in range(image.height()//4, 3*image.height()//4))
"""], env=dict(os.environ, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software"),
                                capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)
