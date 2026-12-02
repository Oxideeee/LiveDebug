# -*- mode: python ; coding: utf-8 -*-
# Build a double-clickable app:  pyinstaller packaging/live_debug.spec
# Requires: pip install pyinstaller pylink-square
# On Windows, J-Link DLL (JLinkARM.dll) must be findable at runtime (PATH or
# the directory of the exe).

block_cipher = None

a = Analysis(
    ["../main.py"],
    pathex=[".."],
    binaries=[],
    datas=[("../assets", "assets")],
    hiddenimports=["pylink", "elftools", "scipy.spatial.transform", "PySide6"],
    hookspath=[],
    runtime_hooks=[],
    excludes=["tkinter", "matplotlib"],
    noarchive=False,
)
pyz = PYZ(a.pure, a.zipped_data, cipher=block_cipher)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="live-debug",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=True,
    console=False,          # GUI app: no console window
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
)
