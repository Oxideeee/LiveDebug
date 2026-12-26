#!/usr/bin/env python3
"""Install the source or extracted Rust launcher in the Linux application menu."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess


def exec_quote(path):
    escaped = "".join(chr(92) + c if c in '"`$\\' else c for c in str(path))
    return '"' + escaped.replace("\\", "\\\\").replace("%", "%%") + '"'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--uninstall", action="store_true")
    parser.add_argument("--bundle", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()

    here = Path(__file__).resolve().parent
    root = here if args.bundle else here.parent
    launcher = here / ("LiveDebug" if args.bundle else "run.sh")
    data = Path(os.getenv("XDG_DATA_HOME") or Path.home() / ".local/share")
    apps = data / "applications"
    icons = data / "icons/hicolor"
    entry = apps / "live-debug-rust.desktop"
    targets = {
        icons / "256x256/apps/live-debug.png": root / "assets/icon.png",
        icons / "scalable/apps/live-debug.svg": root / "assets/icon.svg",
    }
    workdir = str(root).replace("\\", "\\\\")
    content = f"""[Desktop Entry]
Type=Application
Name=Live Debug (Rust)
GenericName=Embedded Live Debugger
Exec={exec_quote(launcher)} %f
Path={workdir}
Icon=live-debug
StartupWMClass=livedebug-quick
Terminal=false
Categories=Development;Debugger;Electronics;
Keywords=J-Link;CMSIS-DAP;ST-Link;probe-rs;debug;oscilloscope;IMU;arm;
StartupNotify=true
"""
    print("Remove" if args.uninstall else "Install", entry)
    if args.dry_run:
        if not args.uninstall:
            print(content)
        return
    if args.uninstall:
        entry.unlink(missing_ok=True)
        # The Python launcher shares these icons.
        if not (apps / "live-debug.desktop").exists():
            for target in targets:
                target.unlink(missing_ok=True)
    else:
        apps.mkdir(parents=True, exist_ok=True)
        for target, source in targets.items():
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
            target.chmod(0o644)
        entry.write_text(content, encoding="utf-8")
        entry.chmod(0o644)

    for cmd in (["update-desktop-database", apps], ["gtk-update-icon-cache", "-f", "-t", icons]):
        if cmd[-1].is_dir() and shutil.which(cmd[0]):
            subprocess.run(cmd, check=False)


if __name__ == "__main__":
    main()
