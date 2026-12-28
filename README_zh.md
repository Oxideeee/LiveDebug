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
  <a href="#-实测基准">实测基准</a> |
  <a href="https://github.com/Oxideeee/LiveDebug/issues">问题反馈</a>
</p>

<div align="center">

[![Rust](https://img.shields.io/badge/Rust-Stable-B7410E?style=flat-square&logo=rust&logoColor=white)](desktop/Cargo.toml)
[![Qt Quick](https://img.shields.io/badge/UI-Qt%20Quick%206.9-41CD52?style=flat-square&logo=qt&logoColor=white)](desktop/build.rs)
[![C++17](https://img.shields.io/badge/Renderer-C%2B%2B17%20QSG-00599C?style=flat-square&logo=cplusplus&logoColor=white)](desktop/src/view.cpp)
[![Platform](https://img.shields.io/badge/Platform-Linux%20x86__64%20%7C%20Win%2FmacOS%20exp.-2563EB?style=flat-square)](#-快速安装)

</div>
<div align="center">

[![Version](https://img.shields.io/badge/Version-v1.0.0-0EA5E9?style=flat-square)](https://github.com/Oxideeee/LiveDebug/releases/tag/v1.0.0)
[![Probes](https://img.shields.io/badge/Probes-J--Link%20%C2%B7%20CMSIS--DAP%20%C2%B7%20ST--LINK%20%C2%B7%20probe--rs%20%C2%B7%20OpenOCD-14B8A6?style=flat-square)](#-多探针后端与硬件工具)
[![GitHub Stars](https://img.shields.io/github/stars/Oxideeee/LiveDebug?style=flat-square&logo=github&color=F59E0B)](https://github.com/Oxideeee/LiveDebug/stargazers)
[![License](https://img.shields.io/badge/License-MIT-6366F1?style=flat-square)](LICENSE)

</div>

# LiveDebug

**LiveDebug** 是一款基于 **Rust**、**Qt Quick 6.9** 与 **C++17** 的独立桌面嵌入式实时变量调试器、高频示波器、GPU 加速 3D 姿态可视化与 AI 闭环调试工作台（基本功能无需 Python，F(x) Python 脚本按需启用）。直接解析 `.elf` / `.axf` 的 DWARF 符号布局，通过 SWD 探针（`J-Link`、`CMSIS-DAP`、`ST-LINK`、`probe-rs`、`OpenOCD`、`pyOCD`、`GDB Server`）免改固件实时读写芯片 RAM；无真机时亦可启用内置 `Mock` 模式完整体验。

**[快速安装](#-快速安装)** · **[实测基准](#-实测基准)** · **[操作速查](#%EF%B8%8F-操作速查)** · **[目录与测试](#-目录结构与测试)** · **[功能规划](HANDOVER.md#roadmap)** · **[开发日志](开发日志/README.md)** · **[更新日志](CHANGELOG.md)**

觉得好用的话，欢迎点亮右上角 Star 支持持续更新！

---

# 🌠 界面预览

**实时波形示波器 & 悬浮毛玻璃胶囊 — L1/L2 无损金字塔波形、悬浮变量胶囊、半透明设置抽屉与实时游标读数。**

![Waveform and HUD Showcase](media/showcase_wave.png)

**GPU 加速 3D 姿态与模型联动 — Qt Quick 场景图（`QSGGeometryNode`）渲染几何体与流式 `.3mf` / `.stl` 模型，叠加世界 XYZ 坐标轴。**

![3D Pose Showcase](media/showcase_pose.png)

**T3 风格主题与外观工作区 — 12 套深浅护眼主题、双色主题选择器、自定义 JSON 导入导出、有机光晕背景及实时玻璃透明度与动效调节。**

![Settings and Theme Showcase](media/showcase_settings.png)

**AI 调试接口与闭环控制 — 本地 HTTP + MCP 网桥，支持影子模式预览、写入安全解锁、看门狗、一键急停及 `1,000 Hz` 探针线程实时注入。**

![AI Debug Bridge Showcase](media/showcase_ai.png)

---

# 🌟 核心特性

## 免改固件 ELF / DWARF 变量调试

- 🔍 **符号模糊检索与无限展开**：`Ctrl+K` 检索 `.symtab` / DWARF 符号，支持结构体、联合体、数组及**多级指针动态追踪**（`p->member`、`*p`、`**pp`、`p[i]`，内置循环引用与空指针/外设地址防护）。
- 🧩 **位域、枚举与多进制缩放**：兼容 DWARF2–5 位域与枚举解码；右键切换 `自动 / Dec / Hex / Bin / ASCII / Q15 / Q24 / Q31`，波形纵轴与历史表同步无损缩放。
- ✏️ **行内安全改写 RAM**：双击悬浮变量胶囊中的数值即可原地写入标量、`0x`/`0b`、枚举名；位域字段自动执行 Read-Modify-Write 不误伤同字其它控制位。
- 🔄 **ELF 自动热重载与源码定义定位**：监听固件重编译防抖重载，按变量名迁移动态地址与结构体偏移并保留采样历史，同时解析并直达变量声明位置（`DW_AT_decl_file` / `DW_AT_decl_line`）。
- 🔎 **目标检查（主线新增）** 连接 STM32F405/407/415/417 单目标后，打开「目标与工程配置 → 目标检查」。可查看内核、芯片 ID、Flash 容量、UID 和链路。程序后台只读抽查所选 ELF 与 Flash 的 2–4 处片段，每处 32 字节。局部匹配无法证明整片一致，重新编译或更换固件后请重新检查。

## 高频实时示波器与分析

- **数学通道（主线新增）** 顶部「＋」可添加多个变量胶囊和 F(x) 胶囊。各组独立选变量、移动和折叠，同名输入共享采样。关闭后再次添加同类胶囊会先恢复隐藏组。点胶囊的「＋」，右键新变量进入「变量设置」，点击「添加输入」直接从 ELF 选择标量或结构体成员，也可手动输入地址，无需预先加入变量胶囊。已有输入时可从列表顶部选择「从 ELF 或地址添加」。新输入在应用后加入采样，回放只能选已录制的列。然后选模板或「自定义表达式」。可直接写表达式，也可分步写 `let err = A - B; return lowpass(err, 10);`。点「应用」后可把结果拖进波形或右键设为触发源。隐藏胶囊不会停止计算。以目标角和反馈角为 A、B，输入 `wrap180(A-B)` 可查看跨 ±180° 的跟踪误差。支持引用其他数学通道、微积分、低通、高通和滑动统计。时间用秒，截止频率用 Hz。点击「应用」后，可将结果拖入波形、XY 或 FFT，也可做 A/B 测量和拟合。实时修改公式会从下一批样本重新计算，录制中请先结束 CSV 录制。选中输出按 Delete 或右键删除。涉及下游通道或触发器时先确认，原始变量会保留。
- **示波器触发（主线新增）** 右键变量选择「设为触发源」，或点击波形标题栏的「触发」。例如选择表达式 `abs(A)>5`，持续 0.02 秒，触发前 0.5 秒、后 1.5 秒。单次模式在后窗采完后定位首次越限的样本，后台采集继续。正常模式重复捕获，自动模式等待一秒无命中后跟随实时。拖动右侧箭头调整阈值，在触发菜单中重新等待或导出捕获。主机只能判断已收到的采样点。
- **保存与复盘** 工程保存公式和触发设置。直接录制 CSV 增加 `ƒx` 列，自动缓存保存原始帧和分析配置。打开「历史会话」回放后可修改公式、重新搜索触发。请保留所有输入列，带状态的公式从所选区间起点开始计算。
- **采样质量（主线新增）** 点击底部采样率旁的质量提示，查看间隔与抖动，选择异常区间后点击「定位」。波形上的竖线默认隐藏。在「⚙ 波形」中勾选「采样异常标记」即可显示，所有波形窗口共用并记住此设置。红色代表主机队列确认丢帧，黄色代表固定采样间隔达到目标周期的两倍，或回放 CSV 出现索引缺口。直接录制的 CSV 通过 `Index` 跳号保留两帧之间的已知缺口。主机数据无法单独证明板端周期和板端丢帧数。
- **分层刷新（主线新增）** 隐藏曲线或调低绘图频率时，已加入采集的变量继续记录。侧栏和变量胶囊约 20 Hz 刷新，结构体预览约 5 Hz。
- ⚡ **最高 11,450+ Hz 稳定采集**：内置零依赖 Linux 原生 `usbdevfs` CMSIS-DAP v2 Bulk（URB 流水线）与 ST-LINK 同步 USB Bulk 后端，并支持 `J-Link HSS` 与按探针动态调优的连续地址块合并读取。
- 📈 **百万点无损渲染**：默认保留原始采样（1.5 GiB 内存上限），搭配 L1(64) / L2(1024) 两级 Min/Max 极值金字塔与百万倍缩放，缩小视图不漏毛刺峰值。
- 📐 **A/B 双标尺、拟合与频谱**：测量 `Δt`、`1/Δt`、`B - A`、`RMS / 均值 / 峰峰值`，支持 8 模型时间函数拟合、区间 FFT 频谱与实时 `XY` 相平面图。
- 📁 **无损导出与离线回放**：支持原始时间戳或等间隔重采样 CSV（3–15 位精度）导出，以及外部 `.csv` / `.tsv` 日志直接进入全视图同步回放。

### 在 F(x) 中写代码（主线新增）

右键 F(x) 变量 → **变量设置** → **添加输入**，在 **计算方式** 中选 C、C++ 或 Python。编辑区会生成示例。宽窗口左侧管理输入，右侧独立编辑代码。点「专注代码」可隐藏左栏，窄窗口用「变量与输入」和「返回代码」切换。「接口说明」可查看字段名和受影响的输出。按输入顺序访问 A、B 等字段，已有算法沿用它的字段名。单输出 C 写入 `out->value`，C++ 写入 `out.value`，Python 直接返回数值。例如添加目标角、反馈角两个输入后选 Python，输入以下代码即可计算有符号角度误差。

```python
def step(x, t, dt):
    return (x.A - x.B + 180) % 360 - 180
```

填入测试值 `179,-179`，点 **试算** 应显示 `-2`。试算和应用都会先用相同输入运行两帧，首帧步长为零，第二帧用填写的秒数。留空的测试输入按零计算。应用前检查错误不会修改当前通道。共用算法的输出一起更新。点击 **应用** 后保存工程即可保留代码。

Python 在 Linux 上用 Bubblewrap、util-linux 和系统 `/usr/bin/python3` 独立运行，需启用用户命名空间。可用 `math`、跨帧字典 `state` 和数值参数（例如参数填 `{"gain":2}`，代码读取 `param.gain`）。采样断点会重置状态。脚本不能访问用户文件、网络、探针或第三方包。已有 Python 通道会在加载采样或回放时执行，请只打开可信工程。高频复杂计算优先选 C/C++。MCP 创建算法仍限 C/C++。

## 3D 姿态与同步回放

- 🧊 **GPU 场景图 3D 数字孪生**：原生 C++ `QSGGeometryNode` 渲染内置几何体与流式**多色 `.3mf` / `.stl` 模型**（二进制磁盘缓存 + 扁平子采样抽稀，轻松加载 600+ MiB 大体积 XML 3MF）。
- ⏱️ **波形 ↔ 3D 双向回放**：按 `Space` 或点击暂停执行真 MCU 内核停机并展开全局 **回放** 栏；拖动时间轴同步驱动波形、3D 姿态、XY 相图与悬浮胶囊，或点击 3D 轨迹反向定位波形时刻。

## 多探针后端与硬件工具

- 🔌 **原生与外部探针全覆盖**：Linux 原生 **CMSIS-DAP v2 Bulk** 与 **ST-LINK/V2/V2-1/V3 USB Bulk**、**SEGGER J-Link**（`HSS` + `SWD`）、**OpenOCD 0.12+**（自动配对 `st_scripts`、`usb_bulk`、`_ld_p` 批量缓存、优先 `stlink-dap.cfg`）、**pyOCD**、**GDB Server**、**`probe-rs`** 以及 `multi:` 顺序回退与地址段路由。
- 🧮 **CMSIS-SVD 与原始内存视图**：自动发现工程与系统目录 `.svd`，逐寄存器安全读（默认跳过 `WO` / `readAction` 副作用寄存器），并支持 `8/16/32-bit` 内存分页浏览、编辑与导出。
- 🚨 **HardFault 一键诊断**：读取 SCB 与栈帧寄存器、`EXC_RETURN` 自动展开并反解 ELF 函数与 DWARF 行号，生成可复制诊断报告。
- 💬 **SEGGER RTT 终端**：自动扫描 SRAM `_SEGGER_RTT` 控制块，支持 ANSI 彩色日志、命令历史、HEX 发送、UTF-8 导出及 JustFloat / Fixed / FireWater 二进制流直通 `rtt.ch*` 波形。

## 参数调节与阶跃响应

在 **＋ → 调参胶囊** 拖入已采样的 RAM 标量，或点加号选择符号。双击标题改名，右键参数设置范围、步进、单次最大变化、写入频率（上限 1000 Hz，实际受界面事件和探针读回耗时限制）、单位、颜色和控件。默认手动应用，松手和实时模式也需要本地解锁。逐项查看读回结果，回滚会尝试写入上一次修改前的值，仍可能失败。重连不会自动恢复写权限。

在 **＋ → 响应分析** 选择目标和反馈，可指定输出、饱和限幅、角度周期和调参胶囊编号。自动捕获只观察目标变化，不发送运动指令。回放时定位到阶跃附近再截取。勾选实验后以阶跃起点对齐，可编辑时间偏移、归一化或选择基准。延迟取 10% 到达时间，上升取 10%～90%，调节时间要求在误差带内持续到后窗结束且达到保持时长。查看尾段误差前先核对丢帧、截断和稳定状态。工程保存最近 50 组未固定实验及固定实验，曲线按 1 ms 取真实反馈点，低速数据不补点，指标使用原始采样。自动捕获保留最新曲线和手动勾选的对比，可单独导出 JSON。载入参数只填充锁定的草稿。

桌面 MCP 增加 `ld_manage_tuning`、`ld_apply_tuning`、`ld_rollback_tuning`、`ld_manage_response`、`ld_analyze_response`、`ld_manage_experiments` 和 `ld_compare_experiments`。写入需要本地和 AI 双重授权。返回 pending 后用调参列表查询异步读回结果。

## 信号分析

点顶部「＋」打开频率响应、延迟分析、时频瀑布图或滤波器设计。把目标和反馈分别拖到输入、输出区域，也可在波形上放置 A/B 标尺，右键选「分析 A/B 区间」。实时采集和历史回放都可用，不会主动激励设备。拟合前先检查相干度，仅实测开环数据适合开启开环裕度计算。

在瀑布图选中频率后可直接设计陷波器。对照滤波前后波形后，可按源采样率生成 F(x) 通道，也可导出 C99、C++17、Python 和测试向量。纯 IIR 级联支持导出 CMSIS DF2T 系数。中值滤波没有线性频响曲线。

## 调参与实验复盘

在「＋」菜单打开参数版本、影子验证、操作记录或触发黑匣子。调参胶囊也可直接进入「版本」。快照取采样值，关联同组响应窗口选中的实验摘要，随工程保存。载入草稿会锁定胶囊。回滚需要本地解锁并逐项读回，部分成功时请检查每一项。MCP 的 `ld_restore_version` 还需要 AI 写权限，`pending` 表示正在处理。

- 响应分析中选择基准和实验，打开「差分报告」查看触发对齐后的指标、波形、FFT 和频响估算，可导出 JSON。各曲线最多使用 4096 点。频响来自频谱比值，激励不足时应使用频率响应窗口核对相干度。
- 在 F(x) 创建主机算法并绑定与板端相同的输入，再在影子验证中选择两路输出。仅比较同帧样本，不接管电机。WASM 耗时含线程调度。
- 黑匣子默认关闭。启用后按示波器触发设置保存前后窗，也可选择非有限值触发。生成真机故障诊断报告时另存前窗。记录保存在用户数据目录的 `LiveDebug/blackbox`，需自行管理磁盘空间。操作记录展示本进程最近 500 条，配置目录内的 `operations.jsonl` 达 8 MiB 后保留一份轮转备份。

## AI 调试接口与 `1,000 Hz` 闭环控制

- **系统辨识** 在工作区「＋」打开，或从波形 A/B 区间进入。拖到图表左边添加输入，右边添加输出。支持已测状态、扰动、权重、条件筛选、回放和黑匣子实验。选择线性、多项式、谐波、自定义函数、ARX、单状态灰箱、C++ 或 Python。默认将最后 20% 留作验证。静态模型可生成 F(x) 并进入影子验证。桌面 MCP 使用 `ld_fit_model` 计算，`ld_manage_identification` 管理窗口。
- **激励实验** 支持扫频、正弦、方波、三角波与阶跃。预览后可启动影子信号 `ai.identify.ref`。真机实验需要独立的 AI 写入解锁、确认目标全名和安全值。关闭面板不会停止实验。急停会停止所有注入并重新锁定写入。软件限幅无法代替设备自身保护。
- 🤖 **本地 HTTP + MCP 网桥** 只监听 `127.0.0.1`。在桌面「AI 接口」启动后，连接该端口的 `/mcp` 可使用 53 个工具。`--mcp` 是独立进程，可用 `ld_manage_math` 的 `list` 读取启动工程，不能修改桌面窗口。
- **用 AI 创建主机算法（主线新增）** 先用 `ld_manage_math` 查询同步输入，简单公式用 `ld_preview_math` 预览最近 128 帧，再创建。用 `ld_manage_capsule` 管理分组，用 `ld_manage_trigger` 绑定触发。复杂算法通过 `ld_create_algorithm` 提供 C 或 C++ 源码，依次调用 `ld_compile_algorithm`、`ld_test_algorithm`、`ld_compare_algorithm`、`ld_bind_algorithm`、`ld_run_algorithm`。活动输出可用于波形、快照和分析。右键设置可查看和修改源码。`ld_set_algorithm_params` 修改已声明参数，无需重新编译，会重置计算状态。修改源码请使用 `ld_update_algorithm`，新草稿不影响当前版本。保存工程时保留活动算法，未应用的草稿只在本窗口内保留。
- **C/C++ 编译环境** 源码编译仅支持启用了用户命名空间的 Linux，需安装 Bubblewrap、util-linux、Clang 和 LLD，工具链放在 `~/.local/opt/ld-wasm/bin` 或 PATH。执行使用内置 wasmi，禁止系统导入、头文件和标准库。首帧和采样断点的 `dt` 为零，后续单位为秒。示例声明 `inputs=["x"]`、`outputs=["y"]`、`params={"gain":2}`，C++ 源码为 `void init(){} void step(const Input& in, Output& out, double dt){out.y=param.gain*in.x;}`。C 使用结构体指针。算法只在主机运行，无需改 MCU 固件。
- 🎛️ **探针线程直写注入**：实机 `write` 注入器直接运行于 Rust 探针工作线程（默认 **`1,000 Hz`**，上限 **`2,000 Hz`**），零 FIFO 堆积，实时回报 `actual_write_hz / p95_dt_ms / max_dt_ms`；支持 `expr`（22 个数学函数）、`lqr`、`.npz`/`.json` `mlp` 与外部 `/controller/step` 策略。
- 🛡️ **安全锁与急停保障**：默认只读 + `shadow` 虚拟曲线（`ai.*` / `nn.*`），显式解锁后方可写入目标内存，全链路配备 `[min, max]` 硬限幅、看门狗降级与一键急停。

---

# ⚡ 实测基准

在 **Linux x86_64** 连接运行中的 **STM32F407IG**（`HeavyEngineer_Gimbal.elf`，每通道 4 字节）实测。

## 真机只读采样率（Hz）

### SEGGER J-Link（`SAM-ICE #29734569`，4 MHz `ReadMemEx`）

| 通道与地址 | SWD `ReadMemEx`（Hz） | 单次耗时 |
| :--- | ---: | ---: |
| 1 × 4 B | **4,622.9** | 0.216 ms |
| 4 路连续 | **3,767.9** | 0.265 ms |
| 16 路连续 | **1,920.4** | 0.521 ms |
| 64 路连续 | **689.6** | 1.450 ms |
| 4 路分散 | **1,152.3** | 0.868 ms |
| 16 路分散 | **292.1** | 3.424 ms |

端到端 `Recording` 实时 UI 闭环采集（`uwTick` + `CYCCNT_LAST`）实测约 **2,279–2,348 Hz**。

### Horco CMSIS-DAP (`faed:4873`)

| 通道与地址 | 原生 v2 Bulk + URB 流水线 | CubeIDE OpenOCD 0.12（`usb_bulk` + `_ld_p`） |
| :--- | ---: | ---: |
| 1 × 4 B | **11,453.2** | 8,343.7 |
| 4 路连续 | **9,430.1** | 6,532.1 |
| 16 路连续 | **3,879.5** | 3,473.4 |
| 64 路连续 | **1,702.7** | 1,670.2 |
| 4 路分散 | **6,410.4** | 2,289.8 |
| 16 路分散 | **2,457.5** | 629.8 |

### ST-LINK/V2 (`0483:3748`, `V2J46S7`)

| 通道与地址 | 原生同步 USB Bulk | `ST-LINK_gdbserver` |
| :--- | ---: | ---: |
| 1 × 4 B | **5,930.0** | 3,538.1 |
| 4 路连续 | **4,374.4** | 2,901.9 |
| 16 路连续 | **1,973.3** | 1,474.5 |
| 64 路连续 | **611.1** | 553.2 |
| 4 路分散 | **1,502.7** | 927.3 |
| 16 路分散 | **373.9** | 229.5 |

OpenOCD 0.12 使用 `stlink-dap.cfg` 读取单通道 4 字节时测得 **2,649.6 Hz**。

## 真机非只读回归（`float livedebug`）

采样运行中（**零 GUI 轮询**）连续 500 ms 注入 **`1,000 Hz`** 正弦波，并依次验证急停安全写回（`0.0`）、停核/继续、硬件复位运行及 SRAM RTT 控制块扫描：

| 探针 | 写读回 | 1,000 Hz 写入（500 ms） | P95 / Max 间隔 | 延迟 / 饱和 | 停核 → 恢复 | 复位运行 |
| :--- | :---: | ---: | ---: | :---: | :--- | :--- |
| **SEGGER J-Link**（`SAM-ICE #29734569`） | 全位一致 | **1,000.37 Hz**（502 次） | 1.247 / 1.410 ms | 0 / 0 | 通过（`Δ=51`） | 通过（`Δ=50`） |
| **Horco CMSIS-DAP**（`faed:4873` 原生 v2 Bulk） | 全位一致 | **1,000.01 Hz**（502 次） | 1.056 / 1.382 ms | 0 / 0 | 通过（`Δ=50`） | 通过（`Δ=50`） |
| **ST-LINK/V2**（`0483:3748` `V2J46S7` 原生 Bulk） | 全位一致 | **1,001.16 Hz**（503 次） | 1.226 / 1.368 ms | 0 / 0 | 通过（`Δ=51`） | 通过（`Δ=51`） |

> **已知边界**：离线模拟 Qt 界面卡顿 120 ms 测试达 `999.89 Hz`（`P95 = 1.051 ms`、`0` 延迟）。三款探针在无 `_SEGGER_RTT` 的固件上均能优雅返回未找到控制块；真机双向 RTT 数据流尚待在含 RTT 控制块的固件上实测。ST-LINK V3 高速时钟与 J-Link HSS 高速机型留待有硬件时补测。

---

# 🚀 快速安装

> **平台支持**：正式支持 **Linux x86_64**（发行包自带 Qt，复用宿主系统的 glibc / C++ 运行库与显示栈）。**Windows x86_64** 为实验性支持。[Windows Server 2025 CI](https://github.com/Oxideeee/LiveDebug/actions/runs/52205117326) 已验证便携包、安装、离屏 Mock 启动和卸载。Windows 实体探针与交互式桌面仍待验证。**macOS** 仅有实验性源码支持。

## 方式 A · Linux x86_64 预编译发行包（推荐）

前往 [GitHub Releases](https://github.com/Oxideeee/LiveDebug/releases/tag/v1.0.0) 下载 `LiveDebug-1.0.0-linux-x86_64.tar.gz` 与 `.sha256`：

```bash
sha256sum -c LiveDebug-1.0.0-linux-x86_64.tar.gz.sha256
tar -xzf LiveDebug-1.0.0-linux-x86_64.tar.gz
cd LiveDebug-1.0.0-linux-x86_64
./LiveDebug
```

可选添加应用菜单入口（快捷方式指向解压目录，请保留该目录；安装脚本需要 Python 3）：

```bash
./install.sh
```

## 方式 B · Windows x86_64（实验性）

在 [Actions](https://github.com/Oxideeee/LiveDebug/actions) 中选择 **Desktop CI** 和目标提交。Windows 任务通过后下载 `LiveDebug-windows-x86_64-<SHA>`（保留 14 天）。解开外层归档，在 PowerShell 用 `Get-FileHash .\文件名 -Algorithm SHA256` 与同名 `.sha256` 对照。

- 安装版运行 `*-setup.exe`，安装到当前用户的开始菜单，可从 Windows 设置卸载。便携版完整解压内层 ZIP 后运行 `LiveDebug.exe`，请保留相邻 DLL、插件子目录和 qml 目录。两种包均未签名，配置和会话保存在用户目录。
- 包含 Qt 与 probe-rs，探针驱动和外部工具需另装。Linux 专用的隔离编译和 Python 执行不可用。离屏 Mock 不验证真实 USB、GPU 或采样性能。
- 本地打包需要 VS 2026 C++ x64 工具、Rustup、Python 3.12、Qt 6.9.3 MSVC 2022 x64 和 Inno Setup 6.7.1。在仓库根目录的 **x64 Native Tools Command Prompt** 中执行下列命令，按实际位置修改 Qt 路径。输出位于 `dist/`。

~~~bat
rustup toolchain install 1.100.0-x86_64-pc-windows-msvc --profile minimal
set "RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc"
set "QMAKE=C:\Qt\6.9.3\msvc2022_64\bin\qmake.exe"
set "PATH=C:\Qt\6.9.3\msvc2022_64\bin;%PATH%"
python desktop\package_windows.py
~~~

## Linux 源码构建

需要稳定版 Rust 与 Cargo、C++17 编译器、`make`、`pkg-config`、`libudev` 开发头文件及含 Quick、QML、Quick Controls 的 **Qt 6.9** 开发套件——可参考 [Ubuntu 24.04 依赖清单](.github/workflows/desktop.yml)。若找不到 `qmake6` 或默认版本不匹配，请将 `QMAKE` 设为 Qt 6.9 的 `qmake` 绝对路径。

```bash
git clone https://github.com/Oxideeee/LiveDebug.git
cd LiveDebug

make build                 # 含 probe-rs 的 Release 构建
./desktop/run.sh           # 快速启动（二进制为最新时跳过 Cargo）

# 常用选项
LIVEDEBUG_NO_PROBE_RS=1 ./desktop/run.sh   # 禁用 probe-rs 构建并启动
LIVEDEBUG_REBUILD=1 ./desktop/run.sh       # 强制启动前重新构建
make desktop                               # 安装 Live Debug 应用菜单入口
make uninstall-desktop                     # 移除应用菜单入口
make bundle-linux                          # 生成 dist/LiveDebug-1.0.0-linux-x86_64.tar.gz
```

## 普通用户 USB 权限（Linux udev 规则）

安装 [99-livedebug-probes.rules](desktop/udev/99-livedebug-probes.rules) 一次（使用解压后的发行包时将 `desktop/udev/` 替换为 `udev/`），然后重新插拔探针：

```bash
sudo cp desktop/udev/99-livedebug-probes.rules /etc/udev/rules.d/ && \
sudo udevadm control --reload-rules && \
sudo udevadm trigger
```

覆盖 **SEGGER J-Link**（`1366:*`）、规则列出的 **ST-LINK/V2、V2-1 与 V3**（`0483:*`）、**ARM DAPLink**（`0d28:0204`）及 **Horco CMSIS-DAP**（`faed:4873`）。

## 软件更新与旧 Python 版归档

- **内置自动更新**：启动时后台静默检测 `Oxideeee/LiveDebug`，Git 源码检出直接读取远端 `desktop/Cargo.toml` 版本（仅快进更新并拒绝脏工作区），发行包自动回退检测 GitHub Releases。
- **旧 Python / PySide6 `v0.2.2`**：已于 `v1.0.0` 从 `main` 移除，完整备份在附注标签 [`v0.2.2-python`](https://github.com/Oxideeee/LiveDebug/tree/v0.2.2-python)（`a945912`）。

---

# ⌨️ 操作速查

| 区域 | 操作 | 作用 |
| :--- | :--- | :--- |
| **全局快捷键** | `Ctrl+K` / `Ctrl+L` / `Space` | 打开变量索引 / 展开收起日志抽屉 / 切换回放 |
| **顶栏控制区** | 目标胶囊 / `+` / `复位 ▾` / `故障诊断` / `AI 接口` | 切换探针与工程、增删组件、Reset Run/Halt、HardFault 诊断或开启本地 AI/MCP 网桥 |
| **顶栏控制区** | 断开 | 界面可继续操作。“释放中…”期间暂时无法重连。若持续未响应，请检查 USB 和目标板连线 |
| **变量胶囊** | 点击箭头或变量名 | 展开、收起结构体或数组，保留点击行的位置。收起后若超出滚动范围，自动贴齐底部 |
| **变量胶囊** | 拖动 `⋮⋮` / 长按向外拖 | 移动胶囊位置 / 跨窗口拖拽变量或子成员至波形、FFT、XY 与 3D 视图 |
| **变量胶囊** | 拖行排序 / 双击数值 / 右键菜单 | 调整顺序 / 就地写入 / 切换进制与 Q-format、跳转内存、3D 绑定 |
| **波形画布** | 左拖 / 滚轮 / 双击 / 右键 | 平移 / 缩放（近最新自动对齐）/ 复位全景 / 打开回放、管理子图与 A/B 标尺 |
| **3D 画布** | 左拖 / 右拖 / 滚轮 / 点击轨迹 | 旋转 / 平移 / 缩放 / 反向定位波形至该轨迹点精准时刻 |

---

# 📁 目录结构与测试

```text
LiveDebug/
├── assets/                  # 应用图标（svg / png / ico）
├── desktop/
│   ├── Cargo.toml           # 包清单与唯一版本源（1.0.0）
│   ├── Cargo.lock           # 依赖锁定文件
│   ├── build.rs             # Qt 6.9 moc / rcc / cxx 构建桥
│   ├── run.sh               # 快速启动脚本（复用最新 release 二进制）
│   ├── install_desktop.py   # Linux .desktop 菜单安装器（兼容源码与发行包）
│   ├── package_linux.sh     # Linux x86_64 独立压缩包打包脚本
│   ├── package_windows.py   # Windows x64 便携包和安装程序
│   ├── udev/                # 99-livedebug-probes.rules（普通用户 uaccess 规则）
│   └── src/
│       ├── main.rs          # 程序入口、CLI / --mcp / --http 与 cxx 桥
│       ├── view.cpp / .h    # Qt Quick 宿主与 QSGGeometryNode GPU 渲染器
│       ├── code.rs / dwarf.rs / symbols.rs  # ELF/DWARF 与源码定位
│       ├── probes/          # 原生 CMSIS-DAP/ST-LINK、OpenOCD、pyOCD、GDB 与路由
│       ├── stream/          # 采样调度与 1,000 Hz 写入注入器
│       ├── ai_engine/       # expr / LQR / MLP 与外部策略运行时
│       ├── http_bridge/     # 本地 HTTP + MCP 调度与真机回归测试
│       └── *.qml            # 模块化界面（Project、WaveView、PoseView、XyView、FftView 等）
├── media/                   # 界面展示截图
├── Makefile                 # build / run / test / clippy / desktop / bundle-linux
├── 开发日志/                # 按日期归档的开发进度与验证记录
├── CHANGELOG.md             # 更新日志
└── HANDOVER.md              # 工程交接、功能规划与验证基线
```

在 `desktop/` 目录运行完整离线门禁（无需真机探针）：

```bash
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo check --features probe-rs --all-targets
```

真机回归测试标记为 `#[ignore]`，需连接目标板显式执行（例如 `LIVEDEBUG_TEST_PROBE="jlink:" cargo test --locked -- --ignored real_hardware_nonreadonly_regression --nocapture`）。

---

# ⭐ Star 趋势

[![Star History Chart](https://api.star-history.com/svg?repos=Oxideeee/LiveDebug&type=Date)](https://star-history.com/#Oxideeee/LiveDebug&Date)

---

# 贡献者

CHY 维护 LiveDebug。Codex 协助完成了 Rust 迁移、原生探针后端、独立打包、模块化拆分与 [AI 协作规范](AGENTS.md)；Gemini 协助完成了协调调度、真机回归、审查与仓库维护。

---

# 📄 开源许可

本项目采用 [MIT License](LICENSE) 开源。
