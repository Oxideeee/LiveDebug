"""Build the x64 MSVC bundle from an x64 VS 2022 developer shell."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile

from ci.smoke import smoke

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
TARGET = "x86_64-pc-windows-msvc"
DIST = ROOT / "dist"
VERSION = tomllib.loads((DESKTOP / "Cargo.toml").read_text("utf-8"))["package"]["version"]
NAME = f"LiveDebug-{VERSION}-windows-x86_64"


def deploy(stage):
    qt = Path(os.environ["QMAKE"]).resolve(strict=True)
    if subprocess.check_output([qt, "-query", "QT_VERSION"], text=True).strip() != "6.9.3":
        raise RuntimeError("Set QMAKE to Qt 6.9.3 msvc2022_64 qmake.exe")
    target = DESKTOP / "target"
    subprocess.run(["cargo", "build", "--locked", "--release", "--features", "probe-rs",
                    "--target", TARGET, "--target-dir", target], cwd=DESKTOP, check=True)
    stage.mkdir()
    exe = stage / "LiveDebug.exe"
    shutil.copy2(target / TARGET / "release/livedebug-quick.exe", exe)
    subprocess.run([qt.with_name("windeployqt.exe"), "--release", "--no-compiler-runtime",
                    "--qmldir", DESKTOP / "src", "--dir", stage,
                    "--qml-deploy-dir", stage / "qml", exe], check=True)
    # The offscreen plugin is not always selected for desktop applications.
    plugins = Path(subprocess.check_output([qt, "-query", "QT_INSTALL_PLUGINS"], text=True).strip())
    shutil.copy2(plugins / "platforms/qoffscreen.dll", stage / "platforms")
    (stage / "qt.conf").write_text("[Paths]\nPrefix=.\nPlugins=.\nQmlImports=qml\n", "ascii")
    redist = Path(os.environ["VCToolsRedistDir"]) / "x64"
    crt, = redist.glob("Microsoft.VC*.CRT")
    print(f"Using MSVC runtime {crt}", flush=True)
    for dll in crt.glob("*.dll"):
        shutil.copy2(dll, stage)
    for name in ("Qt6Core.dll", "Qt6Gui.dll", "Qt6Quick.dll", "Qt6Qml.dll",
                 "platforms/qwindows.dll", "platforms/qoffscreen.dll",
                 "qml/QtQuick/Controls/qmldir", "qml/QtQuick/Dialogs/qmldir",
                 "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
        if not (stage / name).is_file():
            raise FileNotFoundError(name)
    for name in ("LICENSE", "README.md", "README_zh.md"):
        shutil.copy2(ROOT / name, stage)


def main():
    if sys.platform != "win32":
        raise SystemExit("Requires Windows x64 and Visual Studio 2022")
    iscc = shutil.which("ISCC.exe") or Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DIST) as tmp:
        work = Path(tmp)
        stage = work / NAME
        deploy(stage)
        archive = Path(shutil.make_archive(str(stage), "zip", work, NAME))
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(work / "portable")
        smoke(work / "portable" / NAME / "LiveDebug.exe")
        setup = work / f"{NAME}-setup.exe"
        subprocess.run([iscc, f"/DVersion={VERSION}", f"/DSource={stage}", f"/O{work}",
                        f"/F{setup.stem}", DESKTOP / "ci/windows.iss"], check=True)
        for artifact in (archive, setup):
            with artifact.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            artifact.replace(DIST / artifact.name)
            (DIST / (artifact.name + ".sha256")).write_text(
                f"{digest}  {artifact.name}\n", encoding="ascii", newline="\n")
            print(digest, artifact.name)


if __name__ == "__main__":
    main()
