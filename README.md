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
  <a href="#-benchmarks">Benchmarks</a> |
  <a href="https://github.com/Oxideeee/LiveDebug/issues">Feedback</a>
</p>

<div align="center">

[![Rust](https://img.shields.io/badge/Rust-Stable-B7410E?style=flat-square&logo=rust&logoColor=white)](desktop/Cargo.toml)
[![Qt Quick](https://img.shields.io/badge/UI-Qt%20Quick%206.9-41CD52?style=flat-square&logo=qt&logoColor=white)](desktop/build.rs)
[![C++17](https://img.shields.io/badge/Renderer-C%2B%2B17%20QSG-00599C?style=flat-square&logo=cplusplus&logoColor=white)](desktop/src/view.cpp)
[![Platform](https://img.shields.io/badge/Platform-Linux%20x86__64%20%7C%20Win%2FmacOS%20exp.-2563EB?style=flat-square)](#-installation)

</div>
<div align="center">

[![Version](https://img.shields.io/badge/Version-v1.0.0-0EA5E9?style=flat-square)](https://github.com/Oxideeee/LiveDebug/releases/tag/v1.0.0)
[![Probes](https://img.shields.io/badge/Probes-J--Link%20%C2%B7%20CMSIS--DAP%20%C2%B7%20ST--LINK%20%C2%B7%20probe--rs%20%C2%B7%20OpenOCD-14B8A6?style=flat-square)](#-multi-probe-backends--hardware-tools)
[![GitHub Stars](https://img.shields.io/github/stars/Oxideeee/LiveDebug?style=flat-square&logo=github&color=F59E0B)](https://github.com/Oxideeee/LiveDebug/stargazers)
[![License](https://img.shields.io/badge/License-MIT-6366F1?style=flat-square)](LICENSE)

</div>

# LiveDebug

**LiveDebug** is a standalone, zero-instrumentation embedded live variable debugger, high-speed oscilloscope, GPU-accelerated 3D attitude visualizer, and AI closed-loop debugging workbench built with **Rust**, **Qt Quick 6.9**, and **C++17** (Python is optional for F(x) scripts). It parses `.elf` / `.axf` DWARF symbols directly and samples target RAM over SWD (`J-Link`, `CMSIS-DAP`, `ST-LINK`, `probe-rs`, `OpenOCD`, `pyOCD`, `GDB Server`) — plus a built-in `Mock` mode for offline exploration.

**[Quick Install](#-installation)** · **[Benchmarks](#-benchmarks)** · **[Controls & Shortcuts](#%EF%B8%8F-controls--shortcuts)** · **[Structure & Tests](#-project-structure--tests)** · **[Roadmap](HANDOVER.md#roadmap)** · **[Dev log](开发日志/README.md)** · **[Changelog](CHANGELOG.md)**

Like LiveDebug? Give it a star to follow upcoming updates!

---

# 🌠 Screenshots

**Real-Time Oscilloscope & Frosted HUD — L1/L2 lossless mipmap waveforms, floating variable capsule, glassmorphic drawer, and live time cursor readouts.**

![Waveform and HUD Showcase](media/showcase_wave.png)

**GPU-Accelerated 3D Attitude & Model Visualization — Qt Quick Scene Graph (`QSGGeometryNode`) rendering for geometric bodies and streaming `.3mf` / `.stl` models with world XYZ axes.**

![3D Pose Showcase](media/showcase_pose.png)

**T3-Style Theme & Appearance Workspace — 12 curated light/dark palettes, dual-color theme picker, custom theme JSON import/export, organic aura backdrop, and live glass opacity & motion controls.**

![Settings and Theme Showcase](media/showcase_settings.png)

**AI Debug Bridge & Closed-Loop Control — local HTTP + MCP interface with shadow preview, safety write unlock, watchdog, emergency stop, and real-time `1,000 Hz` probe-thread signal injection.**

![AI Debug Bridge Showcase](media/showcase_ai.png)

---

# 🌟 Key Features

## Zero-Instrumentation ELF / DWARF Inspection

- 🔍 **Fuzzy Symbol Search & Expansion**: Press `Ctrl+K` to search `.symtab` / DWARF symbols and expand structs, unions, arrays, and **multi-level pointers** (`p->member`, `*p`, `**pp`, `p[i]`) with cycle & null/MMIO guard protection.
- 🧩 **Bitfields, Enums & Number Formats**: Automatic DWARF2–5 bitfield & enum decoding; switch per-variable display across `Auto / Dec / Hex / Bin / ASCII / Q15 / Q24 / Q31` with lossless scaling.
- ✏️ **Safe Inline RAM Write**: Double-click values in the floating variable capsule to write scalars, hex/binary, enums, or bitfields (Read-Modify-Write without disturbing adjacent bits).
- 🔄 **ELF Hot-Reload & Source Locations**: Watches firmware rebuilds automatically, migrates active addresses and offsets while preserving history, and jumps straight to variable declarations (`DW_AT_decl_file` / `DW_AT_decl_line`).
- 🔎 **Target inspection (main)** With a single STM32F405/407/415/417 connected, open 目标与工程配置 → 目标检查 to view the core, device ID, Flash size, UID and probe link. A read-only background check compares 2–4 samples of 32 bytes each against the selected ELF. A match covers only those samples. Check again after rebuilding or changing firmware.

## High-Speed Oscilloscope & Analysis

- **Math channels (main)** Use **+** to create multiple variable and F(x) capsules. Each has its own selection, position and collapsed state. Shared inputs are sampled once. Adding a capsule restores a hidden one of that type first. Click **+** in the floating capsule, right-click the new variable and choose **变量设置**. Use **添加输入** to pick an ELF scalar or structure member, or enter an address directly. With existing sources, use the first entry in the list. New inputs join the sampling plan on Apply without appearing in a variable capsule. Replay uses recorded columns only. Select a template or **自定义表达式**. Use a single expression or write steps such as `let err = A - B; return lowpass(err, 10);`. Apply, then drag the result into a plot or set it as the trigger source. Hiding the capsule keeps calculations running. With target and measured angles in degrees bound to A and B, `wrap180(A-B)` gives the tracking error across the ±180° boundary. Chain formulas, differentiate, integrate, filter or calculate rolling statistics. Durations use seconds and cutoffs use Hz. Apply the configuration to use the result in waveform, XY, FFT, A/B measurements and fitting. Live formula changes start a new calculation on incoming samples. Finish direct CSV recording before editing formulas. Select a result and press Delete or use the context menu. Confirm dependent outputs and trigger changes before removal. Raw variables remain available.
- **Scope triggers (main)** Right-click a variable to choose it as the trigger source or use the trigger control in the waveform title bar. Try `abs(A)>5` for 0.02 s with 0.5 s before and 1.5 s after. Single mode locks the view on the first violating sample once the post-trigger window completes. Acquisition continues. Normal mode captures repeatedly. Auto mode follows live data after one second without a hit. Drag the marker on the right to adjust the level. Re-arm or export the capture from the trigger menu. Software triggering can only detect sampled events.
- **Save and replay** Projects keep formulas and trigger settings. Direct CSV recordings include computed `ƒx` columns. The session cache keeps raw frames and analysis settings so you can edit formulas and search again during replay. Include every input column. Stateful calculations start at the beginning of the selected range.
- **Sampling quality (main)** Click the quality indicator beside the sample rate to see interval statistics and jump to a marked interval. Vertical markers are hidden by default. Enable **采样异常标记** in **⚙ 波形** to show them. This preference applies to all waveform windows and persists across restarts. Red marks indicate a confirmed host queue overflow. Amber marks indicate a delay of at least two configured sample periods or a CSV index gap. Direct CSV capture keeps index jumps for known losses between recorded frames. These measurements cannot establish the MCU control period or its lost frame count.
- **Independent refresh rates (main)** Hiding a curve or reducing its plot refresh rate keeps its underlying watch sampling and recording. The sidebar and HUD refresh at about 20 Hz, with structure previews at about 5 Hz.
- ⚡ **Up to 11,450+ Hz Polling**: Native Linux zero-dependency `usbdevfs` backends for CMSIS-DAP v2 Bulk (URB pipeline) and ST-LINK synchronous USB Bulk, plus `J-Link HSS` and contiguous block coalescing with dynamic per-probe thresholds.
- 📈 **Lossless Multi-Million-Point Rendering**: Keeps raw samples by default (up to 1.5 GiB memory budget) with L1(64) / L2(1024) Min/Max mipmap pyramids and million-fold zoom without losing transient spikes.
- 📐 **A/B Cursors, Curve Fitting & FFT**: Measure `Δt`, `1/Δt`, `B - A`, `RMS / Mean / Vpp`, fit 8 mathematical time-domain models, or inspect live `FFT` spectrum and `XY` phase plots.
- 📁 **Lossless Export & Offline Replay**: Export raw-timestamp or resampled CSVs (3–15 digits precision), or import external `.csv` / `.tsv` logs straight into synchronized waveform/3D/XY replay.

### Editing F(x) code (main)

Right-click an F(x) variable, open **变量设置**, add inputs and choose C, C++ or Python under **计算方式**. The editor provides a starter function. Inputs scroll independently on the left. Use **专注代码** to hide the sidebar, or **变量与输入** and **返回代码** to switch panes on narrow screens. **接口说明** shows field names and shared outputs. New inputs use A, B and so on in selection order. Existing algorithms retain their field names. A single C output uses `out->value`, C++ uses `out.value`, and Python returns a number. For example, bind target and measured angles in degrees and use Python to compute the signed tracking error.

```python
def step(x, t, dt):
    return (x.A - x.B + 180) % 360 - 180
```

Enter `179,-179` and click **试算** to get `-2`. Both trial and apply test two identical frames, first with zero dt and then with the specified interval in seconds. Empty test inputs default to zero. Failed validation leaves the active channel intact. Edits affect all outputs sharing that algorithm. Apply and save the project to retain code.

Python runs in an isolated Linux process with Bubblewrap, util-linux, user namespaces and the system `/usr/bin/python3`. Use `math`, the persistent `state` dictionary and numeric parameters such as `{"gain":2}` accessed through `param.gain`. Discontinuities reset state. Scripts have no access to user files, networking, probes or third-party packages. Saved Python channels execute when sampling or replay loads, so open trusted projects only. Prefer C/C++ for intensive high-rate work. MCP algorithm creation still supports C/C++ only.

## 3D Attitude & Synchronized Replay

- 🧊 **GPU Scene Graph 3D Twin**: Native C++ `QSGGeometryNode` renderer supporting built-in geometry and streaming **multi-color `.3mf` / `.stl` models** (binary disk cache + flat subsampling for 600+ MiB XML 3MF assemblies).
- ⏱️ **Waveform ↔ 3D Replay**: Press `Space` or click Pause for true MCU core halt and open the global **Replay** bar; scrub time across waveforms, 3D pose, XY plots, and HUD capsules bidirectionally.

## Multi-Probe Backends & Hardware Tools

- 🔌 **Native & External Probes**: Linux native **CMSIS-DAP v2 Bulk** and **ST-LINK/V2/V2-1/V3 USB Bulk**, **SEGGER J-Link** (`HSS` + `SWD`), **OpenOCD 0.12+** (auto-paired `st_scripts`, `usb_bulk`, cached `_ld_p`, `stlink-dap.cfg` priority), **pyOCD**, **GDB Server**, **`probe-rs`**, and `multi:` ordered fallback / address-range routing.
- 🧮 **CMSIS-SVD & Raw Memory Hex Dump**: Browse/auto-discover `.svd` files, inspect peripheral bitfields safely (skipping `WO` / `readAction` side effects by default), or inspect/edit/export raw `8/16/32-bit` memory pages.
- 🚨 **HardFault Diagnosis**: One-click SCB / stacked-frame / `EXC_RETURN` decoding with ELF function & DWARF line resolution and copyable diagnostic reports.
- 💬 **SEGGER RTT Terminal**: Auto-locates `_SEGGER_RTT` in SRAM, supports ANSI color logs, history, HEX send, UTF-8 export, and JustFloat / Fixed / FireWater binary streams mapped directly to `rtt.ch*` waveforms.

## Parameter tuning and step response

Open **＋ → 调参胶囊**. Drag in a sampled RAM scalar or use the symbol picker. Right-click a row to set bounds, step, maximum change per write, rate (up to 1000 Hz, subject to UI events and probe readback latency), units, color and control. Double-click the title to rename. Manual Apply is the default. Release and live modes require a local unlock. Readback results are per parameter. Rollback requests the previous values and can also fail. Reconnecting never restores write permission.

In **＋ → 响应分析**, select target and feedback, optionally an output, saturation limit, angle period and tuning group number. Automatic capture observes target steps without generating commands. In replay, seek near an edge and capture. Compare visible trials at zero time, edit offsets or normalize. Delay uses 10%, rise uses 10–90%, settling requires the configured dwell through the end of the window. Check gaps, truncation and stability before interpreting tail error. Project saves retain 50 recent unpinned experiments plus pins, with up to 1000 real feedback points per second. Metrics use the original samples. Auto capture replaces the previous live trace while retaining selected comparisons. Export a selected trial as JSON. Loading sampled parameters only fills a locked draft.

The desktop MCP tools are `ld_manage_tuning`, `ld_apply_tuning`, `ld_rollback_tuning`, `ld_manage_response`, `ld_analyze_response`, `ld_manage_experiments` and `ld_compare_experiments`. Writes require both local and AI permission. Query the tuning list for asynchronous readback after a pending response.

## Signal analysis

Use **+** to open Frequency Response, Delay Analysis, Spectrogram or Filter Design. Drag the command and feedback channels onto the two input areas, or select an A/B interval on a waveform and choose **分析 A/B 区间**. These views use live or replayed samples and do not excite the target. Check coherence before interpreting a fit. Enable open-loop margins only for an actual open-loop measurement.

Select a spectrogram frequency to design a notch. Compare the original and filtered signal, then publish to F(x) at the source rate or export C99, C++17, Python and test vectors. CMSIS DF2T coefficients require an all-IIR cascade. Median filters have no linear frequency-response curve.

## Tuning and experiment review

Open parameter versions, shadow comparison, operations or the trigger recorder from **+**. Save sampled parameters with the selected response experiment summary in the project. Loading a draft locks the group. Restoring a version requires local unlocking and per-item readback. Check each result for partial failures. MCP `ld_restore_version` also requires AI write access. A pending response only confirms submission.

- Choose a baseline in Response Analysis and open **差分报告** for trigger-aligned metrics, traces, FFT and transfer estimates. Export JSON or inspect up to 4096 aligned points. Check coherence separately in Frequency Response before interpreting a spectral ratio.
- Bind the same inputs in F(x) as on the device, then compare the device and host outputs on matching frames. Shadow comparison never drives the motor. WASM timing includes worker scheduling.
- The trigger recorder starts disabled. Once enabled it saves completed scope triggers, including optional non-finite triggers, and pre-event data when a hardware fault report is generated. Manage storage in the user data directory under `LiveDebug/blackbox`. The operations view shows the latest 500 entries in this process. The configuration directory holds `operations.jsonl` and one rotated backup at 8 MiB.

## AI Debug Bridge & `1,000 Hz` Closed-Loop Control

- **System identification** Open from the workspace + menu or a waveform A/B interval. Drop inputs on the left and outputs on the right. Add measured states, disturbances, weights and sample conditions. Use replay data or black-box captures. Fit linear, polynomial, harmonic, custom, ARX, single-state grey-box, C++ or Python models. The final 20% is held out by default. Publish static fits to F(x) for shadow validation. Desktop MCP provides `ld_fit_model` and `ld_manage_identification`.
- **Excitation** Preview a sweep, sine, square, triangle or step, then run the shadow signal `ai.identify.ref`. Hardware experiments require a separate AI write unlock, target name confirmation and a safe value. Closing the panel leaves a timed run active. Emergency stop cancels all injections and locks writes. Keep independent equipment protection in place.
- 🤖 **Local HTTP + MCP bridge** Start the desktop AI bridge on `127.0.0.1` and connect to `/mcp` for 53 tools. The separate `--mcp` process supports `ld_manage_math` with `list` for its startup project only.
- **Host algorithms via MCP (main)** Discover synchronous inputs with `ld_manage_math`. Preview formulas over the last 128 frames with `ld_preview_math` before creating them. Use `ld_manage_capsule` for groups and `ld_manage_trigger` for capture. For C or C++, use `ld_create_algorithm`, `ld_compile_algorithm`, `ld_test_algorithm`, `ld_compare_algorithm`, `ld_bind_algorithm`, then `ld_run_algorithm`. Plot, inspect or analyze the resulting channels. Right-click an output to view and edit its source. `ld_set_algorithm_params` changes declared parameters without recompiling and resets calculation state. `ld_update_algorithm` edits a draft while the previous version runs. Saved projects retain active algorithms. Drafts are local to the current window.
- **C/C++ compiler requirements** Source compilation requires Linux with user namespaces, Bubblewrap, util-linux, Clang and LLD. Put the compiler and linker in `~/.local/opt/ld-wasm/bin` or PATH. The embedded wasmi runtime accepts no host imports. Headers and standard libraries are unavailable. The first sample and discontinuities have zero `dt`, subsequent intervals use seconds. For `inputs=["x"]`, `outputs=["y"]`, `params={"gain":2}`, use `void init(){} void step(const Input& in, Output& out, double dt){out.y=param.gain*in.x;}` in C++. Use pointers in C. No MCU firmware changes are needed.
- 🎛️ **Probe-Thread Real-Time Injection**: `write` injectors run directly inside the Rust probe worker thread (default **`1,000 Hz`**, max **`2,000 Hz`**) with zero FIFO queuing, live `actual_write_hz / p95_dt_ms / max_dt_ms` telemetry, and full `expr` (22 math functions), `lqr`, `.npz`/`.json` `mlp`, and external `/controller/step` policy support.
- 🛡️ **Safety-First Control**: Default read-only + `shadow` virtual curves (`ai.*` / `nn.*`); explicit write unlock required, backed by `[min, max]` clamping, watchdog fallback, and instant emergency stop.

---

# ⚡ Benchmarks

Measured on **Linux x86_64** against a running **STM32F407IG** (`HeavyEngineer_Gimbal.elf`, 4-byte channels).

## Read-Only Sampling Throughput (Hz)

### SEGGER J-Link (`SAM-ICE #29734569`, 4 MHz `ReadMemEx`)

| Channels | SWD `ReadMemEx` (Hz) | Poll Latency |
| :--- | ---: | ---: |
| 1 × 4 B | **4,622.9** | 0.216 ms |
| 4 contiguous | **3,767.9** | 0.265 ms |
| 16 contiguous | **1,920.4** | 0.521 ms |
| 64 contiguous | **689.6** | 1.450 ms |
| 4 dispersed | **1,152.3** | 0.868 ms |
| 16 dispersed | **292.1** | 3.424 ms |

End-to-end `Recording` sampling (`uwTick` + `CYCCNT_LAST` with full UI loop) sustained approximately **2,279–2,348 Hz**.

### Horco CMSIS-DAP (`faed:4873`)

| Channels | Native v2 Bulk + URB pipeline | CubeIDE OpenOCD 0.12 (`usb_bulk` + `_ld_p`) |
| :--- | ---: | ---: |
| 1 × 4 B | **11,453.2** | 8,343.7 |
| 4 contiguous | **9,430.1** | 6,532.1 |
| 16 contiguous | **3,879.5** | 3,473.4 |
| 64 contiguous | **1,702.7** | 1,670.2 |
| 4 dispersed | **6,410.4** | 2,289.8 |
| 16 dispersed | **2,457.5** | 629.8 |

### ST-LINK/V2 (`0483:3748`, `V2J46S7`)

| Channels | Native sync USB Bulk | `ST-LINK_gdbserver` |
| :--- | ---: | ---: |
| 1 × 4 B | **5,930.0** | 3,538.1 |
| 4 contiguous | **4,374.4** | 2,901.9 |
| 16 contiguous | **1,973.3** | 1,474.5 |
| 64 contiguous | **611.1** | 553.2 |
| 4 dispersed | **1,502.7** | 927.3 |
| 16 dispersed | **373.9** | 229.5 |

OpenOCD 0.12 with `stlink-dap.cfg` measured **2,649.6 Hz** for one 4-byte channel.

## Non-Read-Only Hardware Regression (`float livedebug`)

500 ms sine injection at **1,000 Hz** while sampling with **zero GUI polling**, followed by emergency-stop safe-value restore (`0.0`), core halt/resume, hardware reset (run), and SRAM RTT control-block scan:

| Probe | Readback | 1,000 Hz Write (500 ms) | P95 / Max dt | Late / Sat | Halt → Resume | Reset (run) |
| :--- | :---: | ---: | ---: | :---: | :--- | :--- |
| **SEGGER J-Link** (`SAM-ICE #29734569`) | Exact | **1,000.37 Hz** (502) | 1.247 / 1.410 ms | 0 / 0 | OK (`Δ=51`) | OK (`Δ=50`) |
| **Horco CMSIS-DAP** (`faed:4873`, native v2 Bulk) | Exact | **1,000.01 Hz** (502) | 1.056 / 1.382 ms | 0 / 0 | OK (`Δ=50`) | OK (`Δ=50`) |
| **ST-LINK/V2** (`0483:3748` `V2J46S7`, native Bulk) | Exact | **1,001.16 Hz** (503) | 1.226 / 1.368 ms | 0 / 0 | OK (`Δ=51`) | OK (`Δ=51`) |

> **Known boundaries**: Offline 120 ms Qt UI stall test achieved `999.89 Hz` (`P95 = 1.051 ms`, `0 late`). All three probes handled SRAM RTT scanning gracefully when `_SEGGER_RTT` is absent; live bidirectional RTT data transfer awaits an RTT-enabled firmware target. ST-LINK V3 high-speed clock and J-Link HSS high-speed probes remain untested on physical hardware.

---

# 🚀 Installation

> **Platform status**: **Linux x86_64** is officially supported (the release bundle includes Qt and uses the host glibc / C++ runtime / display stack). **Windows x86_64** packaging is experimental. [Windows Server 2025 CI](https://github.com/Oxideeee/LiveDebug/actions/runs/52205117326) verified the portable ZIP, installation, offscreen Mock startup and uninstall. Physical probes and interactive desktops remain untested on Windows. **macOS** remains source-only and experimental.

## Option A · Prebuilt Linux x86_64 Bundle (Recommended)

Download `LiveDebug-1.0.0-linux-x86_64.tar.gz` and its `.sha256` from [GitHub Releases](https://github.com/Oxideeee/LiveDebug/releases/tag/v1.0.0):

```bash
sha256sum -c LiveDebug-1.0.0-linux-x86_64.tar.gz.sha256
tar -xzf LiveDebug-1.0.0-linux-x86_64.tar.gz
cd LiveDebug-1.0.0-linux-x86_64
./LiveDebug
```

Optional menu entry (keep the extracted directory in place; the installer uses Python 3):

```bash
./install.sh
```

## Option B · Windows x86_64 (experimental)

In [Actions](https://github.com/Oxideeee/LiveDebug/actions), select **Desktop CI** and the desired commit. After the Windows job succeeds, download `LiveDebug-windows-x86_64-<SHA>` within 14 days. Extract the outer archive and compare PowerShell’s `Get-FileHash .\filename -Algorithm SHA256` with the matching `.sha256`.

- Run `*-setup.exe` for a per-user Start menu entry and uninstall via Windows Settings. For portable use, extract the entire inner ZIP and run `LiveDebug.exe` alongside its DLLs, plugin directories and qml folder. Both packages are unsigned and store settings and sessions in the user profile.
- Qt and probe-rs are included. Install vendor drivers and external tools separately. Linux sandbox compilation and Python execution are unavailable. Offscreen Mock checks do not validate USB, GPU rendering or timing on hardware.
- For local packaging, install VS 2026 C++ x64 tools, Rustup, Python 3.12, Qt 6.9.3 MSVC 2022 x64 and Inno Setup 6.7.1. Run the following in an **x64 Native Tools Command Prompt** at the repository root, adjusting Qt paths. Outputs go to `dist/`.

~~~bat
rustup toolchain install 1.100.0-x86_64-pc-windows-msvc --profile minimal
set "RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc"
set "QMAKE=C:\Qt\6.9.3\msvc2022_64\bin\qmake.exe"
set "PATH=C:\Qt\6.9.3\msvc2022_64\bin;%PATH%"
python desktop\package_windows.py
~~~

## Linux source build

Requires stable Rust + Cargo, a C++17 compiler, `make`, `pkg-config`, `libudev` dev headers, and a **Qt 6.9** dev kit (Quick, QML, Quick Controls) — see the [Ubuntu 24.04 dependency list](.github/workflows/desktop.yml). If `qmake6` is missing or selects another Qt version, set `QMAKE` to the Qt 6.9 `qmake` path.

```bash
git clone https://github.com/Oxideeee/LiveDebug.git
cd LiveDebug

make build                 # Release build with probe-rs enabled
./desktop/run.sh           # Fast launcher (reuses up-to-date release binary)

# Useful variants
LIVEDEBUG_NO_PROBE_RS=1 ./desktop/run.sh   # Build & launch without probe-rs
LIVEDEBUG_REBUILD=1 ./desktop/run.sh       # Force Cargo rebuild before launch
make desktop                               # Install Live Debug menu entry
make uninstall-desktop                     # Remove menu entry
make bundle-linux                          # Package dist/LiveDebug-1.0.0-linux-x86_64.tar.gz
```

## Non-Root USB Access (Linux udev Rules)

Install [99-livedebug-probes.rules](desktop/udev/99-livedebug-probes.rules) once (from the bundle, replace `desktop/udev/` with `udev/`), then replug your probe:

```bash
sudo cp desktop/udev/99-livedebug-probes.rules /etc/udev/rules.d/ && \
sudo udevadm control --reload-rules && \
sudo udevadm trigger
```

Covers **SEGGER J-Link** (`1366:*`), listed **ST-LINK/V2, V2-1 & V3** PIDs (`0483:*`), **ARM DAPLink** (`0d28:0204`), and **Horco CMSIS-DAP** (`faed:4873`).

## Software Updates & Legacy Python Backup

- **Built-in Updater**: Checks `Oxideeee/LiveDebug` silently on startup and reads remote `desktop/Cargo.toml` version for Git checkouts (fast-forward-only with dirty-worktree refusal), or falls back to GitHub Releases.
- **Legacy Python / PySide6 `v0.2.2`**: Removed from `main` in `v1.0.0` and permanently archived at annotated tag [`v0.2.2-python`](https://github.com/Oxideeee/LiveDebug/tree/v0.2.2-python) (`a945912`).

---

# ⌨️ Controls & Shortcuts

| Area | Action | Behavior |
| :--- | :--- | :--- |
| **Global** | `Ctrl+K` / `Ctrl+L` / `Space` | Open Symbol Palette / Toggle Log Drawer / Toggle Replay |
| **Top Bar** | Target Pill / `+` / `Reset ▾` / `Fault` / `AI` | Switch probe/project, spawn views, Reset Run/Halt, HardFault diagnosis, or open AI/MCP Bridge |
| **Top Bar** | Disconnect | Keep using the UI while the probe closes. Reconnect becomes available after release. If the probe stops responding, check the USB and target cables |
| **Variable Capsule** | Click the arrow or variable name | Expand or collapse a struct or array while keeping the clicked row in place, within scroll limits |
| **Variable Capsule** | Drag `⋮⋮` / Long-press & Drag Out | Move capsule / Drag variables or sub-members across Wave, FFT, XY, and 3D views |
| **Variable Capsule** | Drag Rows / Double-click Value / Right-click | Reorder / Inline RAM write / Format (`Hex`/`Bin`/`Q15`...), SVD/Hex jump, 3D bind |
| **Waveform** | Left-drag / Wheel / Double-click / Right-click | Pan / Zoom (snaps to live edge) / Fit all / Open Replay or manage subplots & A/B rulers |
| **3D View** | Left-drag / Right-drag / Wheel / Click Trail | Orbit / Pan / Zoom / Reverse-seek waveforms to trail timestamp |

---

# 📁 Project Structure & Tests

```text
LiveDebug/
├── assets/                  # App icons (svg / png / ico)
├── desktop/
│   ├── Cargo.toml           # Crate manifest & single version source (1.0.0)
│   ├── Cargo.lock           # Locked dependencies
│   ├── build.rs             # Qt 6.9 moc / rcc / cxx build bridge
│   ├── run.sh               # Fast launcher (reuses release binary)
│   ├── install_desktop.py   # Linux .desktop menu installer (source & bundle)
│   ├── package_linux.sh     # Self-contained Linux x86_64 tarball packager
│   ├── package_windows.py   # Windows x64 portable and installer builds
│   ├── udev/                # 99-livedebug-probes.rules (non-root uaccess)
│   └── src/
│       ├── main.rs          # App entry, CLI / --mcp / --http & cxx bridge
│       ├── view.cpp / .h    # Qt Quick host & QSGGeometryNode GPU renderers
│       ├── code.rs / dwarf.rs / symbols.rs  # ELF/DWARF & source lookup
│       ├── probes/          # Native CMSIS-DAP/ST-LINK, OpenOCD, pyOCD, GDB, router
│       ├── stream/          # Acquisition loop & 1,000 Hz write injector
│       ├── ai_engine/       # expr / LQR / MLP & external policy runtime
│       ├── http_bridge/     # Local HTTP + MCP dispatcher & hardware tests
│       └── *.qml            # Modular UI (Project, WaveView, PoseView, XyView, FftView...)
├── media/                   # Showcase screenshots
├── Makefile                 # build / run / test / clippy / desktop / bundle-linux
├── 开发日志/                # Dated implementation and test records (Chinese)
├── CHANGELOG.md             # Release history
└── HANDOVER.md              # Engineering notes, roadmap and validation baseline
```

Run the automated offline verification suite from `desktop/` (zero hardware required):

```bash
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo check --features probe-rs --all-targets
```

Hardware regression tests are marked `#[ignore]` and run explicitly on connected targets (for example `LIVEDEBUG_TEST_PROBE="jlink:" cargo test --locked -- --ignored real_hardware_nonreadonly_regression --nocapture`).

---

# ⭐ Star History

[![Star History Chart](https://api.star-history.com/svg?repos=Oxideeee/LiveDebug&type=Date)](https://star-history.com/#Oxideeee/LiveDebug&Date)

---

# Contributors

CHY maintains LiveDebug. Codex assisted with the Rust migration, native backends, packaging, modularization, and [AI collaboration guidelines](AGENTS.md); Gemini assisted with coordination, hardware regression, review, and maintenance.

---

# 📄 License

Released under the [MIT License](LICENSE).
