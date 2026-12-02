#!/usr/bin/env python3
"""Convenience entry: `python main.py` from the repo root (no install needed)."""

import os
import shutil
import subprocess
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)


def _ensure_pyside6() -> None:
    """If launched via system python3 without PySide6, re-exec with the PySide6 interpreter."""
    try:
        import PySide6  # noqa: F401
        return
    except ImportError:
        pass
    if os.environ.get("LIVE_DEBUG_REEXEC"):
        return
    candidates = [
        os.path.expanduser("~/anaconda3/bin/python3"),
        os.path.expanduser("~/miniconda3/bin/python3"),
        os.path.expanduser("~/.local/bin/python3"),
        shutil.which("live-debug"),
    ]
    for cand in candidates:
        if not cand or not os.path.exists(cand):
            continue
        if os.path.realpath(cand) == os.path.realpath(sys.executable):
            continue
        if os.path.basename(cand) == "live-debug":
            env = dict(os.environ, LIVE_DEBUG_REEXEC="1")
            os.execve(cand, [cand, *sys.argv[1:]], env)
        try:
            ok = subprocess.run(
                [cand, "-c", "import PySide6"],
                capture_output=True,
                timeout=10,
            ).returncode == 0
        except Exception:  # noqa: BLE001
            ok = False
        if ok:
            env = dict(os.environ, LIVE_DEBUG_REEXEC="1")
            os.execve(cand, [cand, os.path.abspath(__file__), *sys.argv[1:]], env)


_ensure_pyside6()

from live_debug.app import main  # noqa: E402

if __name__ == "__main__":
    main()
