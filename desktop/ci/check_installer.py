"""Run only on a disposable Windows runner. Inno also registers the uninstaller."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

from smoke import smoke

if os.environ.get("LIVEDEBUG_RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
    raise SystemExit("Installer validation requires a disposable Windows runner")

setup, = Path("dist").glob("LiveDebug-*-windows-x86_64-setup.exe")
archive, = Path("dist").glob("LiveDebug-*-windows-x86_64.zip")
for path in (setup, archive):
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if Path(str(path) + ".sha256").read_text("ascii").strip() != f"{digest}  {path.name}":
        raise ValueError(f"Checksum mismatch for {path}")

flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
with tempfile.TemporaryDirectory(prefix="LiveDebug install ") as tmp:
    app = Path(tmp) / "LiveDebug"
    subprocess.run([setup.resolve(), *flags, f"/DIR={app}"], check=True, timeout=180)
    try:
        smoke(app / "LiveDebug.exe")
    finally:
        subprocess.run([app / "unins000.exe", *flags], check=True, timeout=120)
    if (app / "LiveDebug.exe").exists():
        raise RuntimeError("Uninstall left the executable behind")
