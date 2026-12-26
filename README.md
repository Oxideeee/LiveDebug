# LiveDebug v1.0.0

**English** · [简体中文](README_zh.md) · [Changelog](CHANGELOG.md) · [Releases](https://github.com/Oxideeee/LiveDebug/releases)

![Version](https://img.shields.io/badge/Version-v1.0.0-2878ce)
![Rust](https://img.shields.io/badge/Rust-stable-b7410e)
![Qt Quick](https://img.shields.io/badge/Qt_Quick-6.9-238636)
![C++17](https://img.shields.io/badge/C%2B%2B-17-00599c)
![Platform](https://img.shields.io/badge/Platform-Linux_x86__64_%7C_Win%2FmacOS_experimental-555)
![Probes](https://img.shields.io/badge/Probes-J--Link_%7C_CMSIS--DAP_%7C_ST--LINK-6750a4)
[![Stars](https://img.shields.io/github/stars/Oxideeee/LiveDebug)](https://github.com/Oxideeee/LiveDebug/stargazers)
[![License MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

Watch variables on a running microcontroller, inspect a transient and replay the same recording as a 3D pose. LiveDebug is a standalone desktop application built with Rust, Qt Quick 6.9 and C++17.

![Live waveforms, HUD capsule and translucent side drawer over the organic aura](media/showcase_wave.png)

## Quick start · Linux x86_64

**Linux x86_64 is officially supported.** The bundle includes Qt and uses the host’s glibc, C++ runtime and display stack. Windows and macOS are experimental at source level only. Neither has a prebuilt installer or hardware verification.

### Run the bundle

With `LiveDebug-1.0.0-linux-x86_64.tar.gz` from the release or a local build, run these commands in the directory containing the archive.

```sh
tar -xzf LiveDebug-1.0.0-linux-x86_64.tar.gz
cd LiveDebug-1.0.0-linux-x86_64
./LiveDebug
```

Optionally run `./install.sh` to add **Live Debug** to your desktop menu. The shortcut points into the extracted folder, so keep it in place. Only the shortcut helper needs Python 3.

### Build from source

Install stable Rust with Cargo, a C++17 compiler, Make, pkg-config, libudev development headers and a Qt 6.9 development kit with Quick, QML and Quick Controls. See the [Ubuntu 24.04 dependency list](desktop/ci/ci.yml.example) (copy to `.github/workflows/ci.yml` to enable GitHub Actions). If `qmake6` is missing or selects another Qt, set `QMAKE` to the absolute path of Qt 6.9’s `qmake`. From the repository root, run

```sh
make build
./desktop/run.sh
```

- `make build` includes `probe-rs`. Use `LIVEDEBUG_NO_PROBE_RS=1 ./desktop/run.sh` to build and run without it.
- `LIVEDEBUG_REBUILD=1 ./desktop/run.sh` forces a Cargo build before launch, useful after a source update.
- `make desktop` installs the user launcher with Python 3. `make uninstall-desktop` removes it. `make bundle-linux` creates the archive in `dist/`.

### Allow USB access without root

Run this once from the repository root. In the extracted bundle, replace `desktop/udev/` with `udev/`.

```sh
sudo cp desktop/udev/99-livedebug-probes.rules /etc/udev/rules.d/ &&
sudo udevadm control --reload-rules &&
sudo udevadm trigger
```

Reconnect the probe. The [uaccess rules](desktop/udev/99-livedebug-probes.rules) cover J-Link, listed ST-LINK/V2, V2-1 and V3 devices, ARM DAPLink and Horco CMSIS-DAP. Open the ELF matching the flashed firmware, select the target and probe, then add a variable to the waveform view.

## From symbols to signals

- **Live debugging** · Resolve ELF symbols and DWARF types and jump to variable definitions. Inspect CMSIS-SVD registers, browse memory in hex, decode HardFaults and view RTT output.
- **Probe backends** · Linux supports native CMSIS-DAP v2 Bulk and ST-LINK USB Bulk. Other options include J-Link HSS and SWD, OpenOCD 0.12, pyOCD, GDB Server and `probe-rs`. Install the vendor library or external server required by your backend separately.
- **Oscilloscope** · L1/L2 mipmaps preserve peaks when zooming out without discarding the original samples. Measure with A/B rulers, fit curves, inspect FFT spectra, plot XY traces and replay recordings.

### 3D pose

Drive a GPU-rendered cube with live orientation data, or stream in a 3MF model. The XYZ axes show how the object is oriented.

![GPU pose cube with XYZ axes, HUD and drawer](media/showcase_pose.png)

### Appearance

Use the T3-style two-color picker to tune the theme and organic aura behind the glass drawer and compact HUD.

![Theme and Appearance with two color controls](media/showcase_settings.png)

### AI Debug Bridge

Connect local tools over HTTP or MCP. Preview `expr`, LQR and MLP outputs in shadow mode before explicitly unlocking target writes. Output limits, a watchdog and an emergency stop guard the control loop.

![AI Debug Bridge showing HTTP and MCP interfaces](media/showcase_ai.png)

The `write` injector runs on the probe thread at 1,000 Hz by default (maximum 2,000 Hz). **Offline simulation** during recording with a 120 ms Qt UI stall reached 999.89 Hz, with a 1.051 ms P95 interval, 1.067 ms maximum and zero late ticks. Real-hardware 1,000 Hz write results on all three probes are listed below.

## Read-only hardware benchmarks

Linux x86_64, in Hz per complete read of the indicated channel set. Each channel is 4 bytes. These results depend on the probe, firmware and address layout. **SEGGER J-Link** (SAM-ICE #29734569, STM32F407IG) sustained approximately **2,279–2,348 Hz** over SWD.

### Horco CMSIS-DAP (`faed:4873`)

| Channels | Native v2 Bulk + URB pipeline | CubeIDE OpenOCD 0.12 (`usb_bulk` + `_ld_p`) |
|:---|---:|---:|
| 1 × 4 B | 11,453.2 | 8,343.7 |
| 4 contiguous | 9,430.1 | 6,532.1 |
| 16 contiguous | 3,879.5 | 3,473.4 |
| 64 contiguous | 1,702.7 | 1,670.2 |
| 4 dispersed | 6,410.4 | 2,289.8 |
| 16 dispersed | 2,457.5 | 629.8 |

### ST-LINK/V2 (`0483:3748`, `V2J46S7`)

| Channels | Native synchronous USB Bulk | `ST-LINK_gdbserver` |
|:---|---:|---:|
| 1 × 4 B | 5,930.0 | 3,538.1 |
| 4 contiguous | 4,374.4 | 2,901.9 |
| 16 contiguous | 1,973.3 | 1,474.5 |
| 64 contiguous | 611.1 | 553.2 |
| 4 dispersed | 1,502.7 | 927.3 |
| 16 dispersed | 373.9 | 229.5 |

OpenOCD 0.12 with `stlink-dap.cfg` measured **2,649.6 Hz** for one 4-byte channel.

### Non-read-only hardware regression (`STM32F407IG`, `float livedebug`)

500 ms sine injection at 1,000 Hz while sampling with zero GUI polling, followed by emergency-stop safe-value restore (`0.0`), core halt/resume, hardware reset (run), and SRAM RTT control-block scan:

| Probe | Readback | 1,000 Hz write (500 ms) | P95 / Max dt | Late / Sat | Halt → Resume | Reset (run) |
|:---|:---:|---:|---:|:---:|:---|:---|
| SEGGER J-Link (`SAM-ICE #29734569`) | Exact | 1,000.37 Hz (502) | 1.247 / 1.410 ms | 0 / 0 | OK (`Δ=51`) | OK (`Δ=50`) |
| Horco CMSIS-DAP (`faed:4873`, native v2 Bulk) | Exact | 1,000.01 Hz (502) | 1.056 / 1.382 ms | 0 / 0 | OK (`Δ=50`) | OK (`Δ=50`) |
| ST-LINK/V2 (`0483:3748` `V2J46S7`, native Bulk) | Exact | 1,001.16 Hz (503) | 1.226 / 1.368 ms | 0 / 0 | OK (`Δ=51`) | OK (`Δ=51`) |

All three probes returned gracefully when scanning SRAM without a `_SEGGER_RTT` control block; live bidirectional RTT data transfer awaits an RTT-enabled firmware target. See [release notes](CHANGELOG.md) and [handover](HANDOVER.md).

## Repository layout

```text
assets/
desktop/
├── Cargo.toml
├── Cargo.lock
├── build.rs
├── ci/ci.yml.example
├── src/
│   ├── main.rs
│   ├── code.rs
│   ├── dwarf.rs
│   ├── symbols.rs
│   ├── Main.qml
│   ├── view.cpp
│   ├── view.h
│   ├── probes/
│   └── stream/
├── udev/
├── install_desktop.py
├── package_linux.sh
└── run.sh
media/
Makefile
```

The former Python/PySide6 application is preserved at the annotated tag [v0.2.2-python](https://github.com/Oxideeee/LiveDebug/tree/v0.2.2-python) (`a945912`).

## Contributors and license

**CHY** maintains LiveDebug. **Codex** and **Gemini** assisted with development. See the [contribution guidelines](AGENTS.md) and [MIT license](LICENSE).
