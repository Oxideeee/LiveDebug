<h1 align="center">
  <a href="https://github.com/Oxideeee/LiveDebug/releases">
    <img src="assets/icon.png" width="144" height="144" alt="LiveDebug Logo" /><br>
  </a>
</h1>

<p align="center">
  <b>English</b> |
  <a href="README_zh.md">简体中文</a> |
  <a href="#-installation">Installation</a> |
  <a href="#-screenshots">Screenshots</a> |
  <a href="#-key-features">Features</a> |
  <a href="https://github.com/Oxideeee/LiveDebug/issues">Feedback</a>
</p>

<div align="center">

[![Python](https://img.shields.io/badge/Python-3.9%2B-3776AB?style=flat-square&logo=python&logoColor=white)](pyproject.toml)
[![PySide6](https://img.shields.io/badge/UI-PySide6%20M3%20Glass-41CD52?style=flat-square&logo=qt&logoColor=white)](pyproject.toml)
[![OpenGL](https://img.shields.io/badge/3D-OpenGL%203.3%20MSAA-5586A4?style=flat-square&logo=opengl&logoColor=white)](live_debug/qt_pose.py)
[![Platform](https://img.shields.io/badge/Platform-Linux%20%7C%20Windows%20x64-2563EB?style=flat-square)](#-installation)

</div>
<div align="center">

[![Version](https://img.shields.io/badge/Version-v0.2.2-0EA5E9?style=flat-square)](https://github.com/Oxideeee/LiveDebug/releases)
[![Probes](https://img.shields.io/badge/Probes-J--Link%20%C2%B7%20CMSIS--DAP%20%C2%B7%20ST--Link%20%C2%B7%20probe--rs%20%C2%B7%20OpenOCD-14B8A6?style=flat-square)](#-multi-probe-support--workspace)
[![GitHub Stars](https://img.shields.io/github/stars/Oxideeee/LiveDebug?style=flat-square&logo=github&color=F59E0B)](https://github.com/Oxideeee/LiveDebug/stargazers)
[![License](https://img.shields.io/badge/License-MIT-6366F1?style=flat-square)](LICENSE)

</div>

# LiveDebug

**LiveDebug** (`live-debug`) is a non-intrusive embedded live variable debugger, high-speed oscilloscope, and GPU-accelerated 3D attitude visualizer for **Linux** and **Windows**. It parses `.elf` / `.axf` DWARF symbols directly and samples target RAM over SWD (`J-Link`, `CMSIS-DAP`, `ST-Link`, `probe-rs`, `OpenOCD`, `pyOCD`, `GDB Server`) with **zero firmware changes** — plus a built-in `MockBackend` for offline exploration.

**[Quick Install](#-installation)** · **[Controls & Shortcuts](#%EF%B8%8F-controls--shortcuts)** · **[Tests & Structure](#-project-structure--tests)**

Like LiveDebug? Give it a star to follow upcoming updates!

---

# 🌠 Screenshots

**Real-Time Oscilloscope & Frosted HUD — multi-level struct/pointer expansion, inline RAM write, and pinned time cursors.**

![Waveform and HUD Showcase](media/showcase_wave.png)

**GPU 3D Attitude & Model Visualization — OpenGL 3.3 Core + 4x MSAA rendering for `.3mf` / `.stl` models, motion trails, and freeze inspection.**

![3D Pose Showcase](media/showcase_pose.png)

**Material Design 3 Glass Workspace — 12 curated light/dark themes, custom backdrops, and synchronized live frosted glass.**

![Settings and Theme Showcase](media/showcase_settings.png)

---

# 🌟 Key Features

## Zero-Instrumentation ELF / DWARF Inspection

- 🔍 **Fuzzy Symbol Search & Expansion**: Press `Ctrl+K` to search `.symtab` / DWARF symbols and expand structs, unions, arrays, and **multi-level pointers** (`p->member`, `*p`, `**pp`, `p[i]`) with cycle & null/MMIO guard protection.
- 🧩 **Bitfields, Enums & Number Formats**: Automatic DWARF2–5 bitfield & enum decoding; switch per-variable display across `Auto / Dec / Hex / Bin / ASCII / Q15 / Q24 / Q31` with lossless waveform scaling.
- ✏️ **Safe Inline RAM Write**: Double-click values in the floating HUD capsule to write scalars, vectors, hex/binary, enums, or bitfields (via Read-Modify-Write without disturbing adjacent bits).
- 🔄 **ELF Hot-Reload & DWARF Source Locations**: Watches firmware rebuilds automatically, migrates active addresses and offsets while preserving history, and surfaces variable declaration locations (`DW_AT_decl_file` / `DW_AT_decl_line`) in symbol tooltips & AI queries.

## High-Speed Oscilloscope & Analysis

- ⚡ **2000+ Hz Hardware Polling**: Supports `0.10–5000 ms` sampling (up to `10 kHz` pacing) with `J-Link HSS` auto-selection, contiguous block coalescing, 32-bit aligned SWD reads, and real-time actual-Hz telemetry.
- 📈 **Million-Point Smooth Rendering**: NumPy ring buffers + L1 Min/Max pyramid (`O(log N)` slicing) with `Step / Line / Scatter` modes, `1–4` linked subplots, and per-channel `0–1` normalization.
- 📐 **A/B Cursors, Curve Fitting & FFT**: Measure `Δt`, `1/Δt`, `B - A`, `RMS / Mean / Vpp`, fit 8 mathematical time-domain models, or inspect live `FFT` spectrum and `XY` phase plots.
- 📁 **Lossless Export & Offline Replay**: Export raw-timestamp CSVs or import external `.csv` / `.tsv` logs for full-view offline time-machine playback.

## 3D Attitude & Time-Machine Replay

- 🧊 **Multi-Object 3D Twin**: Drive up to **10 independent 3D objects** (`Cube`, `Sphere`, `.3mf`, `.stl` with `basematerials`/multi-extruder colors) via quaternions, Euler angles, or `3×3` / `4×4` matrices.
- ⏱️ **Bidirectional Time Machine**: Pausing (`Space`) halts the MCU core cleanly and pops the replay bar — scrub waveforms to drive 3D/XY/HUD history, or click / `Alt+Drag` 3D trail points to jump waveforms back to that exact microsecond.

## CMSIS-SVD, Memory Hex & HardFault Diagnostics

- 📟 **CMSIS-SVD Peripheral Inspector**: Auto-discovers local STM32CubeIDE / Ozone `.svd` files, skips write-only & `readAction` side-effect registers by default, highlights deltas, and writes bitfields safely via RMW.
- 🧱 **Memory Hex Dump**: Inspect `8 / 16 / 32-bit` LE memory with symbol/`*ptr` jump, ASCII view, live delta highlights, inline editing, and `.bin` / `.txt` export.
- 🩺 **One-Click Cortex-M HardFault Diagnosis**: Reads `CFSR` / `HFSR` / `MMFAR` / `BFAR` and `MSP`/`PSP` stacked frames (FPU & `STKALIGN` aware) and resolves `Stacked PC`/`LR` directly to DWARF source lines.

## Multi-Probe Support, SEGGER RTT & Workspace

- 🔌 **Multi-Probe Routing**: Switch seamlessly between `SEGGER J-Link`, `CMSIS-DAP / DAPLink`, `ST-Link`, `probe-rs`, `OpenOCD`, `pyOCD`, and remote `GDB Server`, with one-click probe discovery and `.livedebug` portable project files.
- 📡 **Cross-Probe SEGGER RTT**: Full bidirectional ANSI terminal + command history across **J-Link Native RTT** and **universal SWD `_SEGGER_RTT` ring buffers** (`ST-Link` / `CMSIS-DAP` / `OpenOCD` / `pyOCD`), plus **JustFloat** / **Fixed** binary stream decoding into `rtt.ch*` virtual channels for live waveforms, FFT, and Time Machine.
- 🤖 **Local AI / MCP Bridge & Closed-Loop Engine**: Localhost-only (`127.0.0.1`) HTTP + MCP bridge (`python -m live_debug.mcp` stdio & Streamable HTTP `/mcp`) with 18 `ld_*` tools to inspect DWARF declarations, SVD peripherals, HardFault frames, RTT logs, FFT metrics, and orchestrate 3D/Waveform layouts. Includes built-in **Sine / Square / Chirp / AST-safe Expr / LQR / `.npz` MLP** generators plus high-speed **`POST /controller/step`** for external PyTorch/ONNX policies — protected by **Scheme X** (`shadow` virtual plots by default, explicit RAM-write unlock, `[min, max]` hard clamps, watchdog timeout downgrade, and one-click Emergency Stop).
- 🪟 **Multi-Window M3 Stage**: Detachable snap-to-edge subwindows, 12 curated themes, custom blurred backgrounds, and silent startup update checks from `Oxideeee/LiveDebug`.

---

# 📊 Hardware Benchmarks

Measured on real **`STM32F407IG`** (`Linux x86_64`, USB 12 Mbps FS, `PollPacer` + contiguous 32-bit block coalescing, zero read errors across all runs):

| Metric | `Horco CMSIS-DAP` (`OpenOCD`)<br>4 MHz / **8 MHz** | `ST-Link V2` (`ST-LINK_gdbserver`)<br>**4 MHz** *(OpenOCD 4 MHz)* | `SEGGER J-Link V9.70` (`JLinkBackend`)<br>4 MHz / **12 MHz** |
| :--- | :--- | :--- | :--- |
| **Connect Time** | `0.05 s` | **`0.11 s`** *(0.56 s)* | `0.10 s` / **`0.09 s`** |
| **1ch 4B Max Rate** | `3,359 Hz` / **`4,718 Hz`** | **`3,554 Hz`** *(2,498 Hz)* | `4,281 Hz` / **`5,369 Hz`** |
| **1ch RTT (`p50` / `p99`)** | `0.28 / 0.45` / **`0.20 / 0.35 ms`** | **`0.26 / 0.47 ms`** | `0.22 / 0.34` / **`0.17 / 0.29 ms`** |
| **4ch 16B Coalesced** | `2,138 Hz` / **`3,556 Hz`** (`55.6 KiB/s`) | **`2,819 Hz`** (`44.0 KiB/s`) | `3,568 Hz` / **`4,486 Hz`** (`70.1 KiB/s`) |
| **16ch 64B Coalesced** | `983 Hz` / **`1,467 Hz`** (`91.7 KiB/s`) | **`1,506 Hz`** (`94.2 KiB/s`) | `1,823 Hz` / **`2,549 Hz`** (`159.3 KiB/s`) |
| **64ch 256B Coalesced** | `309 Hz` / **`511 Hz`** (`127.8 KiB/s`) | **`554 Hz`** (`138.4 KiB/s`) | `677 Hz` / **`1,017 Hz`** (`254.2 KiB/s`) |
| **4ch / 16ch Scattered** *(4 / 16 blocks)* | **`1,260`** / **`333 Hz`** *(8 MHz)* | **`898`** / **`223 Hz`** | **`1,369`** / **`343 Hz`** *(12 MHz)* |
| **Paced 1000 / 2000 Hz** *(4ch Coalesced)* | **`1000 / 2000 Hz`** (`skips=0`, 8 MHz) | **`1000 / 2000 Hz`** (`skips=0`) | **`1000 / 2000 Hz`** (`skips=0`) |
| **Hardware HSS** | — | — | `996 Hz` (`glitch=0`, V9.70 HW cap `1 kHz`) |

The HSS figure above is for one channel. A later four-channel run showed timestamp jumps. After five jumps in a session, LiveDebug discards the affected batch and switches to SWD polling. [See test conditions](HANDOVER.md#rust-bench).

> **Coalesced vs. Scattered**: Merging nearby struct/array variables into a single SWD block boosts 4-channel and 16-channel throughput by **2.8×–4.4×** across all probes. On J-Link V9.70 (`HSS max 1 kHz`), LiveDebug automatically switches to coalesced SWD polling when target Hz exceeds `1050 Hz`.

---

# 📦 Installation

## Platform Support

| OS | Status | Supported Methods |
| :--- | :---: | :--- |
| **Linux (x86_64 / ARM64)** | Supported | GUI/CLI Installer Wizard, `pip`, `.desktop` Menu Entry, PyInstaller Binary |
| **Windows 10 / 11 (64-bit)** | Supported | Zero-Dependency WinForms Wizard, Python Wizard, `pip`, PyInstaller / Inno Setup |
| **macOS (Apple Silicon / Intel)** | Not yet supported | — |
| **Other OS (FreeBSD, etc.)** | Not yet supported | — |

<details>
<summary><b>Prerequisites & Native Probe Drivers</b></summary>

- **Python**: `>= 3.9` (64-bit recommended); core deps: `PySide6>=6.5`, `numpy>=1.24`, `scipy>=1.10`, `pyelftools>=0.30`.
- **SEGGER J-Link**: Install the official [J-Link Software Pack](https://www.segger.com/downloads/jlink/) (`JLink_x64.dll` / `libjlinkarm.so`) and `pylink-square>=1.2.0` (`pip install -e ".[jlink]"`). LiveDebug automatically searches registry, `PATH`, custom drives, and STM32CubeIDE directories (or set `JLINK_LIB_PATH`).
- **CMSIS-DAP / ST-Link / OpenOCD / probe-rs**: Optionally install `pyocd>=0.36` (`pip install -e ".[probes]"`), or use system/STM32CubeIDE `openocd`, `ST-LINK_gdbserver`, or `probe-rs` CLI.

</details>

## Windows (10 / 11 64-bit)

**Option A: Graphical Installer Wizard (Recommended — no pre-installed Git/Python required)**

Run in PowerShell to launch the GUI installer (auto-installs 64-bit Python 3.12 via `winget` if missing, defaults to Tsinghua PyPI mirror with automatic official PyPI fallback, and streams live logs):

```powershell
irm https://raw.githubusercontent.com/Oxideeee/LiveDebug/main/installer/Install-LiveDebug.ps1 | iex
```

Or if you already downloaded the archive, extract and double-click **`Install-LiveDebug.bat`**.

**Option B: Python Installer / CLI / PyInstaller**

```powershell
# Interactive GUI installer (supports --no-mirror or --index-url for custom PyPI mirrors)
python install_wizard.py

# Silent install to D:\LiveDebug
python install_wizard.py --prefix D:\LiveDebug --yes

# Manual editable install
git clone https://github.com/Oxideeee/LiveDebug.git
cd LiveDebug
pip install -e ".[jlink]"
python main.py
```

<details>
<summary><b>Build Standalone .exe or Inno Setup Installer (Windows)</b></summary>

```powershell
pip install -e ".[jlink,app]"

# Single-file executable -> dist\live-debug.exe
pyinstaller packaging/live_debug.spec

# Directory bundle + Inno Setup 6 installer -> dist\installer\
$env:LIVE_DEBUG_ONEDIR = "1"
pyinstaller --noconfirm packaging/live_debug.spec
iscc packaging/windows_installer.iss
```

</details>

## Linux (x86_64 / ARM64)

```bash
git clone https://github.com/Oxideeee/LiveDebug.git
cd LiveDebug

# Option A: Interactive GUI / CLI wizard (installs isolated .venv & app menu shortcut)
python3 install_wizard.py
# Or non-interactive: python3 install_wizard.py --prefix ~/Apps/LiveDebug --yes

# Option B: Direct pip install
pip install -e ".[all]"    # Full J-Link + pyOCD multi-probe support (or ".[jlink]" / ".")
live-debug                 # Or: python3 main.py

# Option C: Desktop menu shortcut & standalone binary
make desktop               # Uninstall with: make uninstall-desktop
make app                   # Builds dist/live-debug via PyInstaller
```

## Rust / Qt Quick desktop

On Linux with Rust and Qt 6.9 development tools, run `./desktop/run.sh` from the checkout. It builds on first launch and reuses the release binary. Set `LIVEDEBUG_NO_PROBE_RS=1` to omit probe-rs or `LIVEDEBUG_REBUILD=1` to rerun Cargo.

- Use `make desktop-rust` to add **Live Debug (Rust)** to the application menu and `make uninstall-desktop-rust` to remove it.
- On Linux x86_64, `make bundle-linux` writes a tarball and SHA-256 checksum to `dist/`. Extract it and run `./LiveDebug` or use `./install.sh` (Python 3) for the menu entry. Keep the extracted directory in place. The bundle includes Qt and uses the host C/C++ runtime, display drivers and system services.
- Windows path handling and Windows/macOS J-Link library lookup are included. Rust desktop packages for Windows and macOS are unavailable. Launch and hardware access on those systems remain untested.

## Optional Rust acceleration

The standard installation works without Rust. From a full source checkout, use the same Python environment as LiveDebug and restart the app after installation. Building from source requires Rust, Cargo and a native linker. The extension has been tested on Linux x86_64. Windows verification is pending.

```bash
python -m pip install ./native --config-settings="build-args=--locked"
python -c "from live_debug.native import status; print(status)"
```

A status of `native` enables faster ELF/DWARF parsing, static sample decoding and dense waveform reduction. LiveDebug uses Python if the extension is absent, incompatible or disabled via `LIVEDEBUG_NATIVE=0` before launch. App updates do not rebuild the extension. Repeat the installation command when needed. Run `python -m benchmarks.bench_native --elf firmware.elf --render` to compare both paths. See the [benchmark notes](HANDOVER.md#rust-bench).

<details>
<summary>Experimental direct probe-rs USB connection</summary>

The existing probe drivers remain the default. For direct access, build with the `probe-rs` feature. Linux builds also need `pkg-config` and the libudev development package.

```bash
python -m pip install ./native --config-settings="build-args=--features=probe-rs --locked"
```

Set `LIVEDEBUG_PROBE_RS=native` before launch and select **probe-rs**. This path supports SWD on Cortex-M core 0. Leave the target blank for a single probe or specify `VID:PID:SERIAL`. Remote `host:port` connections still use GDB. A failed direct connection never retries via another driver. Unset the variable to restore the default.

**Caution** — Opening or closing a probe-rs session can briefly halt the target and clear hardware breakpoints. Avoid sharing a target with other debuggers or using this mode when uninterrupted execution is required. Only offline tests have covered the direct driver so far.

</details>

## Software Updates

- **Built-in Auto-Updater**: Checks `Oxideeee/LiveDebug` silently on startup (no popup if up to date); triggers interactive one-click upgrade when a newer release/commit is available.
- **Manual Git Update**: `git pull --ff-only origin main`

---

# ⌨️ Controls & Shortcuts

| Area | Action | Behavior |
| :--- | :--- | :--- |
| **Global** | `Ctrl+K` / `Ctrl+L` / `Space` | Open Symbol Palette / Toggle Log Drawer / Kernel Halt-Resume |
| **Top Bar** | Target Pill / `+` / `Reset ▾` / `Fault` / `AI Interface` | Switch probe/project, spawn views, Reset Run/Halt, HardFault diagnosis, or open MCP/AI Bridge |
| **Watch HUD** | Drag `⋮⋮` / Double-click Header | Reposition capsule / Reset to top-left |
| **Watch HUD** | Drag Rows / Double-click Value / Right-click | Reorder / Inline RAM write / Format (`Hex`/`Bin`/`Q15`...), SVD/Hex jump, 3D bind |
| **Waveform** | Left-drag / Wheel / Middle-click / `Alt+Drag` | Pan / Zoom / Pin time cursor / Scrub Time-Machine across views |
| **3D View** | Left-drag / Right-drag / Wheel / Click Trail | Orbit / Pan / Zoom / Reverse-seek waveforms to trail timestamp |

---

# 📁 Project Structure & Tests

```text
LiveDebug/
├── main.py                  # Direct launcher (auto-detects PySide6 interpreter)
├── install_wizard.py        # Cross-platform GUI/CLI installer wizard
├── Install-LiveDebug.bat    # Windows one-click launcher for PowerShell wizard
├── installer/               # Zero-dependency Windows WinForms installer
├── live_debug/              # Core application package (PySide6, DWARF, Probes, OpenGL, SVD, Fault)
├── native/                  # Optional Rust extension (PyO3, gimli, probe-rs)
├── packaging/               # PyInstaller .spec, Inno Setup .iss & release workflow
├── assets/                  # App icons (svg / png / ico) & UI vector assets
└── tests/                   # Unit & headless PySide6 integration test suite
```

Run the full automated test suite (runs headless via `MockBackend` without hardware):

```bash
QT_QPA_PLATFORM=offscreen python -m unittest discover -s tests -v
```

---

# Contributors

CHY maintains LiveDebug. Codex assisted with the Rust extension and [AI collaboration guidelines](AGENTS.md), and Gemini assisted with repository migration and maintenance.

---

# 📄 License

Released under the [MIT License](LICENSE). Bundled pure-Python fallback libraries in `live_debug/vendor/` retain their original licenses: [LICENSE.pyelftools](live_debug/vendor/LICENSE.pyelftools) (Public Domain / Unlicense) and [LICENSE.pylink.md](live_debug/vendor/LICENSE.pylink.md) (Apache License 2.0).

### Experimental Qt Quick waveform preview

Run `python -m live_debug.qml_preview` for demo data or
`python -m live_debug.qml_preview capture.csv --channel 1` for the first data
column after Index and Time. Use the top slider to zoom and the bottom slider
to pan. The preview skips empty values and connects adjacent available samples.
It uses the optional Rust extension or NumPy and never opens a probe.
The standard desktop launcher is unchanged.

### Standalone Rust + Qt Quick preview (Linux)

Run `./desktop/run.sh` for demo channels or `./desktop/run.sh capture.csv`
for a numeric LiveDebug export. Select a channel, hover to inspect a sample,
zoom with the wheel and drag to pan. Empty cells are skipped and neighboring
samples are connected. The file is loaded into memory. This offline executable
does not use Python or connect to hardware.

Requires Rust/Cargo, a C++17 compiler, Qt 6.5+ development tools, Quick,
Quick Controls, Layouts, Qt Quick Dialogs, Qt Concurrent and the Qt resource compiler (rcc). Set `QMAKE` to the Qt 6 qmake path if needed.
Run `QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software ./desktop/run.sh --smoke`
for a headless render check.

The standalone viewer overlays up to four channels, each scaled independently.
Right-click to pin a time reference and move the pointer to measure the time
difference. The 1× button resets the viewport and clears the reference.

Run `./desktop/run.sh --live-demo` for streaming synthetic signals. Stop keeps
the last ten seconds visible and Run starts a fresh capture. Only explicit
`--swd=STM32F407IG,VID:PID:SERIAL,0x20000000` enables the experimental
probe-rs backend. It reads 1–64 comma-separated aligned SRAM words as u32
at 4 MHz SWD. Use an idle test board only. Hardware validation is pending.

Open a project offline with `./desktop/run.sh project/UserCtl.livedebug`
(substitute your own path). The preview resolves the project's ELF path and
lists watches, global/weak symbols and saved windows. You can also open an ELF
or AXF directly. This view does not attach a probe or modify the project.

In the ELF symbols tab choose an element type to add a watch. The watch tab
allows removal. Save Copy creates a numbered sibling .livedebug file without
overwriting existing files. DWARF scalar types are preselected when available. Enable the members checkbox to search static fields and array elements. Orange saved addresses differ from the current ELF. Hover to inspect the new address.

Use `./desktop/run.sh --monitor=demo project/UserCtl.livedebug` to simulate
the project's typed watches. A probe selector in place of demo (VID:PID:SERIAL)
opts into experimental probe-rs reads for STM32F407IG main SRAM. Check the
ELF against the running firmware first. The monitor resolves current ELF
addresses and rejects incompatible layouts. Arrays share a read and expand
into separate channels (64 channels total).

On Linux, `./desktop/run.sh --monitor=jlink:SERIAL capture.livedebug` uses the
installed SEGGER library at `/opt/SEGGER/JLink/libjlinkarm.so`. Replace SERIAL
with the numeric USB serial. This read-only STM32F407IG mode requests 4 MHz
SWD and polls without an added delay. Hz measures samples per second over
the last second, including repeated values. Confirm the ELF matches the board.

The Windows tab previews the saved layout. Drag a title to float or snap,
double-click to maximize, or resize from the lower right. Use the window
buttons to restore minimized panels. Save Copy preserves the adjusted layout.
This offline editor shows panel metadata, without live plots or 3D rendering.

Add `--workspace` to a project monitor command to use saved windows, e.g.
`./desktop/run.sh --workspace --monitor=demo project/UserCtl.livedebug`.
Restore a minimized pose panel with its toolbar button. Hover over a plot to
inspect the synchronized wxyz cube. The watch list is fixed at launch.

Pose windows support up to ten cube objects, solid or wireframe, with wxyz
quaternions, roll/yaw/pitch in degrees, row-major 3×3 or 4×4 matrices and
position channels. Drag to orbit and scroll to zoom. File models support binary and ASCII STL and single-document 3MF meshes with component transforms. Cross-file components and embedded material colors are not supported.

In a monitored pose panel, select an object to follow its position and
optionally its orientation. Trails use the shared cursor time and up to
60 seconds of history. Save Copy retains camera angles and follow settings.

### Rust workspace recording and playback

Run `desktop/run.sh --workspace --monitor=demo --record=capture.csv example.livedebug` to save displayed samples to a new file. Demo names retain their simulation tag. Use `desktop/run.sh --replay=capture.csv example.livedebug` to play, pause or seek across waveform and pose panels without connecting a probe. CSV input expects Index, Time in seconds and numeric channel columns.

In the Rust workspace, open the Watch tab during monitoring or playback to inspect values at the current time. Hover over an array preview for all components. Choose auto, decimal, hex, binary, ASCII or Q15/Q24/Q31 per row and save a project copy to retain the display settings. Changes to the watch list take effect on the next monitoring session.

In a Rust workspace waveform, scroll to zoom at the pointer, drag to pan and Alt-drag to seek. Middle-click to add or remove a time marker. Shift-drag a marker to move it. Right-click to place or swap A/B rulers, start playback at a marker or reset the view. Save a project copy to retain the time window. Markers are session-only.

Right-click a Rust workspace waveform to select step, line or scatter rendering and manage up to four stacked plots. Assign a variable to the plot under the pointer, distribute variables evenly or remove them from that window. Array components move together. Save a copy to keep these settings.

The waveform Y-axis menu shares a scale across each subplot. Choose the visible time range, the entire acquisition or fixed limits. Normalize individual variables or all channels to 0–1 for comparison. Save a project copy to retain these settings. Watch values and CSV samples remain unscaled.

Workspace waveforms display complete project arrays as Euclidean magnitudes by default. Right-click to expand components for the current window. Integer Q formats rescale the plot and its history. CSV, watch components and 3D bindings retain raw samples.

Select A/B in a Rust workspace waveform to show interval statistics for visible curves. Drag the markers to compare endpoint readings, signed difference, mean, RMS, peak-to-peak, minimum, maximum and count. Right-click the waveform to copy the table as tab-separated text. For intervals without samples the two cursor readings are used when available.

Live Rust workspaces keep at least ten seconds of raw history and compress older samples in memory. Reset the waveform view to see the session or select the latest ten seconds to resume following it. Measurements that include archived data are approximate at bucket boundaries. Restarting acquisition clears history. Use CSV recording for individual samples.

Place A/B rulers on a workspace waveform and click FFT to compare spectra across channels. Choose Hann, Hamming, Blackman or rectangular windowing, DC removal, dB display, peak labels and an automatic, full or custom frequency band. At least eight valid points are required. Compressed history provides approximate spectra.

In the live or replay workspace, use **＋ FFT** to add a rolling spectrum. Open its settings to select monitored channels, a 0.2–60 second window, window function, DC removal, dB, peak labels and frequency limits. Playback uses the interval ending at the playhead. Save a project copy to keep additions. Restoring the layout discards unsaved FFT windows and settings.

Use **＋ XY** in the live or replay workspace to add a phase portrait. In the XY sidebar, choose X and Y from captured signals, adjust the trail duration (0.2–600 seconds), color and aspect ratio, or lock the axis limits. Y is interpolated at X sample times. Save a project copy to retain the configuration.

The Rust ELF browser includes local static objects. Use the static-only filter or search by source filename. Hover over a symbol for its declaration location when available. For duplicate static names, choose the entry marked with its source file and line. After relinking, LiveDebug looks up the saved declaration in the current ELF. If the declaration moves, remove and re-add the watch. Unresolved duplicates remain disabled. Hardware reads still require a validated SRAM range.

In the Rust symbol and watch lists, click **源码** to preview the local declaration and copy its file path and line number. The arrow marks the line recorded in the ELF. The preview reads the current file on disk, so edits since the build can shift the declaration. It requires an absolute local path and a text file up to 4 MiB.

### Rust offline MCP server

Set the MCP client's stdio command to the absolute path of `desktop/run.sh` and pass `["--mcp", "/absolute/path/project.livedebug"]` as arguments. An ELF or AXF file also works. Restart the server after rebuilding. The server reads a startup snapshot without opening a GUI, a network port or a probe. Only grant clients access to projects whose symbol names and source paths you can share.

- `ld_get_state` reports saved watches, windows and target metadata. Saved addresses can be stale.
- `ld_search_symbols` searches the loaded ELF. Try `{"query":"motor*","has_decl":true,"expand":true,"limit":20,"offset":0}`. Use * and ? as wildcards. Brackets match literal array indices. Expansion returns up to 32 indexed direct members.

Live samples, writes and remote HTTP access are unavailable in this mode.

### Rust MCP live snapshots

Use `desktop/run.sh --mcp --monitor=demo project.livedebug` for simulated data. For a dedicated, compatible J-Link, replace `demo` with `jlink:SERIAL`. This starts a separate continuous acquisition session immediately. Close any other probe clients first. The project must pass the same ELF and watch checks as the desktop monitor.

The additional tool `ld_read_snapshot` returns one frame of project watches. For example, `{"names":["uwTick"],"fresh":true}` waits up to two seconds for the next frame. Set `fresh` to false to use the latest available frame, or `include_watch` to true to include all watches. Check `simulated` before interpreting values. No arbitrary address reads or writes are exposed. Closing stdin ends acquisition.

Use `ld_analyze_wave` in MCP monitor mode with `{"vars":["uwTick"],"window_s":5,"fft_top_k":5,"points":32}` for display-scaled statistics, slope, spectral peaks and a sample preview. Array names return the Euclidean norm by default. Use `"elements":true` to expand arrays or select `v[1]` by name. For integer watches, Q1 through Q62 scale the waveform by 2⁻ᴺ. Snapshot `values` remain raw while `formatted` follows the saved display format. History retains up to 60 seconds or 65,536 frames, whichever comes first. Check `truncated` for evicted samples and `sample_count` for startup coverage. Set `fft_top_k` to zero to skip FFT.

Both MCP modes support `ld_get_code_location`. Pass `{"addr":"0x08001951"}` for an instruction address, `{"func_name":"main"}` for up to 20 case-insensitive function matches, or `{"var_name":"uwTick"}` for a declaration. The resolver preserves the input address and clears the Thumb bit for lookup. Use the qualified `watch_name` from `ld_search_symbols` for duplicate static variables. Results reflect the startup ELF, and source paths may be relative to the build directory.

In MCP monitor mode, call `ld_probe_control` with `{"action":"status"}`, `{"action":"stop_polling"}` or `{"action":"start_polling"}`. Stopping host polling keeps the probe session open and freezes waveform history. Snapshots return the last available frame with `cached:true`, even when requested fresh. Restarting begins a new time axis and clears the previous history on the first new frame. These commands do not halt, resume or reset the MCU.

In the Rust waveform or project window, click **打开…** or press **Ctrl+O** to open a local `.livedebug`, `.elf` or `.axf` file in a separate offline window. Existing edits and acquisition sessions remain in their original windows. The new window does not connect to a probe automatically.

In a Rust project window, choose **另存为…** or press **Ctrl+Shift+S** to create a named `.livedebug` file. **副本** creates a numbered copy beside the original. Neither action overwrites existing files or switches the active project. Save As updates ELF, SVD and 3D model references for the destination folder without copying those assets. Paths requiring more than three parent directories are stored as absolute paths.

Click the arrow beside **打开…** in either Rust window to reopen one of the ten most recent projects, remove one entry or clear the list. The Linux desktop initially reads Python's recent projects and then keeps a separate `quick-recent.json` under `$XDG_CONFIG_HOME/live_debug` (default `~/.config/live_debug`). Clearing it leaves Python settings and project files intact. Building this feature requires Rust 1.89 or later for file locking.

Open a LiveDebug CSV directly with **Ctrl+O** for a standalone waveform. To replay it with the current project layout, use the arrow beside **打开…** in a project window and select **按当前工程回放 CSV…**. This opens a separate offline window using the current watches, formats and layout, including unsaved edits. CSV headers must begin with `Index,Time`. Project replay reports missing watches and rejects ambiguous channel names after removing the optional `[模拟] ` prefix.

During live acquisition in either Rust window, click **录制…** and choose a new CSV file. Hover over **结束录制** to see the output path and frame count. Ending the recording flushes the file and leaves acquisition running. Stopping acquisition keeps the file open and restarting appends to the same timeline. Existing files are never overwritten. The same controls also handle recordings started with `--record`.

In an offline Rust project window, click **采集…** to start monitoring in a new workspace. The dialog defaults to simulation. For a dedicated J-Link, select read-only SWD and enter its USB serial number. This mode supports STM32F407IG main SRAM only. Check that the firmware matches the ELF and that the probe is free. The workspace uses the current watch list, formats and layout without saving changes. You can also start a simulation directly from an ELF after adding watches.

In the Rust project workspace, click **＋ 波形** to select channels and one to four subplots. Channels are assigned in turn. Save the project to restore the windows and channel assignments next time. You can configure them before connecting a probe.

Use **－** to minimize a panel and click its tag to reopen it. **×** closes the panel and removes it from the saved layout on the next save. Before saving, **还原布局** restores the original layout and discards all pending layout changes.

In the Rust workspace, **分屏整理** arranges open panels side by side, in a grid or in a cascade. This restores minimized panels. Left-click a tab to bring it forward, or click the active tab to minimize it when another panel is visible. Right-click for snapping, maximize, restore, minimize and close.

Choose **＋ 3D** in the Rust workspace to create a pose window. Use **对象配置** to bind up to ten objects to quaternion, Euler (roll/yaw/pitch in degrees), rotation matrix or homogeneous matrix channels and optional XYZ positions. You can configure bindings offline, adjust solid/wireframe display and trail duration, then save the project.

In **对象配置**, choose a cube, sphere, no body (for trails only), or **文件** for an STL or 3MF file. Set size, model and trail colors, and the triangle limit. Live and replay workspaces reload changed models in the background. Keep model files alongside the project when moving it.

During CSV replay or after stopping acquisition, hover over a 3D trail to inspect time and XYZ coordinates. Click or drag along the trail to move the shared cursor and bring it into view on zoomed waveforms. Hold Alt for a wider hit area. During acquisition, Alt-hover inspects points without stopping capture. Right-drag to pan, left-drag away from a trail to rotate, and scroll to zoom.

While acquiring in the Rust workspace, Alt-click a 3D trail or click a waveform to review history without stopping acquisition or CSV recording. Drag the time slider, or use **从此时刻回放** in the waveform menu. **返回实时** follows incoming samples again. Older compressed data is marked **归档估算**.
