"""Exercise the shipped executable with synthetic data only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def smoke(executable: Path):
    exe = executable.resolve(strict=True)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("LIVEDEBUG_", "QT_", "QML"))}
    env.update(QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    if sys.platform == "win32":
        env["PATH"] = os.pathsep.join([os.path.join(env["SYSTEMROOT"], "System32"),
                                       env["SYSTEMROOT"]])
    with tempfile.TemporaryDirectory(prefix="LiveDebug smoke ") as tmp:
        env.update(HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=tmp, XDG_CACHE_HOME=tmp)
        project = Path(tmp) / "mock.livedebug"
        project.write_text(json.dumps({
            "name": "CI",
            "target": {"device": "STM32F407IG", "elf": ""},
            "watch": [{"name": "signal", "manual": True, "addr": 536870912,
                       "dtype": "f32", "count": 1}],
            "windows": [],
        }), encoding="utf-8")
        for args in ([], ["--workspace", "--monitor=mock", project]):
            print(exe, "--smoke", *args, flush=True)
            subprocess.run([exe, "--smoke", *args], cwd=tmp, env=env,
                           timeout=30, check=True)


if __name__ == "__main__":
    smoke(Path(sys.argv[1]))
