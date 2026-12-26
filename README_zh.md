<h1 align="center">
  <a href="https://github.com/Oxideeee/LiveDebug/releases">
    <img src="assets/icon.png" width="144" height="144" alt="LiveDebug Logo" /><br>
  </a>
</h1>

<p align="center">
  <a href="README.md">English</a> |
  <b>简体中文</b> |
  <a href="#-快速安装">快速安装</a> |
  <a href="#-界面预览">界面预览</a> |
  <a href="#-核心特性">核心特性</a> |
  <a href="https://github.com/Oxideeee/LiveDebug/issues">问题反馈</a>
</p>

<div align="center">

[![Python](https://img.shields.io/badge/Python-3.9%2B-3776AB?style=flat-square&logo=python&logoColor=white)](pyproject.toml)
[![PySide6](https://img.shields.io/badge/UI-PySide6%20M3%20Glass-41CD52?style=flat-square&logo=qt&logoColor=white)](pyproject.toml)
[![OpenGL](https://img.shields.io/badge/3D-OpenGL%203.3%20MSAA-5586A4?style=flat-square&logo=opengl&logoColor=white)](live_debug/qt_pose.py)
[![Platform](https://img.shields.io/badge/Platform-Linux%20%7C%20Windows%20x64-2563EB?style=flat-square)](#-快速安装)

</div>
<div align="center">

[![Version](https://img.shields.io/badge/Version-v0.2.2-0EA5E9?style=flat-square)](https://github.com/Oxideeee/LiveDebug/releases)
[![Probes](https://img.shields.io/badge/Probes-J--Link%20%C2%B7%20CMSIS--DAP%20%C2%B7%20ST--Link%20%C2%B7%20probe--rs%20%C2%B7%20OpenOCD-14B8A6?style=flat-square)](#-多探针与工程工作区)
[![GitHub Stars](https://img.shields.io/github/stars/Oxideeee/LiveDebug?style=flat-square&logo=github&color=F59E0B)](https://github.com/Oxideeee/LiveDebug/stargazers)
[![License](https://img.shields.io/badge/License-MIT-6366F1?style=flat-square)](LICENSE)

</div>

# LiveDebug

**LiveDebug**（包名 `live-debug`）是一款适配 **Linux** 与 **Windows** 的嵌入式免改固件实时变量调试器、高频示波器与 GPU 加速 3D 姿态可视化桌面工具。直接解析 `.elf` / `.axf` 的 DWARF 符号布局，通过 SWD 探针（`J-Link`、`CMSIS-DAP`、`ST-Link`、`probe-rs`、`OpenOCD`、`pyOCD`、`GDB Server`）实时读写芯片 RAM；无真机时亦可启用内置 `MockBackend` 完整体验。

**[快速安装](#-快速安装)** · **[操作速查](#%EF%B8%8F-操作速查)** · **[目录与测试](#-目录结构与测试)**

觉得好用的话，欢迎点亮右上角 Star 支持持续更新！

---

# 🌠 界面预览

**实时波形示波器 & 悬浮毛玻璃胶囊 — 支持多级结构体/指针展开、就地改写 RAM 与中键固定时间标尺。**

![Waveform and HUD Showcase](media/showcase_wave.png)

**GPU 加速 3D 姿态与模型联动 — OpenGL 3.3 Core + 4× MSAA 渲染 `.3mf` / `.stl` 模型、轨迹跟踪与暂停检查。**

![3D Pose Showcase](media/showcase_pose.png)

**Material Design 3 渐变毛玻璃工作区 — 内置 12 套深浅主题、自定义桌面背景与实时同步模糊透视。**

![Settings and Theme Showcase](media/showcase_settings.png)

---

# 🌟 核心特性

## 免改固件 ELF / DWARF 变量调试

- 🔍 **符号模糊检索与无限展开**：`Ctrl+K` 检索 `.symtab` / DWARF 符号，支持结构体、联合体、数组及**多级指针动态追踪**（`p->member`、`*p`、`**pp`、`p[i]`，内置循环引用与空指针/外设地址防护）。
- 🧩 **位域、枚举与多进制缩放**：兼容 DWARF2–5 位域与枚举解码；右键切换 `自动 / Dec / Hex / Bin / ASCII / Q15 / Q24 / Q31`，波形纵轴与历史表同步无损缩放。
- ✏️ **行内安全改写 RAM**：双击变量数值即可原地写入十进制、`0x`、`0b`、枚举名或向量；位域字段自动执行 Read-Modify-Write 不误伤同字其它控制位。
- 🔄 **ELF 自动热重载与源码定义定位**：监听固件重编译防抖重载，按变量名无缝迁移动态地址与结构体偏移并保留采样历史；同时解析 DWARF 变量声明源文件与行号（`DW_AT_decl_file` / `DW_AT_decl_line`），在变量索引悬浮提示及 AI 查询中直达源码定义。

## 高频实时示波器与分析

- ⚡ **2000+ Hz 稳定采集**：支持 `0.10–5000 ms` 周期调度，自动适配 `J-Link HSS` 硬件缓冲与连续地址块合并 SWD 轮询，状态栏实时反馈实测采样率与跳拍诊断。
- 📈 **百万点流畅渲染**：NumPy 环形缓冲 + 多级 Min/Max 金字塔实现 `O(log N)` 切窗抽稀，支持 `阶跃 / 折线 / 散点`、`1–4` 联动子图与单通道 `0–1` 归一化。
- 📐 **A/B 双标尺、拟合与频谱**：测量 `Δt`、`1/Δt`、`B - A`、`RMS / 均值 / 峰峰值`，支持 8 模型时间函数拟合、区间 FFT 频谱与实时 `XY` 相平面图。
- 📁 **无损导出与离线回放**：导出微秒级原始时间戳 CSV，或导入外部 `.csv` / `.tsv` 日志直接进入时光机回放。

## 3D 姿态与时光机双向回放

- 🧊 **最多 10 个独立 3D 物体**：支持内置几何体与 `.3mf` / `.stl` 模型（自动解析材质与多色分色），可绑定四元数、欧拉角或 `3×3` / `4×4` 矩阵与视角跟随。
- ⏱️ **波形 ↔ 3D 时光机同步**：按 `Space` 或点击暂停执行真 MCU 内核停机并弹出回放栏；拖动时间轴同步驱动 3D / XY / HUD 历史值，或点击 / `Alt+左键` 拖拽 3D 轨迹反向定位波形时刻。

## CMSIS-SVD、内存监视与 HardFault 诊断

- 📟 **CMSIS-SVD 外设寄存器视图**：自动扫描本机 STM32CubeIDE / Ozone `.svd` 并匹配芯片型号，默认跳过 `WO` 与带 `readAction` 读副作用寄存器，支持差异高亮与位域 RMW 写入。
- 🧱 **原始 Memory Hex Dump**：支持 `8 / 16 / 32-bit` 小端查看、符号/`*ptr` 快速跳转、ASCII 对照、变动高亮、双击写回及 `.bin` / `.txt` 导出。
- 🩺 **Cortex-M HardFault 一键诊断**：瞬停读取 `CFSR` / `HFSR` / `MMFAR` / `BFAR` 与 `MSP`/`PSP` 异常栈帧（自动识别 FPU 与 `STKALIGN`），结合 DWARF `.debug_line` 精准反解出错源码行。

## 多探针、SEGGER RTT 与工作区

- 🔌 **多探针统一调度**：支持 `SEGGER J-Link`、`CMSIS-DAP / DAPLink`、`ST-Link`、`probe-rs`、`OpenOCD`、`pyOCD` 与远程 `GDB Server`，一键扫描接入探针与便携式 `.livedebug` 多工程档案。
- 📡 **全探针兼容 SEGGER RTT**：双栈自动适配 **J-Link 原生硬件 RTT** 与 **SWD 通用 `_SEGGER_RTT` 环形缓冲区**（`ST-Link` / `CMSIS-DAP` / `OpenOCD` / `pyOCD` 无需 J-Link 亦可运行），提供 ANSI 彩色终端、历史命令下行交互，并支持 **JustFloat** / **定长二进制帧流**直接入图（`rtt.ch*`）。
- 🤖 **本地 AI / MCP 调试接口与闭环控制引擎**：提供严格仅监听 `127.0.0.1` 的 HTTP + MCP 双模网桥（支持 `python -m live_debug.mcp` stdio 与 Streamable HTTP `/mcp`），内置 18 个 `ld_*` 工具，支持 AI 查询变量/源码位置/FFT 统计/SVD 外设/HardFault 现场、编排波形与 3D 视图、注入内建正弦/方波/AST 安全表达式/LQR/`.npz` MLP，并通过单次往返端点 **`POST /controller/step`** 对接外部 PyTorch/ONNX 神经网络；采用 **方案 X** 安全策略（默认仅只读与 `shadow` 虚拟影子曲线对比，显式解锁写入后方允许写 RAM/控制内核，并带 `[min, max]` 硬限幅、看门狗超时自动降级与一键急停）。
- 🪟 **多窗口 M3 桌面**：支持边缘贴靠分屏、12 套精选主题、自定义模糊桌面背景与启动静默检查更新。

---

# 📊 实机性能基准

测试平台：**`STM32F407IG`**（`Linux x86_64`，USB 12 Mbps 全速，`PollPacer` + 连续地址块 32 位合并读，全程零误码）：

| 实测指标 | `Horco CMSIS-DAP` (`OpenOCD`)<br>4 MHz / **8 MHz** | `ST-Link V2` (`ST-LINK_gdbserver`)<br>**4 MHz** *(OpenOCD 4 MHz)* | `SEGGER J-Link V9.70` (`JLinkBackend`)<br>4 MHz / **12 MHz** |
| :--- | :--- | :--- | :--- |
| **连接耗时** | `0.05 s` | **`0.11 s`** *(0.56 s)* | `0.10 s` / **`0.09 s`** |
| **1ch 4B 单次读极限** | `3,359 Hz` / **`4,718 Hz`** | **`3,554 Hz`** *(2,498 Hz)* | `4,281 Hz` / **`5,369 Hz`** |
| **1ch 延迟 (`p50` / `p99`)** | `0.28 / 0.45` / **`0.20 / 0.35 ms`** | **`0.26 / 0.47 ms`** | `0.22 / 0.34` / **`0.17 / 0.29 ms`** |
| **4ch 16B 连续合并** | `2,138 Hz` / **`3,556 Hz`** (`55.6 KiB/s`) | **`2,819 Hz`** (`44.0 KiB/s`) | `3,568 Hz` / **`4,486 Hz`** (`70.1 KiB/s`) |
| **16ch 64B 连续合并** | `983 Hz` / **`1,467 Hz`** (`91.7 KiB/s`) | **`1,506 Hz`** (`94.2 KiB/s`) | `1,823 Hz` / **`2,549 Hz`** (`159.3 KiB/s`) |
| **64ch 256B 连续合并** | `309 Hz` / **`511 Hz`** (`127.8 KiB/s`) | **`554 Hz`** (`138.4 KiB/s`) | `677 Hz` / **`1,017 Hz`** (`254.2 KiB/s`) |
| **4ch / 16ch 分散块** *(4 / 16 独立块)* | **`1,260`** / **`333 Hz`** *(8 MHz)* | **`898`** / **`223 Hz`** | **`1,369`** / **`343 Hz`** *(12 MHz)* |
| **1000 / 2000 Hz 闭环稳采** *(4ch 合并)* | **`1000 / 2000 Hz`** (`skips=0`, 8 MHz) | **`1000 / 2000 Hz`** (`skips=0`) | **`1000 / 2000 Hz`** (`skips=0`) |
| **硬件 HSS** | — | — | `996 Hz` (`glitch=0`, V9.70 硬件上限 `1 kHz`) |

表中 HSS 数据来自单通道测试。后续四通道实测出现时间戳跳变，同一 HSS 会话累计异常达到 5 次时，LiveDebug 会丢弃触发回退的批次并切换到 SWD 轮询。详见[实测记录](HANDOVER.md#rust-bench)。

> **块合并优化收益**：相邻结构体/数组合并为单次 SWD 读取后，三款探针的 4 通道与 16 通道采集频率相比分散块均提升 **2.8×–4.4×**；J-Link V9.70 在目标频率超过 `1050 Hz` 时会自动旁路 `HSS` 切换 SWD 块合并轮询。

---

# 📦 快速安装

## 系统适配状态

| 操作系统 | 适配状态 | 支持的安装方式 |
| :--- | :---: | :--- |
| **Linux (x86_64 / ARM64)** | 已适配 | 图形/终端安装向导、`pip`、应用菜单快捷方式、PyInstaller 单文件 |
| **Windows 10 / 11 (64 位)** | 已适配 | 零依赖 WinForms 图形向导、Python 安装向导、`pip`、PyInstaller / Inno Setup |
| **macOS (Apple Silicon / Intel)** | 暂无 | **暂无**（暂未做适配） |
| **其他系统（FreeBSD 等）** | 暂无 | **暂无**（暂未做适配） |

<details>
<summary><b>基础依赖与真机驱动说明</b></summary>

- **Python**：`>= 3.9`（需 64 位）；核心依赖：`PySide6>=6.5`、`numpy>=1.24`、`scipy>=1.10`、`pyelftools>=0.30`。
- **SEGGER J-Link**：连接 J-Link 真机前需安装官方 [J-Link Software Pack](https://www.segger.com/downloads/jlink/)（提供 `JLink_x64.dll` / `libjlinkarm.so`）并安装 `pylink-square`（`pip install -e ".[jlink]"`）；程序会自动检索注册表、`PATH`、各盘符与 STM32CubeIDE 目录，也可通过环境变量 `JLINK_LIB_PATH` 指定。
- **CMSIS-DAP / ST-Link / OpenOCD / probe-rs**：可选 `pyocd>=0.36`（`pip install -e ".[probes]"`），或直接复用本机/STM32CubeIDE 的 `openocd`、`ST-LINK_gdbserver`、`probe-rs` CLI。

</details>

## Windows（Windows 10 / 11 64 位）

**方式 A：图形安装向导（推荐，免预装 Git / Python）**

在 PowerShell 中执行以下一行命令即可启动图形安装器（自动检测/通过 `winget` 安装 64 位 Python 3.12、**默认启用清华 PyPI 镜像加速且失败自动回退官方源**、实时流式显示下载日志并创建桌面快捷方式与卸载脚本）：

```powershell
irm https://raw.githubusercontent.com/Oxideeee/LiveDebug/main/installer/Install-LiveDebug.ps1 | iex
```

若已下载仓库压缩包，解压后直接双击根目录 **`Install-LiveDebug.bat`** 即可。

**方式 B：Python 向导 / 命令行安装**

```powershell
# 图形向导（默认勾选国内镜像，支持 --no-mirror 或 --index-url）
python install_wizard.py

# 静默安装到 D:\LiveDebug
python install_wizard.py --prefix D:\LiveDebug --yes

# 手动克隆安装
git clone https://github.com/Oxideeee/LiveDebug.git
cd LiveDebug
pip install -e ".[jlink]"
python main.py
```

<details>
<summary><b>打包独立 .exe 或 Inno Setup 安装包（Windows）</b></summary>

```powershell
pip install -e ".[jlink,app]"

# 便携单文件 -> dist\live-debug.exe
pyinstaller packaging/live_debug.spec

# 目录版 + Inno Setup 6 安装包 -> dist\installer\
$env:LIVE_DEBUG_ONEDIR = "1"
pyinstaller --noconfirm packaging/live_debug.spec
iscc packaging/windows_installer.iss
```

</details>

## Linux（x86_64 / ARM64）

```bash
git clone https://github.com/Oxideeee/LiveDebug.git
cd LiveDebug

# 方式 A：图形/终端安装向导（自选目录、创建独立 .venv 与桌面菜单）
python3 install_wizard.py
# 或非交互安装：python3 install_wizard.py --prefix ~/Apps/LiveDebug --yes

# 方式 B：直接 pip 安装
pip install -e ".[all]"    # 完整 J-Link + pyOCD 多探针支持（或按需 ".[jlink]" / "."）
live-debug                 # 或 python3 main.py

# 方式 C：应用菜单快捷方式与单文件打包
make desktop               # 卸载：make uninstall-desktop
make app                   # PyInstaller 输出 dist/live-debug
```

## Rust / Qt Quick 桌面版

Linux 安装 Rust 和 Qt 6.9 开发工具后，在仓库根目录运行 `./desktop/run.sh`。首次启动自动构建，之后复用 release 程序。设置 `LIVEDEBUG_NO_PROBE_RS=1` 可禁用 probe-rs，设置 `LIVEDEBUG_REBUILD=1` 可强制再次调用 Cargo。

- 执行 `make desktop-rust` 将 **Live Debug (Rust)** 加入应用菜单，执行 `make uninstall-desktop-rust` 移除。
- 在 Linux x86_64 上执行 `make bundle-linux`，压缩包和 SHA-256 校验文件会生成到 `dist/`。解压后运行 `./LiveDebug`，也可用 `./install.sh`（需要 Python 3）安装菜单入口。请保留解压目录。包内包含 Qt，使用宿主机的 C/C++ 运行库、显示驱动和系统服务。
- 已适配 Windows 路径及 Windows/macOS 的 J-Link 动态库查找。Windows 和 macOS 暂无 Rust 桌面版安装包，尚未在这两个平台验证启动或实机调试。

## 可选 Rust 加速

常规安装无需 Rust。使用 LiveDebug 所在的 Python 环境，在完整源码仓库根目录安装扩展后重启应用。源码构建需要 Rust 工具链（含 Cargo）和本地链接器。已验证 Linux x86_64，Windows 原生扩展仍待实测。

```bash
python -m pip install ./native --config-settings="build-args=--locked"
python -c "from live_debug.native import status; print(status)"
```

输出 `native` 表示扩展已加载。它加速 ELF/DWARF 解析、静态采样解码与密集波形抽稀。未安装、接口不兼容或启动前设置 `LIVEDEBUG_NATIVE=0` 时自动使用 Python。应用自更新不会重新编译扩展，必要时重新执行安装命令。可运行 `python -m benchmarks.bench_native --elf firmware.elf --render` 比较两条路径的耗时，详见[实测记录](HANDOVER.md#rust-bench)。

<details>
<summary>实验性 probe-rs USB 直连</summary>

常规探针驱动不变。要启用直连，请安装含 `probe-rs` 的扩展（Linux 构建还需要 `pkg-config` 和 libudev 开发包）。

```bash
python -m pip install ./native --config-settings="build-args=--features=probe-rs --locked"
```

启动前设置 `LIVEDEBUG_PROBE_RS=native` 并选择 **probe-rs**。支持 SWD、Cortex-M 内核 0。单探针可留空，多探针使用 `VID:PID:SERIAL` 指定，远程 `host:port` 仍走 GDB。直连失败时不会自动改用其他驱动。取消该环境变量即可恢复默认路径。

**注意**：probe-rs 连接或释放会话时可能短暂停核、清除硬件断点。请勿与其他调试器共用，也请勿用于要求持续运行的目标。当前直连仅通过离线验证。

</details>

## 软件更新

- **内置自动更新**：每次启动后台静默检测 `Oxideeee/LiveDebug`，仅发现新版时弹窗提示一键升级；也可在 `⚙ 设置 -> 采集与存储 -> 立即检查更新` 手动触发。
- **Git 手动更新**：`git pull --ff-only origin main`

---

# ⌨️ 操作速查

| 区域 | 操作 | 作用 |
| :--- | :--- | :--- |
| **全局快捷键** | `Ctrl+K` / `Ctrl+L` / `Space` | 打开变量索引 / 展开收起日志抽屉 / 内核级暂停或恢复 |
| **顶栏控制区** | 目标胶囊 / `+` / `复位 ▾` / `故障诊断` / `AI 接口` | 切换探针与工程、增删组件、Reset Run/Halt、HardFault 诊断或开启本地 AI/MCP 网桥 |
| **变量胶囊** | 拖动 `⋮⋮` / 双击标题栏 | 移动胶囊位置 / 恢复默认左上角 |
| **变量胶囊** | 拖行排序 / 双击数值 / 右键菜单 | 调整顺序 / 就地写入 / 切换进制与 Q-format、跳转内存、3D 绑定 |
| **波形画布** | 左拖 / 滚轮 / 中键 / `Alt+左键` | 平移 / 缩放 / 固定时间标尺 / 拖动时光机游标同步全视图 |
| **3D 画布** | 左拖 / 右拖 / 滚轮 / 点击轨迹 | 旋转 / 平移 / 缩放 / 反向定位波形至该轨迹点精准时刻 |

---

# 📁 目录结构与测试

```text
LiveDebug/
├── main.py                  # 免安装直接启动入口（自动检测 PySide6 环境）
├── install_wizard.py        # 跨平台图形/终端安装向导
├── Install-LiveDebug.bat    # Windows 一键启动图形安装器入口
├── installer/               # Windows 零依赖 PowerShell WinForms 安装器
├── live_debug/              # 核心源码包（PySide6、DWARF、多探针、OpenGL、SVD、Fault）
├── native/                  # 可选 Rust 扩展（PyO3、gimli、probe-rs）
├── packaging/               # PyInstaller .spec、Inno Setup .iss 与发布工作流模板
├── assets/                  # 应用图标 (svg / png / ico) 与矢量控件资源
└── tests/                   # 单元测试与无头 PySide6 集成测试
```

运行完整自动化测试套件（自动启用 Mock 模式，无需连接真实硬件）：

```bash
QT_QPA_PLATFORM=offscreen python -m unittest discover -s tests -v
```

---

# 贡献者

CHY 维护 LiveDebug，Codex 协助开发了 Rust 扩展并编写了 [AI 协作规范](AGENTS.md)，Gemini 协助完成了仓库迁移与相关维护。

---

# 📄 开源许可

本项目采用 [MIT License](LICENSE) 开源。`live_debug/vendor/` 中内置的纯 Python 回退库保留各自原始许可证：[LICENSE.pyelftools](live_debug/vendor/LICENSE.pyelftools)（Public Domain / Unlicense）与 [LICENSE.pylink.md](live_debug/vendor/LICENSE.pylink.md)（Apache License 2.0）。

### 实验性 Qt Quick 波形预览

运行 `python -m live_debug.qml_preview` 查看演示数据，或用
`python -m live_debug.qml_preview capture.csv --channel 1` 查看 Index、Time
之后的第一个数据列。顶部滑块缩放，底部滑块平移。空值会被跳过，相邻有效点连线。
预览使用可选 Rust 扩展或 NumPy，全程离线，不连接探针。原桌面启动方式保持不变。

### 独立 Rust + Qt Quick 预览（Linux）

运行 `./desktop/run.sh` 查看演示通道，或运行 `./desktop/run.sh capture.csv`
加载 LiveDebug 数值导出文件。下拉框切换通道，悬停查看采样值，滚轮缩放、拖动平移。
文件整体载入内存，跳过空单元格并连接相邻有效点。独立程序不依赖 Python，不连接硬件。

需要 Rust/Cargo、C++17 编译器、Qt 6.5+ 开发工具及 Quick、Quick Controls、Layouts、Qt Quick Dialogs、Qt Concurrent 和资源编译器 rcc。
可用 `QMAKE` 指定 Qt 6 qmake 路径。无桌面时运行
`QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software ./desktop/run.sh --smoke` 验证绘制。

独立查看器支持最多四路波形叠加，各路纵轴独立缩放。右键固定时间标记，
移动鼠标查看时间差。点击 1× 可重置视窗并清除标记。

运行 `./desktop/run.sh --live-demo` 查看实时模拟信号。停止保留最近十秒画面，
运行重新采集。仅显式传入 `--swd=STM32F407IG,VID:PID:SERIAL,0x20000000`
才启用实验性 probe-rs 后端。地址可用逗号分隔，支持读取 1–64 个对齐的 SRAM
无符号 32 位字，SWD 时钟设为 4 MHz。仅供空闲测试板使用，尚待真机验证。

通过 `./desktop/run.sh project/UserCtl.livedebug` 离线浏览工程（路径可替换）。
预览会解析工程中的 ELF 路径，列出监视项、全局及弱符号和已保存窗口。
也可直接打开 ELF 或 AXF。此视图不会连接探针或修改工程。

在 ELF 符号页选择元素类型并添加监视项，在监视页可移除条目。
“另存副本”在原目录创建编号 .livedebug 文件，不覆盖已有文件。
自动预选可识别的 DWARF 标量类型。勾选“成员”可搜索静态成员和数组元素。橙色地址表示与当前 ELF 不一致，悬停查看新地址。

运行 `./desktop/run.sh --monitor=demo project/UserCtl.livedebug` 模拟工程监视项。
确认 ELF 与运行固件一致后，可用 VID:PID:SERIAL 替换 demo，启用实验性 probe-rs
读取 STM32F407IG 主 SRAM。程序按当前 ELF 重定位，拒绝不兼容的布局。
数组一次读取后拆为独立通道，总计最多 64 路。

Linux 下使用 `./desktop/run.sh --monitor=jlink:序列号 capture.livedebug`，
将序列号替换为 USB 数字序列号。该入口使用本机
`/opt/SEGGER/JLink/libjlinkarm.so`，按 4 MHz SWD 只读采集 STM32F407IG，
不额外插入延时。Hz 统计最近一秒的采样次数，含重复值。连接前请确认 ELF 与板上固件一致。

“窗口”页支持预览工程布局。拖动标题可浮动或贴边吸附，双击切换全屏，
拖动右下角调整尺寸。顶部窗口按钮可恢复最小化面板。另存副本会保存布局。
此离线编辑页展示窗口配置，尚未嵌入实时波形或 3D 渲染。

工程监视命令添加 `--workspace` 即可使用已保存的工作区，例如
`./desktop/run.sh --workspace --monitor=demo project/UserCtl.livedebug`。
点击顶部窗口按钮可恢复最小化的姿态面板。悬停波形可同步查看 wxyz 四元数立方体。
本次采集的监视列表在启动时确定。

姿态窗口支持最多十个实心或线框立方体，可绑定 wxyz 四元数、角度制滚转/偏航/俯仰、
行主序 3×3 或 4×4 矩阵及位移通道。拖动旋转视角，滚轮缩放。文件模型支持二进制或 ASCII STL，以及主模型内的 3MF 网格和组件变换。暂不支持跨文件组件与材质颜色。

实时姿态窗口可选择跟随对象及其朝向。运动轨迹与波形游标时间同步，
按工程配置最多回看 60 秒。另存副本可保留视角和跟随设置。

### Rust 工作区录制与回放

用 `desktop/run.sh --workspace --monitor=demo --record=capture.csv example.livedebug` 将工作区收到的采样写入新文件。模拟数据保留模拟标记。用 `desktop/run.sh --replay=capture.csv example.livedebug` 离线播放、暂停或拖动定位，波形与姿态共用时间轴。CSV 前两列为 Index 和以秒为单位的 Time，其后为数值通道。

Rust 工作区在采集和回放时可切换到监视页查看当前时刻的值。悬停数组预览可查看全部分量。每行可选择自动、十进制、十六进制、二进制、ASCII 或 Q15/Q24/Q31，另存工程副本可保留显示设置。增删监视项在下次启动采集时生效。

Rust 工作区波形可用滚轮围绕鼠标位置缩放，拖动平移，按住 Alt 拖动定位。中键增删时间标记，按住 Shift 拖动标记。右键可放置或交换 A/B 标尺、从标记开始回放或重置视角。另存工程副本可保留时间窗口，标记仅在当前会话有效。

右键点击 Rust 工作区波形，可选择阶跃、折线或散点绘制，并管理最多四个上下排列的子图。可把变量分配到鼠标所在子图，均分变量，或只从当前窗口移除变量。数组分量一起移动。另存副本可保留这些设置。

右键波形打开纵轴菜单。同一子图的通道共用量程，可选当前视窗、全局采集范围或锁定上下限。可按变量或对全部通道做 0–1 归一化，另存工程副本保留设置。监视值和 CSV 原始数据不受影响。

工作区波形默认显示完整工程数组的欧氏模长。右键选择“展开数组分量”可在当前窗口查看各分量。整数 Q 格式会同步缩放波形及其历史值。CSV、监视表分量和三维绑定仍使用原始采样。

在 Rust 工作区波形窗口点击 A/B 标尺，拖动标记即可查看各曲线的端点读数、有符号差值、均值、均方根、峰峰值、最小值、最大值及点数。右键波形可复制制表符分隔的统计表。区间没有采样点时使用有效端点读数计算。

Rust 实时工作区保留至少十秒原始数据，更早的样本在内存中压缩归档。右键重置视角可查看整次采集，选择“跟随最新 10 秒”可恢复滚动。区间跨越归档段时，边界处的测量为估算值。重新启动采集会清空历史，需要逐点数据时请启用 CSV 录制。

在工作区波形放置 A/B 标尺后点击 FFT，可对比各通道频谱。支持 Hann、Hamming、Blackman 和矩形窗，可切换去直流、dB、峰值标注及自动、完整或自定义频段。至少需要 8 个有效采样点。含压缩归档的频谱为估算结果。

在实时或回放工作区点击 **＋ FFT** 新建滚动频谱。通过“频谱配置”选择监视通道、0.2–60 秒时间窗、窗函数、去直流、dB、峰值标注及频率范围。回放时分析截至播放位置的数据。另存工程副本可保留新增窗口和配置。还原布局会撤销未保存的新增窗口与配置。

在实时或回放工作区点击 **＋ XY** 添加相图。在 XY 侧栏选择已采集的 X、Y 通道，可调整轨迹时长（0.2–600 秒）、颜色和等比例显示，或锁定坐标范围。Y 按 X 的采样时刻插值。另存工程副本可保留配置。

Rust ELF 符号页支持局部静态对象。可勾选“仅静态”或搜索源文件名，悬停查看可用的声明位置。同名静态变量可按源文件和行号选择。重新链接后，LiveDebug 会按保存的声明位置在当前 ELF 中查找地址。若声明位置变化，请删除后重新添加该监视项。无法区分的同名项仍禁止添加。真机读取仍需通过 SRAM 范围校验。

在 Rust 符号页或监视列表点击 **源码**，可预览本机源码并复制文件路径和行号。箭头标记 ELF 记录的声明行。预览读取磁盘上的当前文件，编译后编辑源码可能导致行号偏移。仅支持绝对路径和不超过 4 MiB 的文本文件。

### Rust 离线 MCP 服务

在 MCP 客户端中选择 stdio，将命令设为 `desktop/run.sh` 的绝对路径，参数填 `["--mcp", "/绝对路径/工程.livedebug"]`。也可直接指定 ELF 或 AXF。服务只加载启动时的快照，重新编译后需重启。它不会打开图形界面、监听网络端口或连接探针。请确认可以向客户端披露符号名和源码路径。

- `ld_get_state` 返回保存的监视项、窗口和目标信息。工程中保存的地址可能已过期。
- `ld_search_symbols` 查询载入的 ELF。示例参数为 `{"query":"motor*","has_decl":true,"expand":true,"limit":20,"offset":0}`。支持星号和问号通配，方括号按数组下标原文匹配。每个符号最多展开 32 个已索引的直接成员。

此模式尚不支持实时采样值、写入或远程 HTTP 连接。

### Rust MCP 实时快照

用 `desktop/run.sh --mcp --monitor=demo project.livedebug` 启动模拟采集。如要使用空闲且兼容的 J-Link，请先关闭其他占用探针的程序，再将 `demo` 换为 `jlink:序列号`。服务启动后立即独立持续采集，工程需通过与桌面监视器相同的 ELF 和监视项校验。

新增工具 `ld_read_snapshot` 返回同一帧中的工程监视项。例如 `{"names":["uwTick"],"fresh":true}` 最多等待两秒获取下一帧。将 `fresh` 设为 false 可使用最近一帧，`include_watch` 设为 true 可包含全部监视项。请检查 `simulated` 标识以区分模拟数据。接口不支持任意地址读取和写入。关闭标准输入即可结束采集。

在 MCP 监视模式调用 `ld_analyze_wave`，例如 `{"vars":["uwTick"],"window_s":5,"fft_top_k":5,"points":32}`，可获取按显示格式换算的统计、斜率、频谱峰值和采样预览。数组名默认返回向量模长，添加 `"elements":true` 可展开全部元素，也可用 `v[1]` 单独选择。整数监视项的 Q1 至 Q62 格式将波形乘以 2⁻ᴺ。快照的 `values` 保留原始数值，`formatted` 按工程保存的格式显示。历史最多保留 60 秒或 65,536 帧，先到者为准。若窗口内有样本被淘汰，`truncated` 为 true。刚启动时可查看 `sample_count` 确认样本量。设 `fft_top_k` 为零可跳过 FFT。

离线和监视模式均支持 `ld_get_code_location`。传入 `{"addr":"0x08001951"}` 查询指令地址，传入 `{"func_name":"main"}` 忽略大小写搜索最多 20 个函数，传入 `{"var_name":"uwTick"}` 查询变量声明。返回值保留输入地址，定位时清除 Thumb 位。重名静态变量可用 `ld_search_symbols` 返回的限定名 `watch_name` 查询。结果来自启动时的 ELF，源码路径可能相对于编译目录。

MCP 监视模式下，调用 `ld_probe_control` 并传入 `{"action":"status"}`、`{"action":"stop_polling"}` 或 `{"action":"start_polling"}` 可查询状态、停止或启动主机轮询。停止后保留探针连接和波形历史，即使请求新帧，快照也只返回最近的缓存帧并标记 `cached:true`。重新启动时，首个新帧会清空旧历史并开启新时间轴。这些操作不会暂停、恢复或复位单片机。

在 Rust 波形窗口或工程窗口点击 **打开…** 或按 **Ctrl+O**，可在独立离线窗口中打开本地 `.livedebug`、`.elf` 或 `.axf` 文件。当前窗口的编辑和采集会话保留，新窗口不会自动连接探针。

在 Rust 工程窗口点击 **另存为…** 或按 **Ctrl+Shift+S**，可指定新工程文件名和保存位置。点击 **副本** 会在原目录生成自动编号的副本。两种方式都保留当前工程，不覆盖已有文件。另存为会按新目录调整 ELF、SVD 和 3D 模型引用，不复制资源本身。向上超过三级目录时保存绝对路径。

在 Rust 波形或工程窗口点击 **打开…** 旁的箭头，可重开最近 10 个工程、移除单条记录或清空列表。Linux 桌面版首次读取 Python 的最近工程，此后单独保存在 `$XDG_CONFIG_HOME/live_debug/quick-recent.json`，默认目录为 `~/.config/live_debug`。清空记录不会修改 Python 设置或删除工程文件。文件锁功能需要 Rust 1.89 或更高版本。

按 **Ctrl+O** 可直接打开 LiveDebug CSV 查看独立波形。在工程窗口点击 **打开…** 旁的箭头，选择 **按当前工程回放 CSV…**，可在新离线窗口按当前监视项、显示格式和布局回放，无需另存。CSV 表头须以 `Index,Time` 开头。工程回放会提示缺失的监视项，去除可选的 `[模拟] ` 前缀后若通道重名则拒绝绑定。

在 Rust 实时波形或工程工作区点击 **录制…**，选择新的 CSV 文件。悬停 **结束录制** 可查看文件路径和帧数。结束录制会写完文件，采集继续运行。停止采集时保留录制文件，再次运行会沿同一时间轴追加。已有文件不会被覆盖。通过 `--record` 启动的录制也可以从界面结束。

在 Rust 离线工程窗口点击 **采集…**，可在新工作区启动采集。默认使用模拟数据。真机模式选择 J-Link 只读 SWD 并输入 USB 序列号，仅支持 STM32F407IG 主 SRAM。请确认探针空闲且固件与 ELF 一致。采集直接使用当前监视项、格式和布局，无需保存。直接打开 ELF 并添加监视项后也可启动模拟采集。

在 Rust 工程工作区点击 **＋ 波形**，选择通道和 1 至 4 个子图。通道按顺序轮流分配到各子图。无需连接探针即可配置，保存工程后重开可恢复窗口和通道分配。

点击 **－** 最小化窗口，点击顶部标签可重新展开。点击 **×** 关闭窗口，下次保存时会从工程布局中移除。保存前可用 **还原布局** 撤销关闭，同时会丢弃其他未保存的布局改动。

Rust 工作区的 **分屏整理** 支持左右并排、四分网格和层叠浮动，会同时展开已最小化的窗口。左键点击标签置顶，有其他窗口可见时再次点击可最小化。右键可贴靠分屏、最大化、还原、最小化或关闭。

在 Rust 工作区点击 **＋ 3D** 新建姿态窗口，在 **对象配置** 中为最多 10 个对象绑定四元数、欧拉角（Roll、Yaw、Pitch，单位为度）、旋转矩阵或齐次矩阵，可另选 XYZ 位移。支持离线配置、实心或边框显示、轨迹时长调节和工程保存。

在 **对象配置** 中可选择正方体、球、无（仅保留轨迹）或 **文件**（STL、3MF），并调整尺寸、模型颜色、轨迹颜色和面数上限。采集和回放时更换模型会在后台加载。移动工程时请一并保留引用的模型文件和相对路径。

回放 CSV 或停止采集后，悬停在 3D 轨迹上可查看时间和 XYZ 坐标，点击或沿轨迹拖动可定位共享光标，已缩放的波形会跟随显示。按住 Alt 可扩大点击范围。采集中可按 Alt 悬停查看，采集会保持运行。右键拖动平移，左键拖动空白处旋转，滚轮缩放。

Rust 工作区采集中，按 Alt 点击 3D 轨迹或点击波形即可回看历史，采集和 CSV 录制会继续。可以拖动时间条，或从波形右键菜单选择 **从此时刻回放**。点击 **返回实时** 重新跟随最新样本。较早的压缩历史会标注 **归档估算**。
