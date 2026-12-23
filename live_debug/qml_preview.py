"""Offline Qt Quick migration harness. Never opens a probe."""
import argparse
import csv
from pathlib import Path

import numpy as np
from PySide6.QtCore import QObject, Slot, QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlApplicationEngine

from .native import core


def load_trace(path, channel):
    if path is None:
        t = np.linspace(0, 10, 100001)
        return t, np.sin(6*t) + 0.2*np.sin(80*t), "Demo"
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = csv.reader(stream)
        header = next(rows, [])
        if header[:2] != ["Index", "Time"] or channel >= len(header) or channel < 2:
            raise ValueError("Expected Index,Time and the selected data column")
        data = np.array([(float(r[1]), float(r[channel])) for r in rows
                         if len(r) > channel and r[channel].strip()])
    if len(data) < 2 or not np.isfinite(data).all() or np.any(np.diff(data[:, 0]) < 0):
        raise ValueError("Expected finite samples in time order")
    if data[0, 0] == data[-1, 0]:
        raise ValueError("Empty time range")
    return data[:, 0], data[:, 1], header[channel]


class Trace(QObject):
    def __init__(self, times, values):
        super().__init__()
        self.times, self.values = times, values

    @Slot(int, float, float, result="QVariantList")
    def points(self, width, zoom, position):
        if width <= 0 or zoom < 1:
            return []
        total = self.times[-1] - self.times[0]
        span = total / zoom
        left = self.times[0] + position * (total - span)
        start = self.times.searchsorted(left)
        stop = self.times.searchsorted(left + span, side="right")
        if stop <= start:
            return []
        t, v = self.times[start:stop], self.values[start:stop]
        if len(t) > width and core is not None:
            t, v, _, _ = core.wave_envelope(t, v, v, v, (left, span, width), True)
        elif len(t) > width:
            # Keep the bridge bounded even without the native wheel.
            buckets = np.minimum(((t-left)/span*width).astype(int), width-1)
            edges = np.r_[0, np.flatnonzero(np.diff(buckets))+1, len(t)]
            indices = []
            for a, b in zip(edges, edges[1:]):
                low, high = v[a:b].argmin(), v[a:b].argmax()
                indices.extend([b-1] if low == high else sorted((a+low, a+high)))
            t, v = t[indices], v[indices]
        scale = np.ptp(v)
        y = (v-v.min())/scale if scale else np.full_like(v, 0.5)
        return np.column_stack(((t-left)/span, y)).ravel().tolist()


def create_engine(trace, label):
    engine = QQmlApplicationEngine()
    engine.setInitialProperties({"trace": trace, "caption": label})
    engine.load(QUrl.fromLocalFile(str(Path(__file__).with_name("WavePreview.qml"))))
    return engine


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("csv", nargs="?", type=Path)
    parser.add_argument("--channel", type=int, default=1, help="1-based data column")
    args = parser.parse_args()
    try:
        t, v, name = load_trace(args.csv, args.channel + 1)
    except (ValueError, OSError, csv.Error) as error:
        parser.error(str(error))
    app = QGuiApplication([])
    trace = Trace(t, v)
    engine = create_engine(trace, f"{name}  ·  {len(t):,}  ·  {'Rust' if core else 'NumPy'}")
    return app.exec() if engine.rootObjects() else 1


if __name__ == "__main__":
    raise SystemExit(main())
