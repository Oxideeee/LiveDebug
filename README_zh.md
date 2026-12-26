# LiveDebug v1.0.0

[English](README.md) · **简体中文** · [更新日志](CHANGELOG.md) · [发布页](https://github.com/Oxideeee/LiveDebug/releases)

![Version](https://img.shields.io/badge/Version-v1.0.0-2878ce)
![Rust](https://img.shields.io/badge/Rust-stable-b7410e)
![Qt Quick](https://img.shields.io/badge/Qt_Quick-6.9-238636)
![C++17](https://img.shields.io/badge/C%2B%2B-17-00599c)
![Platform](https://img.shields.io/badge/Platform-Linux_x86__64_%7C_Win%2FmacOS_experimental-555)
![Probes](https://img.shields.io/badge/Probes-J--Link_%7C_CMSIS--DAP_%7C_ST--LINK-6750a4)
[![Stars](https://img.shields.io/github/stars/Oxideeee/LiveDebug)](https://github.com/Oxideeee/LiveDebug/stargazers)
[![License MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

在微控制器运行时观察变量，定位波形中的瞬态变化，再用同一段记录回放三维姿态。LiveDebug 是基于 Rust、Qt Quick 6.9 和 C++17 的独立桌面应用。

![实时波形、胶囊式 HUD、半透明玻璃侧栏与流动光晕背景](media/showcase_wave.png)

## 快速上手 · Linux x86_64

**正式支持 Linux x86_64。** 发行包自带 Qt，依赖宿主系统的 glibc、C++ 运行库和图形显示环境。Windows 与 macOS 仅提供实验性源码支持，均无预编译安装包，也未做真机验证。

### 运行预编译包

取得发布页或本地构建生成的 `LiveDebug-1.0.0-linux-x86_64.tar.gz` 后，在压缩包所在目录执行以下命令。

```sh
tar -xzf LiveDebug-1.0.0-linux-x86_64.tar.gz
cd LiveDebug-1.0.0-linux-x86_64
./LiveDebug
```

可选执行 `./install.sh`，将 **Live Debug** 添加到桌面应用菜单。快捷方式指向解压目录，请保留该目录。仅安装快捷方式需要 Python 3。

### 从源码构建

安装稳定版 Rust 与 Cargo、C++17 编译器、Make、pkg-config、libudev 开发头文件和含 Quick、QML、Quick Controls 的 Qt 6.9 开发套件。可参考 [Ubuntu 24.04 依赖清单](desktop/ci/ci.yml.example)（复制到 `.github/workflows/ci.yml` 即可启用 GitHub Actions）。如找不到 `qmake6` 或默认版本不匹配，请将 `QMAKE` 设为 Qt 6.9 的 `qmake` 绝对路径。在仓库根目录执行以下命令。

```sh
make build
./desktop/run.sh
```

- `make build` 包含 `probe-rs`。如需禁用该后端，执行 `LIVEDEBUG_NO_PROBE_RS=1 ./desktop/run.sh` 构建并启动。
- 源码更新后，执行 `LIVEDEBUG_REBUILD=1 ./desktop/run.sh` 可强制在启动前调用 Cargo 构建。
- `make desktop` 使用 Python 3 安装当前用户的快捷方式，`make uninstall-desktop` 将其移除。`make bundle-linux` 在 `dist/` 下生成发行包。

### 为普通用户配置 USB 权限

在仓库根目录执行一次以下命令。使用解压后的发行包时，将 `desktop/udev/` 替换为 `udev/`。

```sh
sudo cp desktop/udev/99-livedebug-probes.rules /etc/udev/rules.d/ &&
sudo udevadm control --reload-rules &&
sudo udevadm trigger
```

重新插拔探针。[uaccess 规则](desktop/udev/99-livedebug-probes.rules) 覆盖 J-Link、规则中列出的 ST-LINK/V2、V2-1 和 V3 设备、ARM DAPLink 与 Horco CMSIS-DAP。打开与已烧录固件匹配的 ELF，选择目标芯片和探针，再将变量加入波形视图。

## 从符号到波形

- **实时调试** · 解析 ELF 符号和 DWARF 类型，跳转至变量定义。查看 CMSIS-SVD 寄存器、以十六进制浏览内存、解析 HardFault 并查看 RTT 输出。
- **探针后端** · Linux 原生支持 CMSIS-DAP v2 Bulk 和 ST-LINK USB Bulk。还可选择 J-Link HSS 与 SWD、OpenOCD 0.12、pyOCD、GDB Server 和 `probe-rs`。请按所选后端另行安装厂商库或外部服务器。
- **示波器** · L1/L2 多级缩略波形（mipmap）保留原始采样，缩小时仍能看到峰值。支持 A/B 标尺测量、曲线拟合、FFT 频谱、XY 轨迹和录制回放。

### 三维姿态

用实时姿态数据驱动 GPU 渲染的立方体，或流式加载 3MF 模型。XYZ 坐标轴标明物体朝向。

![GPU 渲染的姿态立方体、XYZ 坐标轴、HUD 和侧栏](media/showcase_pose.png)

### 外观

通过 T3 风格的双色选择器调整主题和光晕背景，搭配玻璃侧栏与胶囊式 HUD。

![主题与外观设置中的双色选择器](media/showcase_settings.png)

### AI 调试接口

通过 HTTP 或 MCP 接入本地工具。可先在影子模式下预览 `expr`、LQR 和 MLP 输出，显式解锁后才允许写入目标。控制回路提供输出限幅、看门狗与急停。

![AI 调试接口中的 HTTP 与 MCP 配置](media/showcase_ai.png)

`write` 注入器在探针线程运行，默认 1,000 Hz，上限 2,000 Hz。**离线模拟**中，录制期间让 Qt 界面停顿 120 ms，实测 999.89 Hz，周期间隔 P95 为 1.051 ms，最大 1.067 ms，延迟次数为零。三款探针的真机 1,000 Hz 写入与控核回归结果见下表。

## 真机只读基准

在 Linux x86_64 上测量，单位为 Hz，每次完整读取表中指定的一组通道，每通道 4 字节。结果受探针、固件和地址布局影响。**SEGGER J-Link**（SAM-ICE #29734569，STM32F407IG）通过 SWD 只读采样约 **2,279–2,348 Hz**。

### Horco CMSIS-DAP (`faed:4873`)

| 通道与地址 | 原生 v2 Bulk + URB 流水线 | CubeIDE OpenOCD 0.12（`usb_bulk` + `_ld_p`） |
|:---|---:|---:|
| 1 × 4 B | 11,453.2 | 8,343.7 |
| 4 路连续 | 9,430.1 | 6,532.1 |
| 16 路连续 | 3,879.5 | 3,473.4 |
| 64 路连续 | 1,702.7 | 1,670.2 |
| 4 路分散 | 6,410.4 | 2,289.8 |
| 16 路分散 | 2,457.5 | 629.8 |

### ST-LINK/V2 (`0483:3748`, `V2J46S7`)

| 通道与地址 | 原生同步 USB Bulk | `ST-LINK_gdbserver` |
|:---|---:|---:|
| 1 × 4 B | 5,930.0 | 3,538.1 |
| 4 路连续 | 4,374.4 | 2,901.9 |
| 16 路连续 | 1,973.3 | 1,474.5 |
| 64 路连续 | 611.1 | 553.2 |
| 4 路分散 | 1,502.7 | 927.3 |
| 16 路分散 | 373.9 | 229.5 |

OpenOCD 0.12 使用 `stlink-dap.cfg` 读取单通道 4 字节时测得 **2,649.6 Hz**。

### 真机非只读回归（`STM32F407IG`，`float livedebug`）

采样运行中（零 GUI 轮询）连续 500 ms 注入 `1,000 Hz` 正弦波，并依次验证急停安全写回（`0.0`）、停核/继续、硬件复位运行及 SRAM RTT 控制块扫描：

| 探针 | 写读回 | 1,000 Hz 写入（500 ms） | P95 / Max 间隔 | 延迟 / 饱和 | 停核 → 恢复 | 复位运行 |
|:---|:---:|---:|---:|:---:|:---|:---|
| SEGGER J-Link（`SAM-ICE #29734569`） | 全位一致 | 1,000.37 Hz（502 次） | 1.247 / 1.410 ms | 0 / 0 | 通过（`Δ=51`） | 通过（`Δ=50`） |
| Horco CMSIS-DAP（`faed:4873` 原生 v2 Bulk） | 全位一致 | 1,000.01 Hz（502 次） | 1.056 / 1.382 ms | 0 / 0 | 通过（`Δ=50`） | 通过（`Δ=50`） |
| ST-LINK/V2（`0483:3748` `V2J46S7` 原生 Bulk） | 全位一致 | 1,001.16 Hz（503 次） | 1.226 / 1.368 ms | 0 / 0 | 通过（`Δ=51`） | 通过（`Δ=51`） |

三款探针在无 `_SEGGER_RTT` 的固件上均能优雅返回未找到控制块；真机双向 RTT 数据流尚待在含 `_SEGGER_RTT` 的固件上单独复测。详见[更新日志](CHANGELOG.md)与[交接文档](HANDOVER.md)。

## 仓库结构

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

旧版 Python/PySide6 应用已保存在附注标签 [v0.2.2-python](https://github.com/Oxideeee/LiveDebug/tree/v0.2.2-python)（`a945912`）。

## 贡献者与许可

**CHY** 负责维护 LiveDebug，**Codex** 与 **Gemini** 协助开发。详见[协作规范](AGENTS.md)与 [MIT 许可证](LICENSE)。
