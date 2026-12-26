# 交接文档 — LiveDebug（嵌入式实时变量调试与 3D 姿态可视化）

> 当前基线为 v1.0.0。下文保留旧版路线图、源码路径和历次测试记录供追溯。涉及旧版命令、版本号与分支的说明以本节、文末 W1/W2 记录和 [AGENTS.md](AGENTS.md) 为准。

---

## 1. 项目概况与当前位置

- 仓库位于 `/home/oxide/live_debug_app`，远端为 [Oxideeee/LiveDebug](https://github.com/Oxideeee/LiveDebug)。当前主线基线为 `main`（`v1.0.0`）。
- v1.0.0 为独立 Rust + Qt Quick 6.9 + C++17 应用，版本源为 [desktop/Cargo.toml](desktop/Cargo.toml)。入口见 [main.rs](desktop/src/main.rs)、[Main.qml](desktop/src/Main.qml) 与 [view.cpp](desktop/src/view.cpp)。
- 正式支持 Linux x86_64。Windows 和 macOS 仍处于源码实验阶段，暂无安装包及硬件验证。
- 在仓库根目录执行 `make build`、`./desktop/run.sh`。离线验证从 `make test`、`make clippy` 开始，完整门禁见 [AGENTS.md](AGENTS.md) 第 3.5 节。安装与打包见[中文说明](README_zh.md)。
- 使用 T3 Code 的独立工作树时，从仅包含本仓库的 LiveDebug 项目发起任务。本机子任务继承当前对话所属的项目，从多仓库项目派发可能触发无关仓库的子模块下载。仅在命令中切换目录无法改变工作树的准备范围。
- Python/PySide6 v0.2.2 已从当前树移除，完整备份见附注标签 [v0.2.2-python](https://github.com/Oxideeee/LiveDebug/tree/v0.2.2-python)（`a945912`）。历史章节中的旧文件请在该标签下查阅。

---

## 2. 项目专属开发、UI 与硬件规则（接手必守）

> 以下规则汇总自项目所有者在多轮开发迭代中确立的工程规范、UI/交互审美标准与嵌入式硬件底线，后续任何改动均需遵守：

### 2.1 文档联动与版本管理规则

1. **简体中文提交与及时推送（防遗漏）**：所有 Git commit message 统一使用**简体中文**精准描述修改内容；每次功能开发或修复并在本地测试通过后，按「`unittest` 全量通过 → 检查 `git status` → 核对 [AGENTS.md](AGENTS.md) 署名与 `git log -1 --format=full` → 推送 `origin/main`」闭环执行，不攒未推送改动。
2. **推送前联动更新双文档**：
   - 改动涉及安装方式、系统适配、启动命令、面向用户的说明或新增 AI 协作者时，推送前必须同步更新 [README.md](README.md) 与 [README_zh.md](README_zh.md)（保持中英双语同步完整，暂未适配的系统明确写「暂无」）；
   - 改动涉及功能实现、模块架构、技术坑位、性能优化或测试基准时，推送前必须同步更新本文档（[HANDOVER.md](HANDOVER.md)）。
3. **保护本地调试工程目录**：[project/](project) 与 `*.livedebug` 等本地个人调试工程（如 `UserCtl.livedebug`）已纳入 `.gitignore`，切勿强制暂存或提交到公共仓库。
4. **优先跨领域参考成熟开源项目并先征询意见**：面对新功能、交互/架构重设计、图标视觉或对外展示（README/GitHub 简介与标签等）改版时，优先调研不同领域高星开源项目的成熟范式并附可查证仓库网址，整理多套方案供用户挑选确认后再实施。

### 2.2 UI 视觉、文案与交互铁律

1. **Material Design 成套主题与低刺激观感**：
   - 配色严格遵循 Material Design 体系（参考项目主题预设，删除零散单独配色项、统一走成套主题）；
   - 主背景必须柔和低变化，桌面与浅色模式亮度克制，整体略暗于内容子窗口，绝不抢走波形和 3D 模型的视觉注意力。
2. **大圆角控件、同主题渐变毛玻璃与二次防重影模糊**：
   - 按钮及交互组件优先采用大圆角风格，减少生硬直角；
   - 侧栏、悬浮 HUD 胶囊、设置弹窗、右键面板统一采用**与当前主题色匹配的渐变染色透明毛玻璃**（禁止渐变到纯灰或纯黑）；
   - 下拉弹窗与二级悬浮菜单需叠加二次背景模糊遮罩，确保不透出底层文字导致重影。
3. **平滑动效与窗口/变量生命周期隔离**：
   - 窗口展开、贴靠、折叠、抽屉及弹窗均保持平滑缓动（禁止瞬移或僵硬跳变），同时保障动画与高刷采样不掉帧；
   - **全新启动与空白新建原则**：默认桌面仅保留核心波形窗，不从上次退出状态继承遗留窗口和旧变量；非预设打开新组件窗口时必须保持纯空白（如纯空白 3D 坐标网格），绝不自动塞入旧内容；
   - **窗口编号复用与设置确认隔离**：关闭窗口后新开窗口复用最小空闲序号 `1..N`（不无限递增）；设置选项修改须在点击「应用/确定」后再统一持久化与刷新界面；切换 ELF 时自动清理旧工程变量，同 ELF 重载时保留变量与历史。
4. **界面文案极简、专业化**：
   - 统一采用精准嵌入式/仪器术语（例如统一称「变量」而非「监视」），删除多余计数数字与冗余提示文案。

### 2.3 嵌入式调试语义与实机测试底线

1. **真实硬件语义与严格状态机（拒绝“假实现”）**：
   - **暂停（Pause）**：必须是真正的 MCU 内核级停机（如 `halt` / `restart` 配合时间基准无缝重锚定，或 Mock 时钟冻结），而非仅在上位机停读；
   - **启停状态机**：**停止**后仅冻结画面与统计、不断开探针连接；**运行**前先清零旧曲线/缓存与时钟基准再重启采集；**断开**时先恢复运行处于停核状态的 MCU，再释放探针并清空画布。
2. **真机高刷实测与探针释放原则**：
   - 涉及采样率、掉帧、跳拍、Waveform/3D 并发渲染卡顿或探针通讯的问题，必须结合真实目标板与探针在真实桌面（如 `DISPLAY=:1`）做 Profiling 和实物验证，不可仅以 Mock 通过代替；
   - 任何自动化/脚本真机验证结束后必须在 `finally` 中调用断开清理并确认无残留 `openocd` / `JLink` 占位进程。

---

## 3. 功能与优化路线图（#1–#64）

原 30 项中 18 项已完成，#30 已实现并进入验证阶段，其他 11 项待开发。新增 #31–#64 共 34 项，按方向单列。

### 原路线图（#1–#30）

> 对照此前整理的 30 项规划表，目前已彻底完成 **P0 全部 5 项（`#1`–`#5`）**、**P1 中的 `#6`、`#7`（含扩展拟合与频谱分析）、`#10`、`#11`、`#12`、`#13`、`#15`、`#16`、`#17`**、**P2 独占特性 `#18`、`#23`** 以及 **P3 协议与探针扩展 `#24`、`#26`**；并在路线图之外额外完成了**多窗口桌面工作区、3D 姿态渲染加速与异步加载、整体帧率深度优化、自定义桌面背景与毛玻璃实时透视同步、完整采集生命周期与全新启动/切换 ELF 隔离、启动自动检查更新、Windows 10/11 全链路适配与图形安装向导**。

|     编号     | 类别      | 功能 / 优化项                                                  |          状态          | 说明与对应 Commit / 模块                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| :-----------: | :-------- | :------------------------------------------------------------- | :---------------------: | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **#1** | 采样引擎  | 连续地址块合并读 + 32 位对齐                                   |    **已完成**    | `ReadRegion` + `coalesce_read_regions` + `JLinkBackend` `ReadMemEx`（`89e2647`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| **#2** | 采样引擎  | 接入 `JLINK_HSS_*` 硬件高速采样                              |    **已完成**    | 探针支持时启用硬件缓冲批量回传，不支持自动回退 `#1`（`89e2647`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| **#3** | 采样引擎  | 突破 1 ms 周期限制 + 真实采样率/丢帧监控                       |    **已完成**    | 支持目标 Hz / 亚毫秒周期 pacing，记录精确采样时间戳与真实速率监控（`89e2647`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| **#4** | 波形渲染  | 连续 NumPy 存储 + `O(log N)` 二分切窗 + 向量化极值抽稀       |    **已完成**    | `WatchItem` 环形缓冲+归档+多级 Min/Max 金字塔，`decimate_watch_item`（`2ea6572`、`b6aefbf`、`016e58e`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| **#5** | 历史精度  | 无损原始采样导出与历史缓存策略修复                             |    **已完成**    | CSV/历史保留完整原始时间戳与全精度浮点；标尺高精度自适应 `fmt_dt_interval`（`2ea6572`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **#6** | 波形分析  | 多子图分栏（1–4 图联动）+ 单通道归一化（0–1）                |    **已完成**    | 支持 1–4 联动子图、加减快捷按钮、空画布多子图网格预览与右键子图管理（`512670b`、`8ed4c4e`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| **#7** | 波形分析  | A/B 双标尺区间测量 & 统计栏                                    | **已完成 + 扩展** | 支持 `Δt`、`1/Δt Hz`、`B - A`、`RMS/均值/峰峰值`（`dd4625c`）；并扩展了 **8 模型时间函数拟合** `CurveFitDialog`（`89dac4f`、`3510dcc`）与 **A/B 区间频谱分析** `IntervalSpectrumDialog`（`dff3474`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| **#8** | 波形分析  | 示波器 Trigger 触发与 Pre-Trigger 预触发冻结                   |    **未开始**    | 计划支持上升沿/下降沿/阈值/条件表达式触发与触发前后窗口锁存                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **#9** | 波形分析  | 虚拟数学通道（Math Channels）                                  |    **未开始**    | 计划支持上位机公式派生曲线（如 `a - b`、`atan2(y, x)`、`sqrt(id^2+iq^2)` 等）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| **#10** | 波形分析  | 实时 FFT 频谱图 + XY 相平面图                                  |    **已完成**    | `FFTView`（多高点自动居中、手动频段）与 `XYPlotView`（支持变量索引直接选通道）（`928e71e`、`def447f`、`54d06a1`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **#11** | 符号内存  | 多级指针解引用（Pointer Chasing）                              |    **已完成**    | [elfsyms.py](live_debug/elfsyms.py) 环保护解析 `DW_TAG_pointer_type`；[core.py](live_debug/core.py) 展开 `p->m`/`*p`/`**pp`/`p[i]`；[qt_app.py](live_debug/qt_app.py) 每周期 `resolve_pointer_var_addr` 安全防野指针 + 合并读动态地址，自动退/复 HSS                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| **#12** | 符号内存  | 位域（Bitfield）& 枚举名（Enum）解码                           |    **已完成**    | [elfsyms.py](live_debug/elfsyms.py) 解析 `DW_TAG_enumeration_type` 与 DWARF2–5 位域偏移；[backend.py](live_debug/backend.py) 符号扩展解包与 `apply_bitfield_write` RMW 安全写回；[qt_hud.py](live_debug/qt_hud.py) 右键快选枚举                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| **#13** | 符号内存  | 多进制与特殊格式显示（Hex / Bin / ASCII / Q-format）           |    **已完成**    | [backend.py](live_debug/backend.py) `format_var_values` / `parse_formatted_value`；[core.py](live_debug/core.py) `WatchItem.set_display_format` 无损保留原始值并缩放曲线；HUD / 历史表 / 写回全链路联动                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **#14** | 调参交互  | 安全调参面板（滑块 / `+/-` 步进 / Toggle / 硬限幅）          |    **未开始**    | 替代双击文本改写，支持上下限保护与参数回滚                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| **#15** | 底层调试  | 内核控制（Halt / Run / Reset）+ HardFault 诊断                 |    **已完成**    | **1) Halt / Resume**：`jlink.halt()`/`restart()` 与 Mock 仿真时钟冻结无缝续采（`0e5b941`）；**2) Reset (Run / Halt)**：[backend.py](live_debug/backend.py) `JLinkBackend.reset_core` / `MockBackend.reset_core` 与 [qt_app.py](live_debug/qt_app.py) 顶栏 `复位 ▾`；**3) HardFault 一键诊断**：[backend.py](live_debug/backend.py) `read_fault_context` 瞬停读取 Cortex-M 别名寄存器 + SCB `0xE000ED00..0xE000ED3F` + `EXC_RETURN`/`MSP`/`PSP`/FPU/`STKALIGN` 自动展开栈帧（健康则自动恢复）、[elfsyms.py](live_debug/elfsyms.py) `CodeResolver` 函数符号与 DWARF2–5 `.debug_line` 行表反解、[fault.py](live_debug/fault.py) 异常解码与建议生成、[qt_dialogs.py](live_debug/qt_dialogs.py) `FaultDiagnosisDialog` 三标签页诊断弹窗与 Mock 故障模拟场景 |
| **#16** | 底层调试  | CMSIS-SVD 外设寄存器视图 & 原始 Memory Hex Dump                |    **已完成**    | [svd.py](live_debug/svd.py) 完整 XML 解析（`derivedFrom`、`<dim>` 数组与簇、3 种位域语法、`readAction` 标识与 `build_mock_svd_device()`）；[qt_mem_svd.py](live_debug/qt_mem_svd.py) `SvdPeripheralView`（逐寄存器安全读、跳过 `WO`/`readAction` 副作用寄存器、RMW 写回、跳转到内存）与 `MemoryHexView`（`8/16/32-bit` LE、`128B–4KB` 分页、符号/`*ptr` 定位、变动字节高亮、原地写入、`.bin`/`.txt` 导出）；[backend.py](live_debug/backend.py) Mock 外设模型（`RCC`/`GPIOA`/`TIM1`/`USART1`）与重叠写入修复；[qt_hud.py](live_debug/qt_hud.py)/[qt_app.py](live_debug/qt_app.py) HUD 右键直达内存视图                                                                                                                                                               |
| **#17** | 工程效率  | ELF 自动监听热重载 + 多工程 Profile + 离线回放                 |    **已完成**    | **1) ELF 自动热重载**：[core.py](live_debug/core.py) `refine_vars_with_dwarf` 与 [qt_app.py](live_debug/qt_app.py) 防抖监听 `_poll_elf_watch`/`reload_elf_symbols`，重编译后按变量名无缝迁移动态观测地址及结构体/指针偏移并保留样本历史与显示格式，符号移除时设 `_missing_sym` 自动避开脏地址读取；**2) 便携多工程 `.livedebug`**：`save_project_file`/`load_project_file` 相对路径序列化 `.elf`/`.svd`/`.3mf`，[qt_dialogs.py](live_debug/qt_dialogs.py) `TargetPopover`、`SettingsDialog` 与 `+` 菜单提供打开/保存/最近工程/`--project` 启动及 HUD 展开树恢复；**3) CSV 离线回放**：`import_watch_csv` + 三端入口 + `_offline` 全视图时光机回放（`07d7632`）                                                                                    |
| **#18** | 独家壁垒  | 波形 ↔ 3D 姿态「时间轴双向同步回放（时光机）」                |    **已完成**    | [core.py](live_debug/core.py) 精确历史取值与轨迹切片 `values_at`/`watch_time_bounds`/`trail_points_at`；[qt_app.py](live_debug/qt_app.py) 暂停/停止自动弹出全局回放栏、恢复/运行自动收起（顶栏 `make_play_icon`/`make_pause_icon`/`make_step_icon` 矢量胶囊控制与单「收起」键）；[qt_wave.py](live_debug/qt_wave.py) `⏱` 游标与 `Alt+左键`/中键菜单同步拖放；[qt_pose.py](live_debug/qt_pose.py) 历史轨迹点悬停时间戳徽章与点击/`Alt+左键`反向定位波形；[qt_plots.py](live_debug/qt_plots.py) XY 相图回放游标点与 HUD 同步读数                                                                                                                                                                                                                                                       |
| **#19** | 独家壁垒  | 免 ROS「URDF 多连杆关节树」DWARF 直驱数字孪生                  |    **未开始**    | 扩展 [qt_pose.py](live_debug/qt_pose.py) 多关节运动学链                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| **#20** | 独家壁垒  | 3D 目标幽灵对照体 + 物理矢量动态箭头                           |    **未开始**    | 扩展 [qt_pose.py](live_debug/qt_pose.py) 半透明幽灵体与力/推力箭头渲染                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| **#21** | 独家壁垒  | 控制回路阶跃自动评测 + 幽灵对比曲线（Tuning Studio）           |    **未开始**    | 结合写入与 [qt_wave.py](live_debug/qt_wave.py) 自动计算上升时间/超调量/稳态误差及历史幽灵对比                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| **#22** | 独家壁垒  | 异常黑匣子 + Fault 自动写保护停机 + 一键诊断报告               |    **未开始**    | 依赖 `#8` 触发器 + `#10` FFT + `#15` Fault 捕获                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| **#23** | 协同生态  | DWARF 源码行直达 + 本地 AI / MCP 调试与闭环控制接口          |    **已完成**    | **1) DWARF 变量定义位置**：[elfsyms.py](live_debug/elfsyms.py) 提取 `DW_AT_decl_file`/`DW_AT_decl_line`（结合 `DW_AT_comp_dir` 归一化与 `specification`/`abstract_origin` 回溯），`TypeNode`/`Var` 传递、`SymbolPaletteDialog` 悬浮提示展示源码位置；**2) 双支持闭环引擎**：[ai_engine.py](live_debug/ai_engine.py) 内建 `sine`/`square`/`triangle`/`step`/`chirp`/`const`、AST 白名单安全 `expr`、矩阵 `lqr` 与 `.json`/`.npz` 多层 `mlp`，并支持外部 PyTorch/ONNX 进程通过单次往返 `/controller/step` 注册 `ExternalPolicyBinding`；**3) 本地 HTTP + MCP 双模网桥**：[ai_bridge.py](live_debug/ai_bridge.py)（仅监听 `127.0.0.1`）与 [mcp.py](live_debug/mcp.py) 零依赖 stdio 网桥提供 18 个 `ld_*` 工具（读态/符号/FFT统计/SVD/HardFault/RTT/界面与3D编排/变量改写/注入与策略）；**4) 方案 X 安全体制**：默认只读+`shadow` 虚拟曲线（`ai.*`/`nn.*`），显式解锁「允许 AI 写入目标内存」后开放写入，配 `[min,max]` 硬限幅、看门狗超时自动降级与一键急停；**5) 4 卡片接口窗**：[qt_ai_dialog.py](live_debug/qt_ai_dialog.py) `AiBridgeDialog` |
| **#24** | 探针/协议 | 接入 SEGGER RTT 双向日志 & 高速二进制帧流                      |    **已完成**    | 双栈全探针方案落地（`rtt.py` + `qt_rtt.py`）：1) **`JLinkRttTransport`**：复用 `JLinkBackend` 硬件原生 `JLINK_RTTERMINAL_*`；2) **`SwdRttTransport`**：通过任意探针 `read/write` 直接扫描/解析 `_SEGGER_RTT` 控制块与环形 `WrOff`/`RdOff` 指针（兼容 `ST-Link` / `CMSIS-DAP` / `OpenOCD` / `pyOCD` / `probe-rs` / `MockBackend`）；3) 工作区 `RTT 终端` 子窗提供 ANSI 16/256/RGB 彩色渲染、关键字过滤、上下行命令行历史与 HEX 发送，以及 **JustFloat** / **Fixed** 二进制帧流自动解码成 `rtt.ch*` 虚拟通道直入波形/FFT/XY/时光机                                                                                                                                                                                                       |
| **#25** | 探针/协议 | 接入 SWO / ITM 硬件追踪（Trace Viewer）                        |    **未开始**    | 启用 `pylink` `swo_*` 接口                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **#26** | 探针/协议 | 多探针扩展（`probe-rs` / CMSIS-DAP / ST-Link / OpenOCD）     |    **已完成**    | [probes.py](live_debug/probes.py)：支持 `SEGGER J-Link`、`CMSIS-DAP`、`ST-Link`、`probe-rs`、`OpenOCD`（Tcl RPC 批量 `read_memory` 与 0.11 `mdw`/`mdb` 回退）、`pyOCD` 与远程 `GDB Server`（RLE / `NoAck` / `target.xml`），内建 Cortex-M CoreDebug 兜底支持 `Attach`/`Reset`/HardFault 诊断，并在 [qt_dialogs.py](live_debug/qt_dialogs.py) `TargetPopover` 提供一键「扫描」与驱动智能路由                                                                                                                                                                                                                                                                                                                                                                            |
| **#27** | 探针/协议 | 接入 `XRDAP` 后端（`xrdap-ffi`）支持高采与真无线           |    **未开始**    | 绑定 `xrdap-ffi` 与硬件探针                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| **#28** | 探针/协议 | 串口 / CAN / TCP / UDP 流式协议后端                            |    **未开始**    | 新增流式协议后端                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| **#29** | 固件配合  | 可选固件侧环形录制器（Recorder `c/h` 模块）                  |    **未开始**    | 面向无 SWO 芯片或电流环的超高速本地录制读出                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **#30** | 底层重构 | 采集与计算内核下沉 Rust（PyO3、gimli、probe-rs） | **已实现，部分验证待补** | ELF/DWARF、采样解码和波形抽稀已实测。可选 probe-rs 直连仅离线验证，见第 6 节。 |

### 扩展路线图（#31–#64）

以下 34 项均为待开发建议。★ 表示优先推荐，编号用于追踪需求，实施顺序见第 7 节。长期方向是联通 LiveDebug、HeavyEngineer_RUA 和 MuJoCo，将实机观测、仿真对照、控制分析与经授权的实验放在同一工作区。

| 编号 | 方向 | 功能 | 预期能力 |
| --- | --- | --- | --- |
| #31 ★ | 波形分析 | 波特图与系统辨识 | 对输入与反馈做扫频分析，估计幅频和相频响应。 |
| #32 | 波形分析 | 时频瀑布图 | 展示频谱随时间的变化，定位机械振动。 |
| #33 ★ | 波形分析 | 信号延迟分析 | 估算目标与反馈的时延和相关性。 |
| #34 | 波形分析 | 在线数字滤波器设计 | 配置低通、高通和陷波器，对照滤波前后的波形。 |
| #35 | 波形分析 | 状态机时间轴 | 展示枚举跳转、各状态驻留时间及事件顺序。 |
| #36 | 波形分析 | 多次实验叠加 | 对齐多组历史数据的时间轴并叠加比较。 |
| #37 ★ | 控制与电机 | PID 自动整定 | 基于实验数据推荐 PID 参数。 |
| #38 ★ | 控制与电机 | FOC 分析面板 | 展示 Clarke/Park 变换、电流矢量和 d/q 轴分量。 |
| #39 | 控制与电机 | 电机参数辨识 | 估计电阻、电感、转动惯量与摩擦系数。 |
| #40 | 控制与电机 | 控制器参数版本管理 | 保存参数组及对应实验结果，支持比较和回滚。 |
| #41 | 控制与电机 | 卡尔曼滤波分析 | 对比原始量、预测值、融合值与残差。 |
| #42 | 控制与电机 | 在线算法原型验证 | 在上位机运行控制算法，与 MCU 的实际输出对比。 |
| #43 ★ | 机器人 | 多板同步调试 | 同时连接底盘、云台和机械臂等主控，对齐采样时间。 |
| #44 ★ | 机器人 | 机械臂运动学分析 | 分析正逆运动学、末端轨迹、工作空间与奇异点。 |
| #45 | 机器人 | 实时坐标系可视化 | 显示各关节坐标系和坐标变换关系。 |
| #46 | 机器人 | 轨迹跟踪精度评估 | 对照目标和实测轨迹，统计位置及姿态误差。 |
| #47 ★ | 机器人 | MuJoCo 仿真联动 | 同步仿真与实机的机器人状态。 |
| #48 | 机器人 | 碰撞与关节限位预警 | 检测模型干涉、关节越界和危险姿态。 |
| #49 | 机器人 | 相机画面同步 | 在统一时间轴上回放视频、波形和 3D 模型。 |
| #50 ★ | 底层调试 | FreeRTOS 任务监视 | 查看任务状态、优先级、栈余量和 CPU 占用率。 |
| #51 ★ | 底层调试 | 中断与任务时序分析 | 显示中断嵌套、任务抢占及执行耗时。 |
| #52 | 底层调试 | ELF 与固件一致性检测 | 核对版本或可读固件片段，预防符号地址错配。 |
| #53 | 底层调试 | CAN 总线分析器 | 基于 #28 解码 DBC、统计总线负载和诊断节点掉线。 |
| #54 | 底层调试 | 内存使用分析 | 展示堆栈布局、内存变化，提供栈溢出预警。 |
| #55 | 底层调试 | 固件烧录管理 | 串联编译、烧录、复位和 ELF 重载。 |
| #56 | 底层调试 | 调试操作记录 | 记录变量修改、寄存器写入及操作时间。 |
| #57 ★ | AI 与 RUA | AI 自动故障分析 | 结合源码、波形、寄存器与历史记录定位异常。 |
| #58 ★ | AI 与 RUA | AI 自动调参 | 在明确授权的参数范围内运行实验、评估并迭代。 |
| #59 | AI 与 RUA | AI 实验编排 | 从自然语言生成多步测试与分析流程。 |
| #60 ★ | AI 与 RUA | 神经网络策略对比 | 用相同历史输入比较各版本输出与推理耗时。 |
| #61 | AI 与 RUA | 强化学习数据集采集 | 记录观测、动作和奖励等训练数据。 |
| #62 | AI 与 RUA | Sim2Real 差异分析 | 量化仿真和实机的动态响应差异。 |
| #63 | AI 与 RUA | 自动化回归测试 | 固件更新后自动检验控制精度与性能退化。 |
| #64 ★ | AI 与 RUA | RUA 实验工作区 | 集成视觉、机器人状态、AI 决策与实测执行反馈。 |

### 路线图之外已完成的重要工作

1. **桌面多窗口工作区重构**（`928e71e`、`def447f`、`54d06a1`）：从固定分栏升级为 `WorkspaceStage` + `WorkspaceSubWindow` 桌面系统，支持顶部窗口总栏、8 向拖放缩放、屏幕边缘贴靠分屏、几何动效、空白 3D 窗口、`TargetPopover` 目标工作区预设，以及 `HudWatchOverlay` 浮动观察胶囊（拖拽排序、行内写入、姿态绑定）。
2. **整体渲染帧率深度优化**（`b6aefbf`、`2339a86`、`016e58e`、`b3589c2`、`c204d8d`）：
   - 波形从 `QPainterPath` 切换至 `QLineF` 批量绘制，并新增 OpenGL GLSL 4x MSAA 实例化渲染 `_GLWaveRenderer`；
   - 修复采样线程 GIL 自旋饥饿、消除冗余双重毛玻璃截图与 `O(N)` 表格重建；
   - 3D 模型改为多进程异步解析与 `.npz` 磁盘缓存、`O(N)` 顶点聚类抽稀、单次合批渲染，并修复暂停时历史轨迹迁移异常；
   - 整体降低浅色模式与桌面毛玻璃过度亮度，统一 Material 3 视觉体系。
3. **主背景无条纹渲染与自定义背景设置 + 采集生命周期重塑**（`0e5b941`）：
   - 解决深色放射渐变 8-bit 色阶条纹问题，引入向量化 `float32` + 交错梯度噪声（IGN）抖动算法；
   - 在设置中新增 **「桌面背景」第 3 标签页**（图片导入、cover/contain/stretch/center 适应模式、模糊半径 `0–40 px`、背景透明与暗角蒙版、`bg_win_opacity` 子窗画布透明）；
   - 彻底理顺采集按钮状态机与 MCU 内核级暂停语义。
4. **启动自动检查更新、Windows 10/11 适配与图形安装向导**（`6129138`、`3899003`、`c30b9e9`）：
   - 新增 [updater.py](live_debug/updater.py) 与 `UpdateDialog`，启动静默检查 `Oxideeee/LiveDebug` 更新，最新版不弹窗、发现新版支持一键升级/跳过，并兼容旧个人/旧组织地址迁移及 GitHub API 限流降级；
   - Windows 适配注册表/多盘符/PATH/STM32CubeIDE J-Link DLL 搜索、64/32 位位数误配提示、`%APPDATA%` 配置路径、高分屏/`OpenGL` 安全回退与不截断 `show_message_box`；
   - 提供零依赖 PowerShell WinForms 安装器 [installer/Install-LiveDebug.ps1](installer/Install-LiveDebug.ps1)、[Install-LiveDebug.bat](Install-LiveDebug.bat)、跨平台 [install_wizard.py](install_wizard.py) 与 Inno Setup 脚本 [packaging/windows_installer.iss](packaging/windows_installer.iss)。
5. **全新启动隔离、交互修复、毛玻璃实时透视同步与全链路流畅动效**（`4bff7c5`、`c37d651`）：
   - 启动/退出不继承上次遗留窗口与旧变量，切换 ELF 自动清理旧观测并在同工程保留变量；
   - 窗口编号 `1..N` 复用已关闭最小空闲序号；设置修改统一点击「应用/确定」才写入持久化并刷新；
   - `BackdropRefreshWatcher` + `backdrop_sig()` 在移动波浪下动态同步毛玻璃背景，`DialogOpenAnimator` 为全部弹窗增加 `OutCubic` 渐显动效；
   - 修复 HUD 内联改值框左移覆盖变量名/窗口标签及底字透出（[qt_hud.py](live_debug/qt_hud.py) `_inline_edit_rect` + `retainSizeWhenHidden`）；
   - 优化动画期间每帧缓存/FBO/NumPy 渐变重建（[qt_theme.py](live_debug/qt_theme.py) LRU 缓存淘汰、`paint_cached_canvas_frame`、抽屉单次毛玻璃切片复用、单驱动 `QVariantAnimation` 与轻量过渡底图），显著降低掉帧。
6. **高刷采集节拍稳定性与 DAPLink / J-Link 全链路调优**（`e9bf55e`–`1ca5c5f`）：
   - OpenOCD 子进程防 `stdout` 管道写满卡死、零拷贝 `eval_raw`、`_ld_p` 6 字节裸过程缓存与 `PollPacer` 闭环追赶/自适应休眠补偿；
   - 波形局部叠层曝光复用 `_frame_pix` 避免 30 Hz HUD 触发 80+ FPS 冗余 OpenGL 读回；
   - 修复 `JLinkBackend.connect()` 后 `pylink` 重置时钟至 `2000 kHz` 的隐患，支持超限 HSS 动态旁路切换 SWD 并降低主/采线程 GIL 抢占，实物 `CMSIS-DAP` 与 `J-Link V9` 均达 `2000 Hz` 满频稳采。

---

## 4. 代码库全貌与近期已修改文件清单

核心包与测试代码分别位于 `live_debug/` 和 `tests/`。Rust 扩展见 [native/src/](native/src/)，性能对照脚本见 [benchmarks/](benchmarks/)。

### 4.1 核心包模块地图（`live_debug/`）

| 文件                                                                                |  行数  | 核心职责与主要类/符号                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| :---------------------------------------------------------------------------------- | :----: | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [native.py](live_debug/native.py) | 45 | 可选扩展加载、API 检查和静态采样计划。 |
| [core.py](live_debug/core.py)                                                        |  3162  | 主题预设与配置持久化（`cfg_version=7`、`AppData`/`XDG` 兼容、含 `default_probe`/`default_probe_target`/`recent_svds`/`recent_projects`/`auto_reload_elf`/`adaptive_poll_pace`）；双环闭环节拍与自适应 `sleep` 过冲校准 `PollPacer`（`0.85 ms` 最小休眠门限，解耦跳拍遥测与 `max(15 ms, min(50 ms, 40 周期))` 追赶窗口）；DWARF 展开 `children_of`/`resolve_var` 与共用精炼 `refine_vars_with_dwarf`（保留 `decl_file`/`decl_line`）；`WatchItem`（含 `_offline`/`_missing_sym` 标记、环形+归档+金字塔+`set_display_format`）；`decimate_watch_item`；时光机历史查找 `values_at`/`watch_time_bounds`/`trail_points_at`；A/B 统计与 8 模型拟合；CSV 导出/导入与 `.livedebug` 便携工程读写 `save_project_file`/`load_project_file` |
| [backend.py](live_debug/backend.py)                                                  |  2299  | `Var`（含 `decl_file`/`decl_line`）、`resolve_pointer_var_addr`（动态防野指针）、`apply_bitfield_write`（RMW 安全写入）、`format_var_values`/`parse_formatted_value`（Dec/Hex/Bin/ASCII/Enum/Q15..Q31）；`ReadRegion`/`coalesce_read_regions`；`MockBackend`（含可重入 `_io_lock`、真实 32 位 `_SEGGER_RTT` 控制块与 Up0 ANSI 日志/Up1 JustFloat 3 通道流/Down0 命令回显、`demo_ptr`/`demo_state`/`demo_flags`/`demo_q15`、`trigger_mock_fault`/`reset_core` 与 `_seed_demo_peripherals()`）与 Windows/Linux `JLinkBackend`（HSS + `ReadMemEx` 缓存 + 线程安全 `rtt_start`/`rtt_stop`/`rtt_list_buffers`/`rtt_read`/`rtt_write` + 断连自动 `rtt_stop` + 重设 SWD 时钟/MMIO 保护/`halt_core`/`resume_core`/`reset_core`/`read_fault_context`）  |
| [probes.py](live_debug/probes.py)                                                    |  2836  | `#26` 多探针抽象与扩展层：`PROBE_DEFS` / `normalize_probe_id` / `create_probe_backend` / `discover_connected_probes`（融合 `pyocd`、`probe-rs list`、`ST-LINK_gdbserver -q`（带 `-cp` 与 `ST-LINK:<SN>`）与 Linux USB sysfs）；`_PipeTailDrainer` 持续管道排水；`OpenOCDTclClient`（零拷贝接收）+ `OpenOCDBackend`（`_ld_p` 6 字节裸调用、0.11 回退）；`GdbRspClient`（`NoAck`、RLE、`target.xml`）+ `GdbServerBackend` / `ProbeRsBackend` / `STLinkGdbServerBackend`（路由器首位兼健康自动恢复运行）/ `PyOCDBackend` / `MultiProbeRouterBackend` 与 `_CoreDebugMixin`                                                                                                                                  |
| [elfsyms.py](live_debug/elfsyms.py)                                                  |  797  | `Symbol`、`TypeNode`、`CodeLocation`、`CodeResolver`、`list_symbols`、`load_dwarf_types`（含 `(cu, die)` 环保护指针、DWARF2–5 Bitfield/Enum 与 `DW_AT_decl_file`/`DW_AT_decl_line` + `comp_dir` 归一化提取）、`load_dwarf_decl_locations`、`load_code_resolver`/`resolve_code_addresses`（`SHF_EXECINSTR` + Thumb 位掩码 + DWARF2–5 行号）、`infer_dtype`                                                                                                                                                                                                                                                                                                                                                                                           |
| [fault.py](live_debug/fault.py)                                                      |  520  | `#15` Cortex-M HardFault 一键诊断核心：`MOCK_FAULT_SCENARIOS`、`FaultFinding`、`FaultReport`、`analyze_fault_snapshot()`、`format_fault_report()`，解码 `HFSR`/`MMFSR`/`BFSR`/`UFSR`、`MMFAR`/`BFAR` 地址区段与邻近变量匹配、堆叠 `PC`/`LR` 及栈回溯候选地址源码定位                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| [rtt.py](live_debug/rtt.py)                                                          |  845  | `#24` SEGGER RTT 跨探针传输与协议层：`RttBufferDesc`/`RttControlBlock`/`parse_rtt_cb`/`scan_rtt_cb`/`resolve_rtt_symbol_addr`、`JLinkRttTransport`（原生 `JLINK_RTTERMINAL_*`）与 `SwdRttTransport`（跨探针环形队列绕回安全读写 + 写屏屏障顺序提交指针）、`create_rtt_transport`、`AnsiStyleState`/`parse_ansi_segments`（流式 16/256/RGB ANSI SGR 解码）、`RttStreamDecoder`（JustFloat 自动检测通道与半包重同步 + Fixed 定长多类型可选帧头解码）                                                                                                                                                                                                                                                                          |
| [svd.py](live_debug/svd.py)                                                          |  881  | 标准 CMSIS-SVD XML 解析器（`SvdDevice`/`SvdPeripheral`/`SvdRegister`/`SvdField`/`parse_svd_xml`/`load_svd_file`，支持 `derivedFrom`、`<dim>` 数组与簇、3 种位域语法、`readAction` 与枚举解码）、`discover_svd_files` 本机 STM32CubeIDE/Ozone 自动发现（跳过 `<256B` 内核占位符、按最近使用与芯片型号排序）、位域 RMW 编解码及内置 `build_mock_svd_device()`                                                                                                                                                                                                                                                                                                                                                                   |
| [mesh3mf.py](live_debug/mesh3mf.py)                                                  |  423  | 3MF/STL 解析、`O(N)` 顶点聚类抽稀、`.npz` 磁盘缓存                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| [ai_engine.py](live_debug/ai_engine.py)                                              |  595  | `#23` 闭环控制与遥测分析引擎：AST 白名单安全公式求值 `compile_safe_expr`/`eval_safe_expr`、硬限幅 `OutputMapping`、`InternalInjectorBinding`（`sine`/`square`/`triangle`/`step`/`chirp`/`const`/`lqr`/`expr`/`mlp` JSON/NPZ）、`ExternalPolicyBinding`、`ClosedLoopControllerHub`（看门狗降级与急停）及 FFT 波形统计 `summarize_watch_waveform` |
| [ai_bridge.py](live_debug/ai_bridge.py)                                              |  712  | `#23` 本地 HTTP + MCP 协议服务端：`AI_TOOL_SPECS`（18 个 `ld_*` 工具及别名规范化）、`build_schema_payload`、`build_mcp_config_snippet`、`build_ai_system_prompt`、`handle_mcp_jsonrpc` 与仅监听 `127.0.0.1` 的 `AiBridgeServer`（`/health`、`/schema`、`/state`、`/command`、`/controller/step`、`/mcp` Streamable-HTTP） |
| [ai_handlers.py](live_debug/ai_handlers.py)                                          |  1620 | `#23` 工具分发与外置策略快路径：`execute_ai_tool` 完整实现 18 个 `ld_*` 工具（DWARF 源码查询、波形统计/FFT、SVD 寄存器与 HardFault 诊断、RTT 读写、多窗口/Watch/波形/3D/XY/FFT 编排、方案 X 写入锁检查）与线程安全 `step_external_policy`（外部神经网络闭环单次往返写入+回采+虚拟通道入队） |
| [mcp.py](live_debug/mcp.py)                                                          |  182  | `#23` 零依赖 MCP `stdio` 网桥（`python -m live_debug.mcp --url http://127.0.0.1:8770`），同时兼容 NDJSON 与 `Content-Length` 帧并在离线时回退返回内置完整工具目录 |
| [qt_ai_dialog.py](live_debug/qt_ai_dialog.py)                                        |  559  | `#23` M3 透明毛玻璃 4 卡片「AI 调试接口」对话框：`AiBridgeDialog`（卡片 A 本地闭环脚本与一键影子正弦演示、卡片 B 127.0.0.1 端口启停/方案 X 写入解锁/急停按钮/MCP JSON 与启动命令复制/实时调用日志、卡片 C HTTP 脚本示例、卡片 D 动态系统提示词生成） |
| [qt_app.py](live_debug/qt_app.py)                                                    |  4805  | `LiveDebugMainWindow` 主控台：动态指针合并读 `_poll_dynamic_vars`、`PollPacer` 闭环追赶/GIL 优化/`>= 1000 Hz` 4 帧批入队、`#15` `复位▾`/`故障诊断`、`#16` SVD/Memory、`#17` CSV 导入/热重载/`.livedebug`、`#18` 时光机、`#23` AI 接口顶栏/`+` 入口、跨线程 `QEvent` 安全调度、`_poll_loop`/独立 50Hz 注入定时器与 `ai.*`/`nn.*` 虚拟流统一隔离、`#24` 工作区 `RTT 终端` 与 `_ingest_rtt_stream_frames`、`#26` 多探针 `create_probe_backend` 与共用 `_render_dirty_views` 帧率门控 |
| [qt_workspace.py](live_debug/qt_workspace.py)                                        |  1195  | `WorkspaceStage`（`WA_OpaquePaintEvent=True`、主题签名全同步 `backdrop_sig`、无残影 `_SnapPreviewOverlay`/`_TopSnapBar`、`_geom_anim_active`/`_bulk_anim_active` 快照过渡调度）与 `WorkspaceSubWindow`（壳体保持非不透明及分离时即时 `_restack_overlays()` 防止标题栏/边距残影）                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| [qt_wave.py](live_debug/qt_wave.py)                                                  |  2733  | `WaveView`、`WaveCanvasWidget`、OpenGL `_GLWaveRenderer`；1–4 联动子图、归一化、A/B 双标尺、时光机紫色 `⏱` 游标/`Alt+左键`拖放与中键菜单启动回放、动画过渡复用与同级 HUD/叠层局部重绘快速复用缓存帧 `_frame_pix`（`_explicit_dirty` + 局部脏区判断避免冗余 OpenGL 读回）、拟合/频谱叠加                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| [qt_plots.py](live_debug/qt_plots.py)                                                |  1418  | `XYPlotView`（含时光机回放游标高亮与时间戳读数）、`FFTView`、`compute_fft_spectrum`、`extract_significant_peaks`、`compute_fft_auto_range`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| [qt_pose.py](live_debug/qt_pose.py)                                                  |  2173  | `PoseView`、`PoseCanvasWidget`；多进程模型加载、GPU OpenGL/CPU 回退 3D 渲染、轨迹跟踪、时光机历史轨迹切片渲染与鼠标悬停/点击反向定位波形，及平滑透视缓存                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| [qt_mem_svd.py](live_debug/qt_mem_svd.py)                                            |  1160  | `#16` 工作区组件：`SvdPeripheralView`（SVD 下拉自动发现/最近记录/导入、双行自适应工具栏、外设筛选、MMIO 逐寄存器安全读与 `WO`/`readAction` 跳过、1-bit 翻转/枚举/RMW 写入与差异高亮、跳转内存）与 `MemoryHexView`（双行工具栏、`8/16/32-bit` LE、`128B–4KB` 分页、符号/`*ptr` 跳转、ASCII 列、delta 高亮、双击写回与 `.bin`/`.txt` 导出）                                                                                                                                                                                                                                                                                                                                                                                        |
| [qt_rtt.py](live_debug/qt_rtt.py)                                                    |  906  | `#24` 工作区组件：`RttTerminalView`（M3 半透明画布 backdrop、控制块地址自动定位/SRAM 扫描、独立后台轮询线程与 UTF-8 增量解码防中文拆字节乱码、ANSI SGR 彩色日志视窗、关键字实时过滤、上下行历史命令/HEX/CRLF 发送、以及二进制帧流开关及实时 `Hz / KB/s` 速率展示）                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| [qt_hud.py](live_debug/qt_hud.py)                                                    |  1197  | `HudWatchOverlay` 悬浮观察胶囊（多级指针/结构体展开、`expanded_names`/`refresh_expanded_children`、缺失符号提示、`retainSizeWhenHidden` 防遮挡行内写入、底栏「导入/导出」入口、右键格式/枚举/3D 绑定/内存跳转、单驱动折叠动画）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| [qt_dialogs.py](live_debug/qt_dialogs.py)                                            |  3318  | `TargetPopover`（含 `#26` 多探针下拉选择/序列号地址、`扫描` 自动识别探针、`mock_chk` 双向同步、`adaptive_chk` 超限极速自适应开关，以及 `.livedebug` 工程档案、最近工程与 ELF 热重载）、`SymbolPaletteDialog`（含 DWARF 源码定义位置悬浮提示）、`HistoryDialog`、`SettingsDialog`、`CurveFitDialog`、`IntervalSpectrumDialog`、`FaultDiagnosisDialog`、`UpdateDialog`                                                                                                                                                                                                                                                                                                                                                                                         |
| [qt_theme.py](live_debug/qt_theme.py)                                                |  2255  | `build_qss`、M3 `QPalette`、`FrostedMenu`、`RightDrawerController`、`BackdropRefreshWatcher`、全链路 `_FROST_EPOCH`/同窗零递归安全 `_fast_copy_canvas_backdrop`（直接合成非画布子窗及侧栏而不触发 `grab()`）、自动换行防裁切 `show_message_box`、`make_pause_icon`/`make_play_icon`/`make_step_icon`、LRU 底图缓存与 `paint_cached_canvas_frame`、`weakref` 生命周期安全事件过滤                                                                                                                                                                                                                                                                                                                                          |
| [updater.py](live_debug/updater.py)                                                  |  573  | GitHub Release/Commit 更新检测、Git/源码包自动升级、`git` 旧组织地址自动迁移、图标缓存覆盖刷新 `sync_installed_icons()` 与限流降级                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| [app.py](live_debug/app.py)                                                          |   76   | `LiveDebugApp` 兼容导出与 `main()` 入口封装                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| [filedialog_theme.py](live_debug/filedialog_theme.py)                                |  289  | 历史 Tk 风格化文件对话框（保留兼容；Qt 端统一使用 `ask_open_file` / `ask_save_file`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| [\_\_init\_\_.py](live_debug/__init__.py) / [\_\_main\_\_.py](live_debug/__main__.py) | 19 / 6 | 版本号 `__version__ = "0.2.2"`、内置 `vendor/` 回退路径配置、`python -m live_debug` 入口                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

### 4.2 自动化测试模块（`tests/`）

| 文件                                                                        | 行数 | 覆盖范围                                                                                                                                                                                                                                                                                                                                   |
| :-------------------------------------------------------------------------- | :--: | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [test_ai_bridge_and_mcp.py](tests/test_ai_bridge_and_mcp.py)             | 623  | `#23` GCC DWARF-4 `DW_AT_decl_file`/`line` 提取与 `SymbolPaletteDialog` 悬浮提示、AST 安全公式、LQR/`.npz` MLP/波形与 `[min,max]` 限幅、看门狗降级与急停、`AiBridgeServer` HTTP/MCP、`live_debug.mcp` `stdio` 帧兼容及离线回退，以及主窗端到端 `AiBridgeDialog`/方案 X 锁/外置神经网络闭环/SVD/Fault/3D 与多子图编排集成测试              |
| [test_backend.py](tests/test_backend.py)                                     |  78  | `pack`/`unpack`、Mock 后台读取与变量写入基础校验                                                                                                                                                                                                                                                                                       |
| [test_csv_import.py](tests/test_csv_import.py)                               | 204 | 离线 CSV/TSV 导入（`import_watch_csv` 往返向量重组、BOM/`gb18030`、单位与 Unix 时间戳、100 Hz 无时间列、Hex/Enum）及主窗时光机联动与 `_offline` 硬件防护                                                                                                                                                                             |
| [test_dwarf.py](tests/test_dwarf.py)                                         | 100 | DWARF 类型解析与结构体成员推导                                                                                                                                                                                                                                                                                                             |
| [test_filedialog.py](tests/test_filedialog.py)                               |  22  | 历史文件对话框基础校验                                                                                                                                                                                                                                                                                                                     |
| [test_mesh3mf.py](tests/test_mesh3mf.py)                                     | 129 | 3MF 解析与顶点聚类抽稀、缓存逻辑                                                                                                                                                                                                                                                                                                           |
| [test_multiprobes.py](tests/test_multiprobes.py)                             | 1153 | `#26` 多探针识别归一化/脚本映射、OpenOCD Tcl 0.12 批量与 `_ld_p` 6 字节裸过程缓存复用/失效及 0.11 `mdw`/`mdb` 回退、`GdbRspClient`（`NoAck`/RLE/`target.xml`+`xi:include`/`M` 写入/CoreDebug）、`PyOCDBackend`、`ProbeRsBackend`、路由失效转移、子进程管道排水/超时恢复、有界日志/队列防卡死及主窗实时采集与工程恢复 |
| [test_native_elf.py](tests/test_native_elf.py) | 117 | 原生与 Python 的 ELF、DWARF 2/4/5、递归类型及行表差分。 |
| [test_native_probe.py](tests/test_native_probe.py) | 121 | 直连路由、会话释放、批读和内核控制模拟。 |
| [test_native_sampling.py](tests/test_native_sampling.py) | 83 | 加载与禁用、整数精度、位域、短读和读计划切换。 |
| [test_native_wave.py](tests/test_native_wave.py) | 93 | 包络极值、归档、非连续视图及小窗口回退。 |
| [test_pose.py](tests/test_pose.py)                                           |  84  | 欧拉角/四元数矩阵转换与姿态绑定                                                                                                                                                                                                                                                                                                            |
| [test_project_and_elf_reload.py](tests/test_project_and_elf_reload.py)       | 409 | `#17` 真实 GCC DWARF-4 ELF 防抖自动热重载（地址搬迁、结构体成员偏移变化、缺失符号停止读取、恢复重新挂接）与 `.livedebug` 相对路径移植/Profile 切换集成测试                                                                                                                                                                             |
| [test_reset_and_hardfault.py](tests/test_reset_and_hardfault.py)             | 378 | `#15` 真实 GCC DWARF-4/DWARF-5 ELF 代码行号解析（含 Thumb 位掩码）、J-Link `Reset & Run`/`Reset & Halt`、`read_fault_context` 栈帧展开与健康自动恢复、全异常位解码、STM32 型号后缀归一化及失败释放 USB 句柄回归验证                                                                                                                |
| [test_rtt.py](tests/test_rtt.py)                                             | 350 | `#24` SEGGER RTT 控制块扫描与描述符解析、环形队列跨界绕回读写与满缓冲背压、ANSI SGR 增量解析、JustFloat 自动通道检测/半包重同步与 Fixed 帧头对齐解码、`JLinkRttTransport` 启停与断连清理、`MockBackend` RTT 指令回路及 `RttTerminalView` ↔ 主窗 `rtt.ch*` 虚拟流波形入图与 SWD 轮询隔离集成测试                                 |
| [test_sampling_engine.py](tests/test_sampling_engine.py)                     | 631 | 连续地址块合并读 `coalesce_read_regions`、HSS 描述符与 Mock 时钟暂停/恢复语义、`PollPacer` 休眠抖动/USB 1ms 帧惩罚与周期性 GUI 卡顿 (`6.5 ms`) 追赶恢复、Waveform 同级叠层局部曝光零 GL 重绘缓存校验、`JLinkBackend` 连线/复位重设 SWD 时钟、HSS 超限动态旁路切换 SWD 及 `adaptive_poll_pace` 全链路测试                         |
| [test_svd_and_mem.py](tests/test_svd_and_mem.py)                             | 554 | `#16` SVD 解析（`derivedFrom`/`<dim>`/`cluster`/3 种位域/`readAction`）、`discover_svd_files` 发现与匹配优先级、下拉切换与取消回滚、`SvdPeripheralView` MMIO 安全读与 RMW 写回、`MemoryHexView` 多位宽/delta 高亮/单元写回/`.bin`&`.txt` 导出，及主窗集成测试                                                          |
| [test_wave_history_perf.py](tests/test_wave_history_perf.py)                 | 318 | `WatchItem` 存储/归档/Min-Max 金字塔抽稀、CSV 无损导出与性能基准                                                                                                                                                                                                                                                                         |
| [test_symbols_formats_and_anims.py](tests/test_symbols_formats_and_anims.py) | 362 | GCC DWARF-4/2 真实 ELF 指针环/位域/枚举解析、动态指针追踪与防野指针、RMW 位域写入、多进制/Q15 曲线缩放及 `DialogOpenAnimator`                                                                                                                                                                                                            |
| [test_time_machine.py](tests/test_time_machine.py)                           | 250 | `#18` 时光机：向量历史查找、`px/py/pz` 与 `m4` 历史轨迹切片、Wave↔3D 姿态↔XY↔HUD 双向同步、暂停/停止自动弹出与恢复/收起及矢量图标校验                                                                                                                                                                                             |
| [test_updater_and_windows.py](tests/test_updater_and_windows.py)             | 692 | 更新检测、Git/ZIP 升级路径安全、Windows 注册表/盘符 J-Link 查找、`APPDATA`/字体适配、PEP 639 构建配置、图标缓存同步与安装向导（含 Windows 直接 `pythonw.exe` 启动快捷方式、`qt_app.main()` 无控制台防护与启动错误日志）                                                                                                   |
| [test_ux_fixes.py](tests/test_ux_fixes.py)                                   | 477 | 全新启动、切换 ELF 清理、窗口序号复用、设置点击「应用」隔离与 12 主题切换实时同步、顶边分屏选框零残影、非画布子窗零递归 `grab()` 与最大化窗口壳体无残影、内联改值不重叠及动效快速通道                                                                                                                                                    |
| [test_qt_app.py](tests/test_qt_app.py)                                       | 2439 | 主窗口全流程 UI 测试：多子图/归一化、桌面工作区、XY/FFT 视图、A/B 标尺、8 模型拟合、区间频谱、自定义桌面背景与停核暂停                                                                                                                                                                                                                     |

### 4.3 近期核心 Commit 脉络

- **近期关键里程碑（`47f048c`–`00fe5c2`）**：

28. `47f048c`：ST-Link 全链路优化与三探针标准化真机基准测试——(1) 修复 [probes.py](live_debug/probes.py) `_parse_host_port` 将 6 位以上纯数字 USB 序列号误判为 `127.0.0.1:65535` 端口的 Bug；(2) 修复 `ST-LINK_gdbserver -q` 漏传 `-cp` 与未匹配 `ST-LINK:<SN>` 导致 ST-Link 克隆版序列号在 sysfs 退化成 `'w'` 的问题；(3) 将 `STLinkGdbServerBackend` 调至 `stlink` 路由首位（1ch `2498 -> 3554 Hz` +42%、连接 `0.56s -> 0.11s`、4ch `2000 Hz` 零跳拍），并修复 `ST-LINK_gdbserver` `Attach`/`monitor reset` 默认停核问题（健康目标自动 `resume_core()`、Fault 现场保留停机）；(4) 完成 `Horco CMSIS-DAP`、`ST-Link V2`、`SEGGER J-Link V9.70` 三探针标准化实测并将基准表写入双语 README 与交接文档
29. `1f57ec0`：完成 **`#24` SEGGER RTT 全探针双向日志与高速二进制帧流**——(1) 新增 [rtt.py](live_debug/rtt.py) 实现双栈 RTT 传输：`JLinkRttTransport`（原生 `JLINK_RTTERMINAL_*`）与通用 `SwdRttTransport`（通过任意探针 `read/write` 直接扫描/解析 `_SEGGER_RTT` 控制块与绕回环形指针，兼顾 `ST-Link` / `CMSIS-DAP` / `OpenOCD` / `pyOCD` / `probe-rs` / `MockBackend`）；(2) 内置增量 ANSI SGR 16/256/RGB 解析与 **JustFloat**（含动态通道检测与半包重同步）/ **Fixed** 定长二进制解码；(3) [backend.py](live_debug/backend.py) 扩充 `JLinkBackend` 线程安全 `rtt_*` 生命周期方法与断连自动停止，以及 `MockBackend` 完整模拟 `_SEGGER_RTT` 上下行/波形流；(4) 新增 [qt_rtt.py](live_debug/qt_rtt.py) `RttTerminalView` 并在 [qt_app.py](live_debug/qt_app.py) 接入工作区 `+ -> RTT 终端` 与 `rtt.ch*` 虚拟流通道（直入波形/FFT/XY/3D/HUD 且豁免 SWD RAM 轮询）；(5) 新增 [test_rtt.py](tests/test_rtt.py)（8 项全通过，全库 130 项回归通过）
30. `e0281f1`：修复 Windows 安装后双击桌面快捷方式无反应的问题——(1) [install_wizard.py](install_wizard.py) `_setup_windows_launchers` 将 `Launch-LiveDebug.vbs` 改为 `utf-16`（UTF-16LE BOM）编码并在 `LiveDebug.bat` 增加 `chcp 65001 >nul`，桌面/开始菜单 `.lnk` 改为通过 PowerShell `-EncodedCommand`（UTF-16LE Base64）创建且在存在 `pythonw.exe` 时直接指向 `pythonw.exe` 启动 `main.py`（绕过 `.vbs` 文件关联劫持/WSH 策略拦截及中文路径乱码）；同步更新 [Install-LiveDebug.ps1](installer/Install-LiveDebug.ps1) 安装后直接启动路径；(2) [main.py](main.py) 与 [qt_app.py](live_debug/qt_app.py) `main()` 为 `pythonw.exe` 保护 `sys.stdout`/`sys.stderr` 为 `None` 的场景，并将启动阶段未捕获异常写入 `%LOCALAPPDATA%\live_debug\startup_error.log` 兼调用 Win32 `MessageBoxW` 弹窗提示（含缺少 VC++ 运行库诊断）；(3) [test_updater_and_windows.py](tests/test_updater_and_windows.py) 新增 Windows 启动器编码与无控制台异常日志单测（全库 131 项回归通过）
31. `e1dce68`：完成 **`#23` DWARF 源码行直达 + 本地 AI / MCP 调试与闭环控制接口（双支持 + 方案 X + 4 卡片对话框）**——(1) [elfsyms.py](live_debug/elfsyms.py) / [core.py](live_debug/core.py) / [backend.py](live_debug/backend.py) 提取 `DW_AT_decl_file`/`DW_AT_decl_line`（规范化相对路径与 `specification`/`abstract_origin` 回溯）并在 `SymbolPaletteDialog` 悬浮提示展示源码位置；(2) 新增 [ai_engine.py](live_debug/ai_engine.py) 提供正弦/方波/三角/阶跃/扫频/常数/AST 安全表达式/LQR/`.npz` MLP 内置引擎、`ExternalPolicyBinding` 看门狗、硬限幅与 FFT 波形统计；(3) 新增 [ai_bridge.py](live_debug/ai_bridge.py)、[mcp.py](live_debug/mcp.py) 与 [ai_handlers.py](live_debug/ai_handlers.py) 提供严格 `127.0.0.1` 的 HTTP + MCP 双模协议（18 个 `ld_*` 工具及 `/controller/step` 外置策略闭环快路径），落实 **方案 X**（默认只读 + `shadow` 虚拟曲线、显式解锁写权限、硬限幅、看门狗降级与急停）；(4) 新增 [qt_ai_dialog.py](live_debug/qt_ai_dialog.py) 4 卡片 M3 半透明「AI 调试接口」弹窗并接入 [qt_app.py](live_debug/qt_app.py) 主窗、`MockBackend._io_lock` 与统一虚拟流隔离；(5) 新增 [test_ai_bridge_and_mcp.py](tests/test_ai_bridge_and_mcp.py)（全库 139 项测试全通过）
32. `ea37c6a`：定位并根治 `qt_app.py` `main()` 无法启动回归（`UnboundLocalError: cannot access local variable 'sys'`）——`e0281f1` 在 `main()` 首部加入 `sys.stdout is None` 保护，而末尾 `main()` 体中遗留局部 `import sys` 将 `sys` 绑定为局部变量，导致桌面快捷方式与直接启动必现崩溃并记录至 `~/.config/live_debug/startup_error.log`；删除冗余局部 `import sys`、AST 全量扫描 `live_debug/` 无其余遮蔽，并在 `test_updater_and_windows.py` 增加 `qt_app.main()` 无控制台单测及 `DISPLAY=:1` 实机启动验证（全库 140 项回归全通过）
33. `055e9ca` / `842b846` / `00fe5c2`：引入 [AGENTS.md](AGENTS.md) AI 协作与署名规范；将官方仓库与自动更新/安装地址统一迁至 `Oxideeee/LiveDebug`——(1) [updater.py](live_debug/updater.py) `GITHUB_OWNER` 切换为 `"Oxideeee"`，并将 `github.com/sut-dts/livedebug` 与 `github.com:sut-dts/livedebug` 纳入 `_LEGACY_REPO_FRAGMENTS` 以兼容旧克隆在自动更新时自动迁回新地址；(2) 同步更新 [Install-LiveDebug.ps1](installer/Install-LiveDebug.ps1)（保持 UTF-8 BOM + CRLF）、[windows_installer.iss](packaging/windows_installer.iss)、[qt_app.py](live_debug/qt_app.py) `AppUserModelID`（`"Oxideeee.LiveDebug"`）与中英双语 README（含贡献者名单），并在 [test_updater_and_windows.py](tests/test_updater_and_windows.py) 增补 `SUT-DTS` 旧地址迁移单测（全库 141 项回归全通过）

<details>
<summary>展开早期迭代明细（PySide6 落地至 v0.2.2 门面升级，提交 1–27）</summary>

1. `9f6512d` / `255a9e1`：PySide6 HUD + 3D 姿态初始版本及 README 文档更新
2. `2ea6572` / `89e2647`：P0 组合落地（`#1` 合并读、`#2` HSS、`#3` 亚毫秒 Hz、`#4` NumPy 金字塔、`#5` 无损历史导出）
3. `b6aefbf` / `2339a86` / `016e58e` / `b3589c2`：波形 `QLineF`/GLSL 实例化渲染、消除 GIL 自旋与双重截图、多进程 3D 加载与 `.npz` 缓存
4. `512670b` / `8ed4c4e`：`#6` 1–4 联动多子图分栏 + 单通道 0–1 归一化 + 空画布网格管理
5. `928e71e` / `def447f` / `54d06a1` / `c204d8d`：桌面多窗口工作区、`#10` XY 相图 + FFT 频谱、暗夜微光背景与整体帧率大幅优化
6. `dd4625c`：`#7` 波形 A/B 双标尺区间测量与底部统计栏
7. `89dac4f` / `dff3474` / `3510dcc`：A/B 区间 8 模型拟合、区间 FFT 频谱、多子图下拉防抖与拟合叠加过滤
8. `0e5b941` / `9c8c4a3`：主背景无条纹抖动与缩放接缝修复、桌面背景页、`#15` Halt/Resume 内核暂停
9. `6129138` / `3899003` / `c30b9e9`：自动检查更新、Windows 10/11 适配、图形安装器与 Inno Setup 脚本
10. `4bff7c5` / `c37d651` / `e959890`：全新启动与切换 ELF 隔离、窗口序号复用、设置点击「应用」生效、毛玻璃动态透视同步、弹窗平滑动效、`#11`–`#13` 符号/格式增强、HUD 内联改值不遮挡与动效帧率全链路优化
11. `3387587` / `239a0d4`：完成 **`#18` 波形 ↔ 3D 姿态「时间轴双向同步回放（时光机）」**，随后重塑为暂停/停止自动弹收矢量回放栏、修复顶边选框拖影残留与 12 套主题切换下 HUD 胶囊/设置窗毛玻璃同步问题
12. `c009385` / `549c496`：完成 **`#16` CMSIS-SVD 外设寄存器视图 & 原始 Memory Hex Dump**；随后将 SVD 升级为自动扫描本机 STM32CubeIDE/Ozone `.svd` + 最近记录 + 型号匹配的下拉/导入选择与双行工具栏，并根治非画布子窗引发的同窗 `stage.grab()` 递归重绘及 `WorkspaceSubWindow` `snap_zone="full"` 设置 `WA_OpaquePaintEvent=True` 导致的标题栏/边距残影花屏问题
13. `07d7632` / `2fb598e`：完整交付 **`#17`（CSV 离线导入与全视图时光机回放 + ELF 自动防抖热重载 + 便携 `.livedebug` 多工程配置）**，支持重编译后自动迁移动态观测地址/DWARF 子成员、跨目录相对路径工程分享与 `--project` 启动恢复
14. `0bde58d`：完成 **`#15`（MCU Reset Run/Halt + ARM Cortex-M HardFault 一键诊断与 ELF/DWARF 源码定位）**，并根治关闭主窗缺少 `WA_DeleteOnClose` 时后台采集线程触发 Python GC 跨线程析构 C++ `QWidget` 导致的 `SIGSEGV` 竞态问题
15. `6d02d14`：修复 `TargetPopover` 预置型号与 SEGGER 芯片库命名不匹配问题（`STM32H723VG`/`STM32H743VI`），并在 `JLinkBackend` 增加 STM32 封装后缀自动归一化及连接失败时自动释放 USB 句柄，避免反复报错锁定探针
16. `62a3c98`：完成 **`#26` 多探针扩展（`CMSIS-DAP` / `ST-Link` / `probe-rs` / `OpenOCD` / `pyOCD` / `GDB Server`）**，新增 [probes.py](live_debug/probes.py) 与 `TargetPopover` 探针切换/自动扫描界面，并通过本地真实 TCP OpenOCD/GDB 服务集成验证全链路 Attach 采样、Reset 与 HardFault 诊断
17. `e9bf55e`：修复长期运行 OpenOCD / GDB 子进程因 `stdout` 管道 64 KB 写满触发内核 `pipe_write` 阻塞卡死与 Tcl/GDB 超时脏流级联阻塞问题；同步限制日志块上限 (`1500`)、`250 Hz` 定时器与时间片排空防高刷 UI 假死，并修复错误弹窗换行裁切
18. `9b83458`：优化高频 SWD 轮询与修复跨探针持续「跳拍」——修正 `_poll_loop` 未按 `skip_inc` 推进 `next_t` 引发的 `1+2+3+4` 级联虚增计数，改用 `advance_poll_pacing` 重锚定与 OS 唤醒抖动容错；新增 OpenOCD Jim Tcl 编译过程缓存 `proc _ld_p` 降包耗时；新增「超限自动按探针极速采样」配置 (`adaptive_poll_pace`) 与状态栏实测/目标频率悬停诊断提示
19. `3c99cc6`：修复 `adaptive` 模式在 GUI/OS 瞬间抖动后丢弃相位导致 1000 Hz 实测掉至 ~677 Hz 的问题，改为保留 1 周期追赶窗口；采集期间降低 Python GIL 切换间隔至 `0.5 ms`、`_drain_timer` 调整为 `8 ms` (`125 Hz`) 并跳过 `< 120 us` 易触发 USB/OS 抖动的微睡眠；同步隔离 `test_multiprobes.py` OpenOCD 失败测试避免接触本机在连硬件探针
20. `2f94e27`：将波形 `gate_w` 屏幕重绘上限封顶至 `125 FPS` (`>= 8 ms`)，防止用户误设 `wave_hz = 1000` 触发 333 次/秒 OpenGL FBO 读回占用 ~77% CPU 抢占 SWD 轮询，并在设置及波形参数框补充显示帧率与真实采样率分离说明
21. `d28e83a`：解决设置 `2000 Hz`/`1000 Hz` 反掉速为 `1000 Hz`/`600 Hz` 的问题——新增 `PollPacer` 将跳拍计数时钟与节拍追赶时钟彻底分离（保留 10 周期追赶信用，不再因 `skip_inc` 丢弃相位陷入反复睡眠-失帧循环）并加入 EWMA `sleep_bias` 唤醒过冲自适应抵消；将 `_ld_p` 升级为自包 `catch` 的 6 字节裸调用；`>= 500 Hz` 采集中将波形/3D 界面刷新动态降载至 `~66/31 FPS`，实测 CPU 由 ~80% 降至 ~46%
22. `c813bf6`：进一步优化 2000 Hz 链路瓶颈——将 `PollPacer.compute_sleep_s` 最小休眠门限提高至 `0.85 ms` 以避免在 2000 Hz (`0.5 ms`) USB 突发中误入微休眠打断 `1 ms` USB 流水线；新增 `OpenOCDTclClient.eval_raw` 零拷贝接收快路径与 `_PACK_U32`/`struct.pack` 单次编解码；在 `>= 1000 Hz` 非 Mock 采集中启用 4 帧/`2 ms` 批入队，降 4 倍线程锁唤醒开销
23. `acbd643`：基于实物 `Horco CMSIS-DAP` + `STM32F407IG`（`UserCtl.livedebug`，`SWD×2 @ 4000 kHz`）在真实 `DISPLAY=:1` X11 环境下的 Profiling 验证与根治——(1) 将 `PollPacer` 追赶欠债窗口由 `10 * p`（5 ms）放宽至 `max(15 ms, min(50 ms, 40 * p))` 并限定 `sleep_bias` 上限 `min(2.0 ms, 0.8 * p)`；(2) `WaveCanvasWidget` 新增 `_explicit_dirty` 并在非显式脏置且局部叠层曝光时直接复用缓存 `_frame_pix`，消除 30 Hz `HUD` 触发的 81–85 FPS 冗余 OpenGL 读回；真机 X11 实测稳跑 `2000/1000 Hz`
24. `1ca5c5f`：基于实物 `SEGGER J-Link V9.70`（`SN 29734569`、`USB 12 Mbps` + `STM32F407IG`）定位并根治 J-Link 最高被锁死在 `1000 Hz` 的两大原因与界面 GIL 抢占——(1) 修复 `JLinkBackend.connect()` 调用 `pylink.JLink.connect()` 默认 `speed='auto'` 把用户 `4000/8000/12000 kHz` 覆盖重置为 `2000 kHz`（实测 `863–1007 Hz`）的隐藏 Bug，`connect()` / `reset()` 后立即重设并支持连接态 `set_speed()` 热更新，同时缓存 `JLINKARM_ReadMemEx` 原型与复用 ctypes 读缓冲 (`ctypes.string_at`)；(2) `_poll_loop` 在目标频率高于探针 `hss_caps["max_freq"] * 1.05`（V9.70 为 `1000 Hz`）时自动动态旁路 HSS 切换 SWD 块合并轮询（降频回 `<= max_freq` 自动恢复 HSS）；(3) 非 Mock 轮询期将 Python GIL 切换间隔降至 `0.1 ms`，并在 `>= 1000 Hz` 实机采集中将界面限帧收紧至 `31 FPS` 波 / `22 FPS` 3D 释放 GIL；`12000 kHz` 下真机 `DISPLAY=:1` 实测单变量最高达 `4109–4361 Hz`（`2000 Hz` 稳定）、`UserCtl` 双变量全屏/分屏稳达 `1996–2052 Hz`（`skip=1`）
25. `704fe8f`：修复 Windows 安装卡死与 `BuildBackendWarning`——(1) [pyproject.toml](pyproject.toml) 迁移至 PEP 639 `license = "MIT"` / `license-files = ["LICENSE"]` 并声明 `requires = ["setuptools>=77.0.0", "packaging>=24.2"]`，消除 `setuptools>=77` 隔离构建弃用警告及 `packaging<24.2` 缺依赖报错；(2) [Install-LiveDebug.ps1](installer/Install-LiveDebug.ps1)（保持 UTF-8 BOM）与 [install_wizard.py](install_wizard.py) 改为子进程异步流式日志（避免 WinForms 主线程冻结、控制台 QuickEdit 误触挂起及全量缓冲无输出），新增默认勾选的清华 PyPI 镜像加速与失败自动回退官方源机制、`pip < 22.0` 按需升级与 64 位 Python 校验
26. `294f500`：门面与图标全面升级——(1) 新增 `7C` 极简几何矢量图标（`L` 字样过渡示波脉冲曲线，更新 [assets/icon.svg](assets/icon.svg)、[assets/icon.png](assets/icon.png)、[assets/icon.ico](assets/icon.ico)）；(2) 参考 Cherry Studio 排版重写中英双语 [README.md](README.md) 与 [README_zh.md](README_zh.md)，同步更新 [pyproject.toml](pyproject.toml) 包描述，并将「优先跨领域参考成熟开源项目并先征询意见」沉淀入第 2.1 节协作规则
27. `71f4476`：升级版本号至 `0.2.2` 并完善图标缓存刷新与进程图标绑定——(1) [qt_app.py](live_debug/qt_app.py) 启动设置 Windows `SetCurrentProcessExplicitAppUserModelID("SUT-DTS.LiveDebug")`（已于 `00fe5c2` 迁为 `"Oxideeee.LiveDebug"`）与 `QApplication.setWindowIcon`；(2) [updater.py](live_debug/updater.py) 新增 `sync_installed_icons()`，更新后自动覆盖 `~/.local/share/icons/hicolor/` 并刷新 `gtk-update-icon-cache`（Windows 下调用 `SHChangeNotify`/`ie4uinit.exe`）；(3) [install_wizard.py](install_wizard.py) 兼容 OneDrive 重定向桌面路径与自动刷新图标缓存；同步完成 GitHub About 简介与 14 个 Topics 设置

</details>

---

## 5. 关键技术决策与已解决的重要坑位

### 5.1 渲染、图像与合成体系

1. **无条纹背景合成（Band-Free Backdrop）**：
   - 原 `QRadialGradient` 8-bit 渲染在深色暗夜背景上会出现明显同心圆色阶条纹。
   - 改为在 `paint_desktop_backdrop` / `paint_canvas_backdrop` 中采用 **向量化 `float32` 光晕计算 + 交错梯度噪声（Interleaved Gradient Noise, IGN）抖动** 后量化，彻底消除色阶环；
   - 背景图与透明度/暗角蒙版分离缓存（`invalidate_backdrop_caches` / `_BG_IMG_CACHE`），拖动滑块时无需重复执行耗时的图片高斯模糊与重采样。
2. **子窗画布半透明合成（`bg_win_opacity < 100`）**：
   - 子窗画布半透明时，必须关闭 `WA_OpaquePaintEvent`，将离屏帧缓存 `_frame_pix` 以 `Qt.transparent` 填充，并在 `paint_canvas_backdrop` 中使用 `QPainter.CompositionMode_Source` 清透底色，否则残影会逐帧叠加；
   - `WorkspaceStage` 对非矩形圆角子窗使用 **区域差集环形投影**（仅在窗口外围绘制阴影而不渗入半透明画布内部）；
   - `HudWatchOverlay` 作为工作区悬浮胶囊，参考背景已修正为指向父级 `WorkspaceStage`，避免与底层子窗透明冲突。
3. **高帧率保障要点**：
   - 波形绘制在 CPU 端采用 `QLineF` 批量提交，GPU 端通过 `_GLWaveRenderer` 使用 4x MSAA 与 GLSL 实例化渲染；
   - `WatchItem` 存储分层为 **高精度最近环形缓冲 + 历史归档段 + 多级 Min/Max 金字塔**，绘图与 A/B 截取均为 `O(log N)`；
   - 3D 网格通过多进程预处理与 `.npz` 缓存落盘，彻底避免大 3MF/STL 解析阻塞主 UI 线程。

### 5.2 Qt / PySide6 / Shiboken 坑位记录（后续修改务必注意）

1. **`QMenu.addAction` Lambda 默认参数陷阱（`dff3474`）**：
   - Qt 的 `QAction.triggered(bool checked = False)` 会向 Python lambda 传入第 1 个位置参数 `bool`。
   - **规范**：所有菜单动作 lambda 若需绑定循环变量或默认参数，必须显式保留首位布尔占位（如 `lambda _chk=False, key=k: ...`），否则 `checked` 会覆盖第一个默认参数导致点击毫无反应（此前高斯拟合菜单无响应即由此引发）。
2. **高频定时刷新冲毁下拉弹窗（`3510dcc`）**：
   - `_on_cursor_stats` 以约 15 Hz 周期性执行，若直接调用 `var_cb.clear()` 重建选项，会在用户展开下拉菜单或切换通道的瞬间强行关闭弹出列表并重置索引。
   - **规范**：使用 `_ChannelComboBox`、`view().isVisible()` 检测弹窗展开状态、`_sync_combo_items` 原地同步，并通过 `_last_ab_key` / `_last_ab_vars` 做变更差分门控；多子图叠加拟合线也按当前子图通道列表 `ov_name in sp_items` 过滤显示。
3. **QSS 无选择器通配覆盖子控件（`0e5b941`）**：
   - 在容器上写裸 `setStyleSheet("background: transparent;")` 会无差别继承并破坏内部的 `QPushButton#primary` 等控件样式；必须严格使用对象选择器限定作用域（例如 `QWidget#settingsTab { background: transparent; }`）。
4. **测试补丁虚函数分派（`FrostedMenu.exec`）**：
   - 由于 Shiboken 对 C++ 虚函数的分派机制，测试中不要去 monkeypatch 基类 `QMenu.exec`，而应直接 patch `FrostedMenu.exec`。
5. **PySide6 多线程与 C++ `QWidget` 关闭生命周期（必守）**：
   - 顶层 `LiveDebugMainWindow` 必须启用 `Qt.WA_DeleteOnClose` 并在 `closeEvent()` 中停表、关闭附属弹窗与菜单、终止后台线程；否则带有循环引用的未删主窗可能在后续窗口/测试开启 `_poll_loop` 后台线程触发 Python 周期性 GC 时，从非 GUI 线程调用 C++ `~QWidget()`，与主线程 Qt `PolishRequest`/事件分发竞态诱发 `SIGSEGV`。
   - 所有依赖 Qt 控件存活的延迟 `QTimer.singleShot`（例如状态/按钮恢复、异步 `update()`/`reposition()`）必须传入 `QObject` 接收者上下文或使用 `weakref` / 父子 `QTimer`，且事件过滤器（`_ComboGlassFilter`、`BackdropRefreshWatcher`、`DialogOpenAnimator`）统一使用 `weakref`，防止 `WA_DeleteOnClose` 提前析构后触发 `Internal C++ object already deleted` 或 `destroyed` lambda 循环引用。

### 5.3 数学拟合与频谱分析精度

1. **A/B 区间 8 模型时间函数拟合（`core.py` `fit_interval_curve`）**：
   - 统一以相对区间起点时间 `Δt = t - t_A` 建模，支持 `linear`、`poly`、`sine`、`damped_sine`、`exp`、`log`、`power`、`gaussian` 共 8 类模型；
   - 针对 `sine` / `damped_sine` / `gaussian` / `exp` / `power` 等对初值敏感的非线性模型，引入**基于线性最小二乘或 FFT 主频的多种子预条件初始化 + 有界 `scipy.optimize.curve_fit`**，并在 `CurveFitDialog` 中做了参数调节防抖自动拟合。
2. **A/B 区间频谱分析（`qt_dialogs.py` `IntervalSpectrumDialog`）**：
   - 严格切片 `[t_a, t_b]` 区间内真实采样时间与数值执行去直流、加窗与高零填充 FFT，仅针对当下选中窗口片段识别显著频率峰值，不混入区间外历史波形。

### 5.4 采集生命周期与 MCU 内核级暂停语义（`0e5b941`）

- **停止（`■ 停止`）**：停止采集循环并冻结当前画面与统计数据，**保持探针/Mock 连接不断开**，方便随时查看历史或准备下一次重测。
- **运行（`▶ 运行`）**：运行前先清零各视图旧曲线/历史缓存与时钟基准，再立即开始全新一轮采集。
- **断开（`断开`）**：若 MCU 当前处于 Halt 停核状态则先自动恢复运行（`resume_core()`），随后关闭探针连接并清空绘图界面。
- **暂停（`Space` / 暂停按钮）—— 真内核级停机**：
  - `JLinkBackend` 调用 `jlink.halt()` 真正挂起单片机内核，记录当前 `R15 PC`；恢复时调用 `jlink.restart()`；
  - `MockBackend` 冻结内部仿真时钟；
  - 恢复采集时，以 `_t0 = now - _last_sample_t` 重新锚定时间基准，使得时间轴在暂停期间**零断层、零跳变**无缝衔接。

### 5.5 指针追踪、位域 RMW、Q-format 缩放与动效坑位

1. **多级指针防环与动态地址安全**：

   - `elfsyms._parse_type` 采用 `(cu.cu_offset, die.offset)` 预注册环保护，使 `struct Node *next;` 自引用结构体零死循环；
   - 运行期 `_poll_dynamic_vars` 先从本帧静态变量读取结果预填充 `ptr_cache`，再通过 `is_valid_pointer_addr` 过滤 `NULL` 及外设 MMIO 地址（`>= 0x40000000`），仅合并有效目标 RAM 读块；指针为 `NULL` 时不向 `_y_buf` 写入假 `0.0` 或 `NaN`，避免污染极值与 FFT；存在动态指针监视时自动暂停 HSS 并回退 SWD，全部移除后自动恢复 HSS。
2. **Q-format 波形无损重缩放与位域安全写回**：

   - `WatchItem._v_buf` 始终保留原始解码整数，`WatchItem.set_display_format()` 按幂比重算 `_y_buf`/`_arch`/`_pend`/`_mip_*`，因此在 `Dec`/`Hex`/`Bin`/`Q15`/`Q24`/`Q31` 之间反复切换零浮点累计漂移；
   - `apply_bitfield_write()` 严格执行读-改-写，保证写入某位域时不破坏同字内其它控制位或相邻标志（且修复了 `MockBackend.write` 按包含段偏移写入结构体内部成员的问题）。
3. **动效流畅度与内联编辑坑位注意**：

   - `DialogOpenAnimator` 需跳过 Qt `offscreen` 平台的 `setWindowOpacity` 调用（避免无头插件告警刷屏），并在 `eventFilter` 与 `_stop_and_restore` 通过 `getattr(self, "_w", None)` 防护 C++/Python 析构竞态。
   - **动画不得重算全尺寸 NumPy 底图或每帧重建子画布 FBO**：`paint_cached_canvas_frame` 与 `_geom_anim_active`/`_bulk_anim_active` 让子窗口几何动画和日志抽屉滑动期间仅拉伸现有 `_frame_pix`，动画结束 `on_done` 再触发 `update()` 落回全分辨率；`RightDrawerController` 和 `HudWatchOverlay.toggle_collapse` 在折叠/展开期间复用预模糊玻璃贴图并抑制 QSS 样式表每帧重解析。
   - **行内编辑与 `QHBoxLayout` 占位**：`WatchRowWidget.val_lbl` 已启用 `setRetainSizeWhenHidden(True)`，否则隐藏 `val_lbl` 会使前置的 `波1` 标签右移撞进编辑框；输入框需配置主题不透明 `entry_bg` 底色并从变量名/标签右侧起始、悬停图标左侧结束。
   - **配置持久化注意点**：老窗口进程退出时会在 `closeEvent` 写回内存中的 `cfg`，修改源码或外部重置 `config.json`（如 `"animations": true`）前需确保旧 GUI 实例已关闭。
4. **时光机双向同步、顶边选框零残影与主题实时同步注意**：

   - 后台采集运行期间进入时光机后，`_drain_queue` 仅继续写入 `WatchItem` 与波形缓冲而不直接覆盖正在回放的 HUD/3D 状态；暂停/停止时如有记录即自动显示回放栏，恢复/运行或点击「收起」则退出回放并收起工具栏；多窗口联动回放建议并排平铺（若被上层大窗口完全遮挡导致 `visibleRegion()` 为空，Qt 会跳过被完全遮挡画布的 `paintEvent`）。
   - `_SnapPreviewOverlay` 与 `_TopSnapBar` 均限制在 `WorkspaceStage` 可见坐标内并主动失效旧矩形脏区，且预览层置于拖动子窗口下方（`stackUnder(sub)`），避免 X11 分数缩放下触发顶边选框产生拖影。
   - `repolish_widget_tree` 中必须显式调用 `QWidget.update(w)` 而非 `w.update()`（因为 `QComboBox` 下拉使用的 `QListView` / `QAbstractItemView` 将 `update()` 重载为接收 `QModelIndex`）。
5. **CMSIS-SVD 外设 MMIO 安全防护与 Memory Hex 联动注意**：

   - `SvdPeripheralView.refresh_registers()` 逐寄存器独立按 exact 宽度调用 `_read_mem(reg.addr, reg.size_bytes)`，绝不跨越外设地址空洞合并读块，并默认跳过 `WO`/`WO1` 只写及带有 SVD `readAction`（如 `USART1->DR` 读清零/出队 FIFO）的寄存器，避免自动轮询破坏硬件状态；开启「含读副作用」或右键「单次读取」方可执行明确单读。
   - `LiveDebugMainWindow._resolve_ptr_safe()` 同时区分已解引用动态成员（`var.is_dynamic_ptr`，走 `resolve_pointer_var_addr`）与顶层指针变量本身（`var.is_ptr`，读取 4B 指针槽位并经 `is_valid_pointer_addr` 校验），从而在 `MemoryHexView` 下拉与 HUD 右键「在内存监视中查看」中准确跳转至 `*demo_ptr` 指向的 RAM 结构体地址（`0x2000_03C0`），并提供「查看指针自身地址」直达 `0x2000_0800`。
   - `MockBackend.write()` 已支持跨现有稀疏块边界的区间写回；`LiveDebugMainWindow._stop_session()` 与 `_apply_workspace_preset()` 切换/断开时显式调用开放中 `SvdPeripheralView` / `MemoryHexView` 的 `cleanup()` 并关闭 `auto_chk`，杜绝残留轮询定时器。
   - **渲染稳定性坑位（必守）**：
     - `WorkspaceSubWindow` 外壳 (`QFrame#workspaceSubWin`) 包含透明标题栏与外圈握持边距，**绝不能在 `snap_zone="full"` 时设置 `Qt.WA_OpaquePaintEvent = True`**（保持 `False` 并将不透明优化限定在 `WorkspaceStage` 与实际全画满 `paintEvent` 的子画布控件内），否则覆盖其上的 `_TopSnapBar`、`_SnapPreviewOverlay` 或浮动子窗移走/隐藏时 Qt 不会擦除标题栏/边距像素，会直接在最大化子窗上残留鬼影或出现 `win.grab()` 随机花屏；同时 `detach_from_snap()` 须立即调用 `_restack_overlays()` 唤醒下方被遮挡窗口的 `updatesEnabled`。
     - 同一顶层窗体内部件的 `paint_frosted_glass()`（如 `HudWatchOverlay`）**严禁**调用 `backdrop.grab()`（否则会触发 `QWidget::repaint: Recursive repaint detected`）；`_fast_copy_canvas_backdrop()` 对无 `.canvas` 的子窗（`SvdPeripheralView`/`MemoryHexView`）及展开抽屉统一按主题底色块合成模糊底图，完全消除同窗 `grab()` 回退，且 `Qt.WA_OpaquePaintEvent` 必须在 `__init__`/`apply_theme()` 中设置而不得在 `paintEvent()` 内修改。

### 5.6 高频采样节拍、多探针通讯与并发渲染坑位（`9b83458`–`1ca5c5f`）

1. **双时钟节拍与 USB 最小休眠门限（[core.py](live_debug/core.py) `PollPacer`）**：
   - 跳拍计数时钟 `_stat_dl` 与节拍追赶时钟 `_pace_dl` 必须保持分离；`max_debt = max(0.015, min(0.050, 40 * p))` 可跨过 X11/OpenGL 偶发 `> 5 ms` 卡顿而不清空追赶相位；
   - `compute_sleep_s` 保持 `0.85 ms` 最小休眠门限，避免在 `2000 Hz`（`0.5 ms`）轮询中触发操作系统短休眠并打断 `1 ms` USB 流水线；`record_sleep` 对超过 `min(2.0 ms, 0.8 * p)` 的极值做限幅避免污染 `sleep_bias`。
2. **`JLinkBackend` 时钟重置与 HSS 上限旁路（[backend.py](live_debug/backend.py) / [qt_app.py](live_debug/qt_app.py)）**：
   - `pylink.JLink.connect()` 缺省 `speed='auto'` 会把此前设定的 `speed_khz` 覆盖重置回 `2000 kHz`，因此**必须在 `connect()` 与 `reset()` 之后重新调用 `_apply_speed_unlocked()`**；
   - 对类似 J-Link V9.70（`hss_caps["max_freq"] == 1000`）的低频 HSS 探针，当 `target_hz > max_freq * 1.05` 时不可启用 HSS，须动态停用 HSS 切换直接 SWD 块合并轮询（调回低频可自动恢复 HSS）；
   - `_ensure_read_protos_and_buf` 设置 `argtypes`/`restype` 时需保留 `AttributeError`/`TypeError` 异常保护，兼容单元测试里的 `ctypes.CDLL` Python 子类桩对象。
3. **OpenGL 读回与 Python GIL 并发限流（[qt_wave.py](live_debug/qt_wave.py) / [qt_app.py](live_debug/qt_app.py)）**：
   - `WaveCanvasWidget.paintEvent` 通过 `_explicit_dirty` 与 `_event.rect() != self.rect()` 区分同级 HUD 局部曝光与完整 `grab()` / 显式 `update()`，既防止 `30 Hz` HUD 刷出 `80+ FPS` 冗余 OpenGL 读回，又不破坏离屏属性修改后的 `canvas.grab()` 单测；
   - 高频非 Mock 轮询期间 `_poll_loop` 将 `sys.setswitchinterval(0.0001)` 放行多线程并发并在退出时恢复原值；`_drain_queue` 在 `>= 1000 Hz` 实机采集中将波形/3D 上限收紧至约 `31 FPS` / `22 FPS` 释放主线程 GIL。

### 5.7 本地 AI / MCP 桥接、双支持闭环与方案 X 坑位（`#23`）

1. **Qt 跨线程调度与非重入状态锁（[qt_app.py](live_debug/qt_app.py) / [ai_handlers.py](live_debug/ai_handlers.py)）**：
   - `self._state_lock` 为非重入 `threading.Lock()`，严禁在持有锁时调用 `_ensure_watch_var()`；所有 MCP / `/command` 工具调用经 `_AiDispatchEvent` 投递至 Qt 主线程执行（带 `4.0 s` 超时与 `_closing` 防护），**注意同进程 GUI 单测调用 `/command` 时必须在工作线程发起 HTTP 请求并持续 `processEvents()`**，否则会自锁触发 `DISPATCH_TIMEOUT`；
   - 高频外置闭环 `/controller/step` 在 HTTP 线程直接执行线程安全 `backend.read`/`write`（依赖 `JLinkBackend`/`OpenOCDBackend`/`MockBackend._io_lock`），虚拟波形 `ai.*`/`nn.*` 通过无锁 `SimpleQueue` 回传主线程 `_drain_ai_virtual_queue` 绘制，兼顾低延迟与 Qt 线程安全。
2. **`WatchItem`、DWARF 与模块接口约定（[core.py](live_debug/core.py) / [elfsyms.py](live_debug/elfsyms.py) / [svd.py](live_debug/svd.py)）**：
   - `WatchItem` 存储时间采用 `sample_count`、`times_view()`、`disp_view()` 而非 `.times` 属性，且 NumPy 视图不可直接做布尔真值判断；
   - `DW_AT_decl_file` 常为编译目录相对路径（如 `../Thread/Src/Thread.c`），必须结合 CU `DW_AT_comp_dir` 按 Windows/POSIX 分隔符规范化；符号表代码定位请调用 `load_code_resolver(elf)` + `resolver.resolve(addr)`，结果 `CodeLocation` 函数字段名为 `.func`；`SvdPeripheral` 基址属性为 `.base_address`。

### 5.8 可选 Rust 核心（#30）

- [native/](native/) 是独立的 `livedebug-native` 扩展，使用 [PyO3](https://github.com/PyO3/pyo3) 的 CPython 3.9+ 稳定 ABI 和 [maturin](https://github.com/PyO3/maturin) 构建。主包安装、源码更新和 Python 启动均不要求 Rust。在完整仓库根目录运行 `make native` 或 `make native-probe`，对应的 pip 命令见 [README_zh.md](README_zh.md)。[加载器](live_debug/native.py) 检查 API 版本和入口，启动前设置 `LIVEDEBUG_NATIVE=0` 可禁用扩展。接口不兼容时须同步调整 Rust 和 Python 版本检查。更新应用源码不会自动重编扩展。
- [elf.rs](native/src/elf.rs) 使用 [object](https://github.com/gimli-rs/object) 和 [gimli](https://github.com/gimli-rs/gimli) 在释放 GIL 后读取符号、索引 DWARF 类型和声明位置、解码函数及行表。[elfsyms.py](live_debug/elfsyms.py) 复用原有 TypeNode 递归构造。遇到可重定位对象、跨编译单元类型引用或外部调试文件等情况，相关解析退回 pyelftools。两条路径均修复 DWARF 2 成员位置中单条 `DW_OP_plus_uconst` 的解析，以 GCC 编译的 300 字节偏移为回归样例。
- [sampling.rs](native/src/sampling.rs) 将静态读计划编译为块索引、偏移、类型、数组长度和位域描述，批量解码 SWD / J-Link HSS 的只读字节，保留原始数据和 64 位整数。观察布局或根/子通道归属变化会重建计划。动态指针仍逐轮安全解引用，重复名称或不支持的格式走 Python。解码回退复用已读数据。J-Link、ST-Link 等现有驱动、采集节拍与启停状态机继续由 Python 管理。
- [wave.rs](native/src/wave.rs) 在已有时间切窗和 L1 金字塔之后执行像素分桶，先复制当前窗口，再释放 GIL，按时间顺序保留折线极值。小窗口直接显示原始样本。阶跃/散点在切窗压缩后超过 16,384 点时沿用 NumPy，避免快照开销。
- [probe.rs](native/src/probe.rs) 和 [probes.py](live_debug/probes.py) 提供实验性 [probe-rs](https://github.com/probe-rs/probe-rs) USB 直连。需要 `probe-rs` 构建特性、环境变量 `LIVEDEBUG_PROBE_RS=native` 以及用户选择本地 probe-rs。支持 SWD、Cortex-M 内核 0，单批次最多 64 MiB。会话加锁，批量读取与 USB 操作释放 GIL。远程地址继续走 GDB，显式直连失败时不会改用其他驱动。直连可能短暂停核并清除硬件断点，不能与其他调试器共用。**本次仅离线验证直连**，实机测试采用原有 J-Link 驱动。

---

## 6. 当前验证状态

自动化全量测试命令：

```bash
QT_QPA_PLATFORM=offscreen /home/oxide/anaconda3/bin/python3 -m unittest discover -s tests -v
```

<a id="rust-bench"></a>
### #30 加速验证（2026-12-19）

Linux x86_64、CPython 3.13.9、Rust 1.100.1、release 构建。含 probe-rs 的扩展通过全部 **162 项** Python 测试；`LIVEDEBUG_NATIVE=0` 时 152 项通过，10 项原生专用测试跳过。基础 wheel 的专项测试 20 项通过，跳过 1 项 probe-rs 专用测试。Rust 格式、Clippy 和 CoreDump 稀疏/非对齐批读单测均通过。真实 `UserCtl.elf` 和 `HeavyEngineer_6DOFARM.elf` 的符号、递归类型、函数和行表与 Python 路径逐项对照一致。

在仓库根目录运行 [benchmarks/bench_native.py](benchmarks/bench_native.py)，两条路径交替执行 7 轮，取中位数。默认离线，`--elf` 和 `--render` 可单独省略。

```bash
python -m benchmarks.bench_native --elf /path/to/UserCtl.elf --render
LIVEDEBUG_NATIVE=0 QT_QPA_PLATFORM=offscreen python -m unittest discover -s tests
cargo test --manifest-path native/Cargo.toml --locked --all-features
```

| 项目 | Python | Rust 扩展 | 耗时比 |
| --- | ---: | ---: | ---: |
| UserCtl.elf 符号（1,693,616 字节） | 23.072 ms | 0.358 ms | 64.4× |
| DWARF 类型 | 178.404 ms | 21.552 ms | 8.3× |
| 函数及源码行索引 | 167.473 ms | 4.529 ms | 37.0× |
| 100 万点折线抽稀，1200 px，L1 已预热 | 2.435 ms | 0.081 ms | 30.2× |
| 同条件阶跃抽稀 | 0.095 ms | 0.074 ms | 1.3× |
| Qt 画布重绘及取图，X11，1200 × 640，4 条百万点折线 | 13.069 ms | 4.416 ms | 3.0× |
| 64 个连续 u32 解码，不含硬件 I/O | 32.705 µs | 4.007 µs | 8.2× |

Qt 对照先检查两张画面像素一致。上述重绘耗时仅覆盖波形画布，整机帧率还受窗口合成和其他视图影响。

**真机只读对照**。仅在允许读取的空闲 STM32F407IG 测试板上使用 `--jlink-f407`。本次以 J-Link V9.70、SWD 4 MHz、原有 `JLinkBackend` 的 attach 模式读取 `0x20000000` 起的连续 SRAM，每轮每种路径读取并解码 500 次，共 7 轮，未写入变量、复位或主动停核。脚本在 `finally` 中断开，实测结束已确认探针释放。

| 通道数 | Python 读取及解码（次/秒） | Rust 解码配合相同驱动（次/秒） | 变化 |
| ---: | ---: | ---: | ---: |
| 1 | 4,249.5 | 4,264.7 | +0.4% |
| 4 | 3,561.3 | 3,555.2 | −0.2% |
| 16 | 1,746.2 | 1,784.8 | +2.2% |
| 64 | 635.2 | 652.1 | +2.7% |

小通道数差异很小。连续块的总耗时主要受传输限制。表中计入了解码，不能与下方仅测原始读取的历史峰值直接比较。

**HSS 补测**。同一块板使用原有 J-Link 驱动，设定 1 kHz，每组连续采集 3 秒。直接读取 HSS 批次，对同一份数据分别执行 Rust 与 Python 解码。单通道 2,994 帧、四通道 2,998 帧均逐帧一致。单通道未记录时间戳异常，四通道记录 281 次异常。复测时读取出现停顿，驱动提示 `CPU could not be halted`，随后 USB 探针重新枚举。测试脚本使用 attach，未请求停核、复位或写入。四通道 HSS 的稳定性和异常根因仍待复查，不能由解码一致性推断链路稳定。

应用保留累计 5 次时间戳异常后回退 SWD 的阈值，并将判断提前到批次解码和入队之前。触发阈值的整批样本会被丢弃，避免污染历史数据及后续时间基准。已在启用和禁用扩展两种模式下用模拟 DLL 验证这一行为。

### 既有真机验证记录

- 仓库迁移时已确认全部 **141 项** 自动化测试通过（0 失败，0 跳过；其中 `ea37c6a` 基线 140 项通过 + 迁移时新增 1 项 `SUT-DTS` 旧地址自动迁移与安装资产校验单测；另在高强度 GC 阈值 `gc.set_threshold(150, 3, 3)` 下加跑过 26 项关键并发/生命周期集成测试）；另在 `DISPLAY=:1` 实窗桌面完成真实启动、Reset Run/Halt 与 HardFault 一键诊断弹窗验证，以及**三款真实硬件探针在 `STM32F407IG` 上的标准化基准测试**（`1 / 4 / 16 / 64` 通道连续/分散、`1000 / 2000 Hz` 闭环及 `HSS`，全程 `err=0`）：
  - **`Horco CMSIS-DAP`**（`OpenOCDBackend`，`4 MHz / 8 MHz`）：`1ch` 最高 **`3,358.7 / 4,717.8 Hz`**（RTT p50 `0.28 / 0.20 ms`）；`4ch 合并` **`2,137.7 / 3,555.9 Hz`**；`16ch 合并` **`982.5 / 1,466.8 Hz`**；`64ch 合并` **`309.2 / 511.3 Hz`**（`127.8 KiB/s`）；`4ch/16ch 分散`（8 MHz）`1,259.5 / 332.8 Hz`；8 MHz 下 `1000/2000 Hz`（1ch & 4ch）均 `skips=0`；
  - **`ST-Link V2`**（`4 MHz`）：优化后路由首选 `STLinkGdbServerBackend`（连接 `0.11 s`），`1ch` **`3,554.3 Hz`**（RTT p50 `0.26 ms`，对比 OpenOCD `2,498.4 Hz` 提升 +42%）、`4ch 合并` **`2,818.6 Hz`**、`16ch 合并` **`1,506.4 Hz`**、`64ch 合并` **`553.7 Hz`**（`138.4 KiB/s`）、`4ch/16ch 分散` `897.8 / 223.1 Hz`、`1000/2000 Hz`（1ch & 4ch）均 `skips=0`；实测验证 GDB 流水线发送 `m` 包会导致 `ST-LINK_gdbserver` 跌至 `24.2 Hz`，已确认必须保持顺序 `NoAck` 收发；
  - **`SEGGER J-Link V9.70`**（`SN 29734569`，`4 MHz / 12 MHz`）：`1ch` **`4,281.3 / 5,369.4 Hz`**（RTT p50 `0.22 / 0.17 ms`）、`4ch 合并` **`3,568.3 / 4,485.6 Hz`**、`16ch 合并` **`1,822.8 / 2,549.4 Hz`**、`64ch 合并` **`677.2 / 1,016.9 Hz`**（`254.2 KiB/s`）、`4ch/16ch 分散`（12 MHz）`1,369.4 / 342.7 Hz`、`1000/2000 Hz`（1ch & 4ch）均 `skips=0`、`HSS @ 1000 Hz` 实测 `995.1–996.4 Hz`（`glitch=0`）；此前在 `DISPLAY=:1` 实窗 `UserCtl`（波形+3D双窗）亦稳跑 `2000 Hz`（`1996 Hz`, `skip=1`）。

**尚未在真实硬件 / 打包环境执行的验证项**：

1. **其余真机链路与 RTT/在线写入联调**：挂载真实含 `SEGGER_RTT.c` 固件板卡的 `J-Link` / `ST-Link` / `CMSIS-DAP` 上下行 RTT 与高刷 `JustFloat` 实测、`probe-rs` / `pyOCD` 高刷采样、J-Link/OpenOCD 的 `#15` 真机 HardFault 现场读取、真机 `.svd` 外设寄存器读写以及多级指针/位域在线写回表现。
2. **#30 补测**：在适合短暂停核的板卡上单独验证新 probe-rs USB 直连，补测 Windows 扩展构建、J-Link 多通道 HSS 稳定性和其他探针的持续采集。
3. **跨平台打包验证**：`make app`（PyInstaller）与 `packaging/windows_installer.iss`（Inno Setup）成品在实体 Windows / Linux 桌面环境的安装、自更新与运行时验证。

---

## 7. 剩余待办事项（按推荐优先级排序）

### 当前优先项与后续阶段

按最新要求，先实施 **#30**。后续保留原建议的五个阶段及长期优化方向，表中只列各阶段重点，其他选项见第 3 节。重点关注 #19、#31、#43、#47、#64。

| 阶段 | 重点编号 | 目标 |
| --- | --- | --- |
| 当前 | #30 | Rust 扩展已接入，继续补测直连驱动和跨平台打包。 |
| 第一阶段 | #8、#9、#14、#52 | 完善日常观测、触发分析和安全调参。 |
| 第二阶段 | #21、#31、#33、#40 | 评测控制性能并对比实验与参数版本。 |
| 第三阶段 | #19、#20、#44、#46 | 建立机械臂数字孪生并量化跟踪误差。 |
| 第四阶段 | #28、#43、#50、#53 | 联调整车多板、多协议和实时任务。 |
| 第五阶段 | #47、#57、#58、#60、#64 | 联通仿真、AI 与机器人实机实验。 |
| 长期优化 | #29、#30 | 结合固件录制和实测瓶颈持续优化采集与计算。 |

### 待补验证

1. **真机 RTT 固件与其余探针/写入回归验证**：在烧录 `SEGGER_RTT.c` 的实体板卡上验证 J-Link 原生与 ST-Link/CMSIS-DAP 通用 SWD RTT 上下行与高刷帧流吞吐，并补齐 `probe-rs` / `pyOCD` 高刷采集、J-Link/OpenOCD/ST-Link 的 `#11`–`#13`、`#15` 与 `#16` SVD 外设寄存器真机稳定性回归。

2. **跨平台打包**：在 Windows 和 Linux 实体桌面验证安装、自更新和启动，分别覆盖纯 Python 与可选 Rust 版本。

### 中期高价值 P1 功能补齐（建议顺序）

1. **`#8` 示波器 Trigger 触发与 Pre-Trigger 预触发冻结**：利用现有 `WatchItem` 环形缓冲能力，在采集引擎后置触发判断状态机（上升沿/下降沿/阈值/简单表达式），触发后采集完后窗长度即自动冻结并定位到触发零点。
2. **`#9` 虚拟数学通道（Math Channels）**：基于安全 AST 表达式求值支持多变量运算、滤波与微积分，并直接参与波形绘制、XY 相图、FFT 与 A/B 统计拟合。
3. **`#14` 安全调参面板**：提供步进微调、硬限幅上下限防飞车与一键回滚。

### 长期壁垒 P2 & 架构扩展 P3

1. **P2 波形+3D 独家协同功能**：
   - `#19` URDF 多连杆关节树、`#20` 3D 目标幽灵对照体 + 物理矢量动态箭头
   - `#21` 阶跃响应自动评测与幽灵对比曲线
   - `#22` 异常黑匣子 + Fault 写保护停机 + 一键诊断报告
2. **P3 多协议后端与内核重构**：
   - `#25` SWO/ITM Trace、`#27` XRDAP、`#28` 串口/CAN/TCP/UDP 流式协议、`#29` 固件录制器。`#30` Rust 核心下沉已提前实施。（`#23` AI/MCP 调试与闭环控制、`#24` SEGGER RTT、`#26` 多探针扩展已完成）

### 来自 GIMBAL 的建议功能 · BMI088 陀螺仪一键全温标定

**状态为待评估，尚未集成。** 需求来自 DTS2027-HeavyEngineer 的 HeavyEngineer_Gimbal。目标是让换板后的开发者在 LiveDebug 内完成温度循环、拟合、验证和参数导出。

- **准备与权限**。从 ELF 映射温度、温控目标、原始三轴角速度、加速度、采样间隔、故障码及电机状态。默认只读，确认电机失能、板子静止且获得写入授权后才调整温控目标。保存原目标和连接状态。
- **采集与保护**。支持板端环形缓冲和帧序号检查，区分板端采样率与界面刷新率。按可配置的稳定条件自然降温、分级升温。遇到移动、掉电、过温、漏帧或断连时暂停并标记无效区段。结束或取消时恢复原目标并读回核验，断连时明确提示恢复未确认。
- **拟合与交付**。逐轴对比分段线性和一至三次多项式，分开训练与独立验证循环。显示实测温区、升降温差异、残差及补偿前后航向曲线。导出含板卡标识、单位和适用范围的 JSON、C 头文件及报告，默认不自动烧录。
- **参考验收**。用 GIMBAL 的两轮实测数据回放，确认能排除断电段、复现三轴模型并防止启动零偏重复扣除。参考工程中的 `HeavyEngineer_Gimbal/HANDOVER.md` 和 `HeavyEngineer_Param/Gimbal/data/bmi088_temp_20261220.json`。

### Rust + Qt Quick 迁移第一阶段（feature/rust-qml）

- 保留 Widgets 主入口。独立入口 `python -m live_debug.qml_preview` 通过
  PySide6 加载 WavePreview.qml，支持单通道 CSV 和演示信号，Canvas 仅用于验证。
- native/src/envelope.rs 不依赖 Python 或 Qt，wave.rs 负责 PyO3 输入检查与转换。
  直接用 rustc --test 可单测内核。测试新扩展时检查 live_debug.native.core.__file__，
  避免误用旧 wheel。tests/test_qml_preview.py 覆盖导出格式、峰值顺序和离屏绘制。
- 下一步验证 CXX-Qt 直接绑定与场景图渲染，比较大数据帧耗时、缩放和游标。
  仍需迁移工作区和旧布局恢复、实时采集、变量表、3D 联动、录制回放、MCP 等。
  逐项比对原版交互、配置、截图和性能，完成真机回归后才能合并 main。
  不修改单片机固件。

### Rust + Qt Quick 第二阶段（独立桌面程序）

- desktop 是独立 Cargo 工程。Rust 入口嵌入 Main.qml，recording.rs 解析 CSV、
  按共同时间轴选取单通道窗口、查找最近原始采样并复用 native/src/envelope.rs。
  选用 cxx 与薄 C++ Qt 层直接对接，便于管理 QQuickItem 生命周期及场景图节点，
  暂未引入 CXX-Qt。view.cpp 在 RHI 下使用 QSGGeometryNode，软件后端使用 QPainter。
- Linux 运行 ./desktop/run.sh [capture.csv]。本机使用 ~/.cache/ldqtdev 中的
  Qt 6.9.2 开发文件和 Anaconda 同版本运行库。其他机器推荐完整 Qt 6 SDK，
  QMAKE 指向 Qt 6 qmake。没有改变系统 Qt。构建产物 desktop/target 已忽略。
- 测试用 cargo test --manifest-path desktop/Cargo.toml 和 cargo clippy --manifest-path
  desktop/Cargo.toml --all-targets -- -D warnings，需上述 Qt 环境。--smoke
  会切换通道、调整视窗并恢复首通道，检查最终帧波形颜色与游标读数。
  已在 offscreen 软件模式及 QT_QUICK_BACKEND=rhi 的 NVIDIA OpenGL 下验证。
- 当前只支持离线数值 CSV，文件整体加载且单次显示一路，暂无实时采集。
  下一步验证多路叠加、坐标轴、百万点性能与操作一致性，再迁移工作区及采集。
  Widgets 仍是正式入口，完整验收前不合并 main。

### 独立波形视窗更新

desktop/src/Main.qml 使用共享 Recording 和最多四个 Wave 实例取代单通道视窗。
各路独立纵轴，共用时间刻度、滚轮缩放、平移、原始采样值和右键时间差测量。
--smoke 仅检查绘图区像素，允许渲染线程延迟提交，超时退出。仍需补齐
同轴模式、完整测量、实时采集和工作区。当前未检测到 USB 探针。

### 独立程序后台采集

desktop/src/stream.rs 通过容量 2048 的有界队列传递采样帧，满时阻塞生产端。
--live-demo 和可选 --swd 共用十秒滚动视窗及启停逻辑。停止保留连接，
运行按代号丢弃旧帧并清空缓存。退出释放队列并等待采样线程结束。
当前采样每轮额外休眠 1 ms，QML 每 33 ms 取数。未实现硬件停核暂停。
probe-rs 仅支持 STM32F407IG 主 SRAM 对齐 u32，只做了编译、地址拒绝和无匹配
探针验证。当前无探针，尚未验证真机连接、速率和释放，禁止据此合并 main。

### 独立工程浏览与共享 ELF 符号解析

desktop/src/project.rs 读取工程 JSON、解析相对 ELF 路径并将监视项、窗口和符号
交给 Project.qml 搜索浏览。缺失 ELF 时保留工程信息并显示诊断。native/src/symbols.rs
由 PyO3 和独立程序共用。两个本地工程的监视项、符号和窗口计数与原版一致。
当前为只读浏览，尚未恢复窗口实例、DWARF 成员、在线监视及工程保存。

### 工程监视项编辑

Project.qml 通过索引和手选类型提交变更，Rust 从原始快照构造同目录编号副本，
保留旧监视项及未知配置，使用 create_new 防覆盖。serde_json 必须保留
float_roundtrip，否则 UserCtl 的 win_secs 回读会出现末位偏差。已在临时目录中
用原版加载器核对新增一项后的 watch、windows、target。尚未联动窗口内的变量引用。

### 独立程序 DWARF 成员解析

native/src/dwarf.rs 为两端共享类型索引，desktop/src/layout.rs 按名称及大小匹配，
展开静态成员，跳过位域、动态偏移和指针解引用。深度上限 8，每个根最多 512 行，
一维数组展示前 64 个元素，约两万成员后停止展开。重名同大小的声明有误配风险。
监视页对非手动项标记与 ELF 不同的地址，不改写原工程。测试 compare_saved_watches
需要 LIVEDEBUG_TEST_PROJECT 指向用原版按当前 ELF 解析过的参考工程。旧工程可能过期，
不可直接将其中的地址作为真机采样依据。

### 工程监视计划与 Gimbal 只读验证

desktop/src/watch.rs 在 USB 连接前校验符号、布局和整个 SRAM 区间。--monitor=demo
和 --monitor=VID:PID:SERIAL 共用按小端解码的标量及数组计划，暂不支持手工地址、
位域、动态指针。不会自动判断 ELF 是否匹配当前固件。原始 --swd 入口共用此读取层。
本机桌面 DTS 工程 Debug 版 HeavyEngineer_Gimbal.elf 与板上 Flash 对比，差异仅在
向量表后 8 字节和 .text 后 4 字节的节间填充。原 JLinkBackend 以 attach、SWD 4 MHz
读取 uwTick，5 轮各 250 次，中位约 4270 次/秒。此结果不能代表 Rust probe-rs 或
图形界面端到端采样率。未对新驱动进行真机验证。

### Rust 直接调用 SEGGER 只读驱动

desktop/src/jlink.rs 在采集线程打开、读取和释放 SEGGER 会话。仅接受显式序列号，
复用工程计划 SRAM 边界检查，读取 DBGMCU ID 后开始采集。与 probe-rs 分开选择。
Gimbal 的 uwTick 单通道，release、DISPLAY=:1、xcb、OpenGL，三次独立 --smoke
在约 1.5 秒后测得最近一秒 4682、4668、4649 次/秒。每次检查绘图区像素并用
fuser 验证 USB 释放。仅为短时轮询结果，不代表不重复数据率、渲染帧率或长时稳定性。

### 工程布局编辑

Project.qml 按 Widgets 的九种 snap_zone 和 4 像素间距计算停靠几何，支持浮动、
右下角缩放、最小化、还原及重置。project.rs 按原窗口顺序仅合并 snap_zone、
float_rect、minimized、active 四个字段。原版加载器已回读临时 UserCtl 副本，
确认仅指定的停靠区域发生变化。下一步应让窗口承载真实数据视图。

### 实时工程工作区

--workspace 与 --monitor 组合时，Project.qml 的窗口共用一个 Recording、
一个 33 ms 刷新定时器与同一游标时间。波形按 state.vars 匹配，姿态面板按
pose_sel 选择 wxyz 数组或四个分量，归一化后投影到 Canvas。临时双窗工程已检查
模拟绘制，Gimbal uwTick 已在 xcb 真实桌面通过 J-Link 只读工作区启动测试。
当前按十秒滚动缓存独立缩放，未还原所有波形样式、模型导入和多对象场景。

### 多对象姿态

desktop/src/pose.rs 输出行主序旋转矩阵和位移，支持 q1/q4/e1/e3/r9/m4。
Project.qml 映射原版模式及旧名称，显式位移覆盖齐次矩阵对应分量。已用原版
quat_to_matrix 和 euler_ryp_to_matrix 的输出做数值对照，临时工程验证双对象绘制。
当前使用 Canvas 按面平均深度排序，交叉遮挡可能不准确。视角调整仅本次有效，
模型、轨迹与跟随尚未迁移。

### 姿态工作区文件模型

desktop/src/mesh.rs 按工程目录解析 STL 或 3MF，居中后按最长边归一化，
基于网格聚类合并顶点。单文件及解压 XML 上限 64 MiB，单对象最多 5 万面，
工程共 10 万面。仅工作区启动时加载，网格不写回工程。临时双窗工程已分别
验证 ASCII STL、压缩 3MF 四面体绘制。暂未接入异步缓存、3MF 外部组件、
材质与原版 GPU 深度缓冲，大网格仍需性能验证。

### 姿态轨迹与视角跟随

Project.qml 使用与原版一致的方位、仰角投影。跟随对象时先减去其位置，
开启朝向跟随后再乘旋转矩阵的转置。位移来自 px/py/pz 或 4×4 齐次矩阵。
Recording 保留十秒波形窗口之前最多 60 秒的额外历史，负时间比例仅用于轨迹。
每条轨迹最多 241 个绘制样点。另存时只更新改动过的相机角度和跟随字段。
未实现点击轨迹反查时间、缩放持久化及长时间高频采集的内存优化。

### Rust 工程录制与回放

desktop/src/recording.rs 在 pump 接收当前代采样后、裁剪滚动窗口前写入新 CSV，每批刷新。停止再启动会接续时间轴，暂停时间不计入。写盘与界面同线程，队列丢帧不会补录，尚未验证长时间高速写盘。回放整份载入内存，Project.qml 共用 fraction 驱动波形和姿态。模拟录制 723 行经 Python import_watch_csv 读回为一个标量和四元数数组，双窗口离屏回放通过。使用 SEGGER 原驱动和 HeavyEngineer_Gimbal.elf 只读录制 uwTick，0.653 秒共 2990 行，计数单调增加 653，Rust 离线回放和 Python 导入通过。仅代表单变量短测。

### Rust 工作区监视值

Project.qml 以名称和数组下标映射 Recording 通道，复用波形与姿态的时间位置。监视表格式只改变显示，CSV 保留原值。显示浮点位模式时按数值重建小端字节，无法恢复已丢弃的 NaN 载荷。project.rs 校验 formats 变更并保留未编辑字段。QML 委托的 modelData 与原数组对象不能依赖引用相等，格式修改和移除按来源索引与类型定位。离屏测试覆盖格式切换、数组预览、回放与 Gimbal 的 uwTick 只读显示。

### Rust 工作区波形时间轴

Project.qml 的每个波形窗口独立维护缩放和平移。窗口内位置先转绝对秒，再映射到共享 fraction，同步回放、监视表和姿态。标记保存绝对秒，A/B 显示有符号时间差和频率。project.rs 校验 waveSeconds，0 表示 fit_width，非零按工程范围 0.2–600 秒保存，未编辑窗口保留原字段。实时历史目前仍为 10 秒，长窗口只能显示已保留的数据。离屏测试覆盖缩放锚点、移动与交换标记、定位和工程副本字段保留。

### Rust 波形子图及绘制方式

Project.qml 先匹配监视项全名，再将数组分量归入父变量。未指定 vars 时显示全部，显式空列表表示空窗口。自动创建的波形窗口省略 vars。project.rs 校验并保存 vars、channel_subplot、subplot_count 和 render_style。view.cpp 为软件绘制和 QSG 共用阶跃、折线及散点几何数据。目前纵轴仍逐通道自动缩放，尚未迁移统一量程和自定义上下限。离屏测试覆盖分配、删除、均分及曲线所在子图，Rust 测试校验副本和越界输入。

### Rust 波形纵轴

Project.qml 按子图合并 Recording.bounds 返回的通道极值，支持当前Y、全局Y、锁定Y 和单变量或全体归一化。全局极值随采集更新，历史裁剪时保留，重新运行时清空。数组仍按分量绘制与归一化，原版数组模长显示尚待迁移。project.rs 校验并写入纵轴设置。Rust 测试覆盖十倍幅值差、局部与全局范围、常量归一化和超界投影。离屏测试覆盖范围输入校验、锁定和归一化。

### Rust 数组波形与 Q 格式

recording.rs 按工程数组名和下标建立模长通道，编号排在原始通道之后。只合并同一帧或同一 CSV 行的完整有限分量。缺列、列名重复或没有完整行时退回分量显示。Project.qml 默认使用模长，展开状态仅在当前窗口有效。Q 格式在渲染时换算纵轴和游标值。模拟四元数与标量共 750 行经 Python 导入，原始列保留。Rust 测试覆盖乱序列、同时间缺值、采集重启和极值。Gimbal 真机本轮只读复测 uwTick，数组用模拟数据验证。

### Rust 双标尺区间统计

desktop/src/recording/interval.rs 对齐 core.py 的 sample_at 和 compute_interval_stats。阶跃在采样时刻取左侧值，折线线性插值，散点等距时取左侧。统计包含两个边界的有限原始样本，空区间回退到有效端点。纵轴归一化不改变统计值，Q 倍率不影响点数。Project.qml 在实时标尺超出缓存后提示过期，尚未接入原版历史归档。离屏测试覆盖表格列数与生成文本，未验证桌面应用粘贴。

### Rust 工作区实时历史归档

recording/archive.rs 按通道保留最多 16000 个归档段，初始每段 4 点，达到容量后两两合并并加倍新段大小。保留首末值、极值与时刻、有效点数、均值和 RMS。标尺按段末时刻纳入整段，跨段边界的结果标为归档估算。实时工作区共享完整时间轴，独立波形视图仍滚动十秒。归档不写入工程，CSV 仍写原始数据。300001 点合成序列覆盖多轮合并及混合统计。LIVEDEBUG_SMOKE_HISTORY=1 配合工作区 --smoke 验证归档，Gimbal 只读 uwTick 实测 12.444 秒，其中前 2.379 秒进入归档。

### Rust A/B 区间频谱

desktop/src/recording/spectrum.rs 使用 rustfft，按原版将非均匀采样线性重采样到 32–16384 点，加窗补零后最多 65536 点。原始数据和归档段末值共同参与，含归档时提示估算。Project.qml 弹窗可选择单通道或全部通道。四种窗函数对照 Python 非均匀样本，主峰频率及幅值误差小于 1e-10。LIVEDEBUG_SMOKE_FFT=1 配合 --smoke 检查画布绘制，已通过模拟录制回放及 Gimbal 只读 uwTick 验证。计算与 JSON 传递仍同步执行，大量通道下可能阻塞界面。独立 FFT 工作区组件尚待迁移。

### 独立 FFT 工作区窗口

Project.qml 通过 ListModel 追加窗口，避免重建原窗口导致布局丢失。独立 FFT 和 A/B 对话框共享 SpectrumPlot，前者每 200 ms 检查一次输入变化，使用至少 16 点、不补零的频谱算法。新增窗口默认选择首个可见监视项，支持已采集通道。project.rs 校验新增 fft-N 标识与设置并保留旧窗口未知字段。离屏验证覆盖追加与还原、独立 FFT 回放及 Gimbal 只读绘制。配置采用弹窗，尚未对齐原版侧栏；多通道 FFT 仍在界面线程计算。

### Rust XY 相图

recording/xy.rs 对齐 X、Y 重叠时间段，按 X 时间线性插值 Y，回放只使用当前位置及之前的数据。Rust 计算坐标范围、等比例和像素抽稀，QML 绘制最多 650 点的渐变轨迹。压缩历史使用归档段末值。支持工程 xy 窗口和新增 xy-N，配置仅选择已采集变量。LIVEDEBUG_SMOKE_XY=1 配合 --smoke 检查绘制。Gimbal 真机只读录制 uwTick 与 pitch_fault_count 共 2147 行，后者全程为零，已验证实时与回放；双轴变化使用模拟数据。原生符号索引仍过滤 STB_LOCAL，不能选取 CYCCNT_LAST。

### Rust 静态对象索引与双轴实测

desktop 单独启用 STB_LOCAL 的非零大小、非零地址且有节归属的 STT_OBJECT。Python 原生扩展仍只列全局及弱符号。共享 DWARF 解析器只接受完整 DW_OP_addr，桌面端按地址、名称及大小匹配局部对象，重名行禁止添加。Linux 单测用 cc 编译两个同名异类型变量并检查声明位置。HeavyEngineer_Gimbal.elf 中 uwTick 和 CYCCNT_LAST 的地址、类型和大小均已校验。J-Link 只读录制 2956 行，分别有 1276 和 1278 个不同值，实时和回放 XY 均绘制成功。尚不支持按源文件区分同名变量进行采集。

### Rust 同名静态变量绑定

同名局部静态对象按 DWARF 声明区分，界面展示能区分对象的最短路径后缀和行号。工程监视项的 elf_declaration 保存符号名、完整声明路径和行号。重新链接后按声明查找当前地址，声明移动或匹配不唯一时拒绝启动采集。旧工程只有裸名称时仍要求唯一匹配。Linux 测试交换两个源文件的链接顺序，验证同名异类型变量重载及错误拒绝。工作区冒烟测试现在输出采集失败原因。真机复测遇到 unexpected DBGMCU ID，同时有其他进程打开探针，未验证本次真机采集。

### Rust 声明源码预览

Project.qml 在用户点击“源码”时调用 source.rs，只读展示 DWARF 声明附近最多 21 行，每行最多 512 个字符。仅接受本机绝对路径的普通文件，限制 4 MiB，拒绝含 NUL 的内容，按 UTF-8 容错解码。不会自动打开外部编辑器。LIVEDEBUG_SMOKE_SOURCE=1 配合 --smoke 可检查首个有声明位置的符号，测试会读取该本地源码。双文件同名 ELF 与 Gimbal 模拟工作区均通过标记检查，后者同时验证 XY 绘制。尚未支持异机源码路径映射。

### Rust 离线 MCP

desktop/src/mcp.rs 实现 stdio JSON-RPC，协议 2024-11-05。--mcp 独占启动参数，复用 project::load，按行处理，单条请求上限 1 MiB。当前仅公开 ld_get_state 和 ld_search_symbols，未接入运行中的 QML 或实时探针。layout.rs 保留数组元素数，成员展开受现有 DWARF 索引上限约束。跨进程使用 Gimbal 临时工程验证初始化、通知、工具枚举、两个监视项、uwTick 声明、326 个结构体或联合体类型条目的分页与首层展开，并验证拒绝写工具后能继续查询。38 项 Rust、164 项 Python 测试通过。

### Rust MCP 独立实时快照

--mcp 可在工程参数前添加 --monitor=demo 或 --monitor=jlink:序列号。启动时复用 Plan::project 和当前 ELF 地址，mcp/live.rs 后台接收完整帧，仅保留最新一帧，条件变量唤醒等待新帧的请求。ld_read_snapshot 按监视项顺序还原数组，采集错误会覆盖缓存，模拟模式 connected 始终为 false。仅显示十进制文本，未接入 QML 已有采集会话或波形历史。Gimbal 工程模拟跨进程验证了工具枚举、连续采样、未知变量、缓存、拒绝地址参数和 EOF 退出。40 项 Rust 测试通过。J-Link 已被其他进程打开，未进行本轮真机验证。

### Rust MCP 波形分析

ld_analyze_wave 复用桌面频谱计算，默认 Hann 窗、去直流。采集线程保留最近 60 秒且不超过 65,536 帧，查询复制帧引用后释放锁，再按通道计算统计和 FFT。数组按元素展开，使用原始值，尚未应用 Python 监视项的显示换算。FFT 沿用桌面端最多 16,384 点的重采样限制。测试覆盖 32 Hz 正弦幅值、均方根、窗口边界、数组和截断。Gimbal 模拟工作区的独立 MCP 进程验证了三秒窗口、未知变量、参数越界、采样预览及后续快照。

### Rust MCP 显示格式与数组模长

mcp/live/display.rs 依据工程 fmt 格式化快照，values 始终为原始样本。整数 Q1 至 Q62 在统计和 FFT 前缩放，浮点值不缩放。ld_analyze_wave 使用数组名时默认与 Python 的 _display_y 一致，返回欧氏模长。此前的逐元素展开改用 elements=true，下标名仍可单选。Gimbal 临时工程使用模拟采集对照 Python format_var_values，两个 u32 监视项、八种格式、每种五帧共 80 个显示结果一致。单测另覆盖负数补码、浮点位模式、ASCII、数组模长及分量缩放。仍受 Plan::project 支持的采集类型限制。

### Rust MCP 代码定位

native/src/code.rs 从原 Python 扩展提取 ELF 函数表和 DWARF 行表解析，供两个 Rust 入口共享。MCP 通过 project::load_indexed 在同一份 ELF 字节上建立变量及代码索引，普通 QML 加载跳过行表。ld_get_code_location 支持 addr、address、func_name、var_name，按 Cortex-M Thumb 地址规则查找，区分同名局部对象并保留行表序列边界。Gimbal ELF 的 445 个函数中每隔 8 项取一个，对照 Python CodeResolver 验证 168 个地址，函数、偏移、行号及显示文本一致。外部调试文件和可重定位目标仍不支持。未访问探针。

### Rust MCP 主机轮询控制

ld_probe_control 仅在 --mcp --monitor 模式提供 status、stop_polling 和 start_polling，兼容 stop_poll、start_poll。目标运行控制和写入保持禁用。stream.rs 使用 StopAndConfirm 命令，在最后一次读取完成后发送代号为零的确认帧，MCP 消费到确认帧才报告停止。QML 仍使用异步 Stop。重新启动后首帧重置时间轴及历史，避免跨段 FFT。命令等待上限两秒，超时后用 status 复查。模拟进程验证五轮启停、缓存冻结、拒绝目标操作及停止状态下退出。Rust 单测用计数器确认停止期间没有新增采样调用。未进行真机启停测试。

### Rust 桌面文件入口

OpenProject.qml 由 rcc 嵌入，波形和工程窗口共用 Qt Quick Dialogs 文件选择器。Qt Concurrent 在后台调用 Rust 校验绝对路径、普通文件、扩展名和工程内容，通过后 QProcess 以独立参数启动当前程序，只传文件路径。新窗口重新加载文件，超大 ELF 会解析两次，校验和载入之间若文件被替换，以子进程读到的为准。LIVEDEBUG_SMOKE_OPEN 指定绝对路径并配合 --smoke 可直接调用选择后的处理函数，子进程也执行冒烟测试。离屏验证中文空格路径、工程到 ELF、错误 JSON 和子窗口符号数量，未手动操作系统原生选择器。

### Rust 工程另存为

Project.qml 的另存为和自动编号副本共用 save_to，前者按新文件名设置工程名，重写 target.elf、svd 窗口 state.svd_path 和 pose 窗口 state.pose_objects[].file，使用 create_new 拒绝覆盖。另存后当前窗口仍关联原工程。LIVEDEBUG_SMOKE_SAVE_AS 传入新文件绝对路径配合 --smoke 可调用文件选择后的保存逻辑。Gimbal 临时工程跨目录保存到含中文与空格的路径，Python 与 Rust 重载均识别两个监视项，Rust 读取 3122 条符号及成员，模拟 XY 与声明预览通过。已有文件重复保存失败且内容校验值不变。路径单测覆盖缺失资源、SVD、模型和未知字段。未手动验证原生保存对话框。

### Rust 最近工程

recent.rs 仅在独立历史文件不存在时读取 Python 配置中的 recent_projects。工程窗口加载后及另存成功后记录 .livedebug 路径，列表上限 10 条。多进程更新使用标准库文件锁及同目录临时文件重命名。已移动的路径保留，打开失败后可手动移除。MCP 和 --smoke 不自动写历史。使用隔离 XDG_CONFIG_HOME 同时启动四个工程进程，LIVEDEBUG_SMOKE_RECENT=5 配合无工程参数的 --smoke 展开菜单，确认保留原有一项和四个新工程。未在用户真实配置上执行清空测试。

### Rust 桌面 CSV 打开与回放

OpenProject.qml 的普通文件选择器支持独立 CSV，工程下拉菜单支持使用已保存的工程回放。Qt Concurrent 预校验后仅传 CSV 路径，或传 --replay=路径 和工程路径给新进程，未传探针参数。CSV 会在校验与子进程载入时各解析一次。工程回放按非空数据列检查重名、缺列和数组完整性。LIVEDEBUG_SMOKE_OPEN 指定 CSV 绝对路径，工程模式加 LIVEDEBUG_SMOKE_REPLAY=1。离屏测试验证中文空格路径、独立绘图、Gimbal 工程 XY 回放、错误表头和重名拒绝。未手动操作原生选择器。

### Rust 桌面实时 CSV 录制

RecordButton.qml 在实时波形和工作区共用已有 Capture 写入器，拒绝重复录制、离线录制和覆盖。结束时 flush 和 sync_all，采集继续。窄窗口隐藏部分标题信息以保留操作空间。LIVEDEBUG_SMOKE_RECORD 配合 --smoke 和实时模式指定全新 CSV 文件路径，调用选择文件后的开始与结束逻辑。模拟波形 444 帧、Gimbal 模拟工程 560 帧，重读文件行数匹配，独立波形和工程 XY 均能回放。单测覆盖重启时间衔接、停止录制后文件不再增长与继续采样。未手动操作文件对话框，未接入真机。

### Rust 工程窗口启动采集

离线 .livedebug 工程可通过采集对话框启动独立 --workspace --monitor=demo 或 --monitor=jlink:序列号 进程。后台预校验与子进程共用 Plan::project 和 jlink::validate，父进程不打开 USB。LIVEDEBUG_SMOKE_MONITOR=1 配合 --smoke 和工程路径只测试模拟启动。已验证含中文与空格路径、空监视项拒绝、模拟 XY、CSV 回放回归。校验单测覆盖序列号、器件与 SRAM 边界。J-Link 由其他进程打开，未进行真机连接测试。

### 未保存编辑直接启动采集

工程编辑和保存共用 edited。启动采集时通过子进程标准输入传递当前配置，不创建临时工程。父子进程都重新解析 ELF 校验采集计划。LIVEDEBUG_SMOKE_MONITOR=1 配合 LIVEDEBUG_SMOKE_WATCH=uwTick 验证从 Gimbal 工程和 ELF 直接启动模拟采集，临时替换为单个十六进制监视项，原文件未改变。工程 CSV 回放仍按已保存配置加载。51 项 Rust 测试和 164 项 Python 测试通过。

## EmberProbe 对照功能清单（待规划，Rust 迁移优先）

参考 [EmberProbe 源码与说明](https://github.com/BakeSheep/EmberProbe-MCU-Flash-Debug/tree/a8ea54814a30ab2b6380dfa909f44a8cb85d74e4) 和 [调试指南](https://github.com/BakeSheep/EmberProbe-MCU-Flash-Debug/blob/master/docs/guide/flash-debug.md)。以下为对照调研及候选增强，未实测对方性能。继续优先完成 Rust + Qt Quick/QML 原有功能迁移和回归，不将候选项当作已实现功能。现有真机授权仅限只读，不修改固件，不停核、不复位、不烧录、不写寄存器。

### 优先评估（无需改固件）

- [ ] 自动原始历史。采样开始即按会话暂存原始帧，内存保留近期数据，磁盘分段回读。支持按变量和时间段事后导出 CSV。验证磁盘配额、空间耗尽提示、异常退出清理、导出前后原始样本一致性。保留现有显式录制和压缩历史。
- [ ] 分层采样。波形和隐藏曲线按目标频率采集并归档，侧栏与调参卡片低频刷新（参考 20 Hz）。提供频率预设、最大吞吐及自动时钟选择。比较同一探针不同变量布局下的实际频率、抖动、丢帧和 CPU 占用。
- [ ] 工程与器件识别。发现新 ELF、MCU 和探针，展示内核、Device ID、Flash 容量、UID、调试链路及运行状态。多工程冲突时显式选择，报告固件与 ELF 一致性及无法验证的情况，避免仅凭文件时间判断。

### 工作台与数据兼容增强

- [ ] 多面板独立监视和历史，跨面板按完整变量名共享颜色与线型。支持点击曲线冻结视图但继续采样、独立清除面板历史、双轴平移和一键适配纵轴。
- [ ] C++ 类和常用 STL 容器解析，按需展开数据指针，折叠后停止额外读取。补齐 u64/i64 的精确十进制文本、CSV 和 MCP 输出，图表超出精确整数范围时提示。验证跨文件同名静态变量和成员路径。
- [ ] VS Code 工程联动、F5 配置、调试工具链探测和离线安装体验。保持 LiveDebug 独立桌面运行及已有 3D、XY、FFT、控制器联调能力。

### 独立调试与自动化扩展（涉及目标状态变更的实测需另行授权）

- [ ] OpenOCD / GDB 源码调试、控制台、断点、条件断点、单步、调用栈、局部变量、寄存器、表达式、内存和外部 GDB Server 连接。数据断点支持追查变量被谁读写，提前提示停核影响。
- [ ] FreeRTOS 任务面板、任务栈与上下文、多核启动顺序和切核。标明固件符号、RTOS 与硬件依赖。
- [ ] 独立 ELF 烧录、校验和运行流程。现有 J-Link Download & Reset 只复位运行。变量调参增加滑条、步进、自动读回核对和写入宽度限制提示。
- [ ] MCP 工程发现与配置、调试、故障排查、RTOS、RTT 和 CubeMX/CubeMX2 代码生成工作流。规划用户代码保护、冲突预览、工作区信任、逐操作授权、授权过期及审计。生成、烧录、写入和停核均不随只读连接自动启用。

## 远景扩展功能清单（待评估，Rust 迁移优先）

以下为跳出 EmberProbe 对标的 LiveDebug 差异化能力候选，按工程落地复杂度分档记录，继续坚持 Rust 迁移优先。

### 近期高性价比（无需改固件）

- [ ] 虚拟数学通道：上位机实时表达式/脚本计算（如误差、功率、微分、滤波），生成的虚拟通道直接参与波形、XY、FFT 与录制。
- [ ] 条件触发黑匣子（Pre/Post-Trigger）：环形缓冲持续暂存，满足异常条件时自动冻结故障前后窗口的原始数据。
- [ ] 阶跃响应自动指标标注：在波形区间自动计算并标注上升时间、超调量、调节时间与稳态误差。
- [ ] 调参安全护栏：自定义调参面板支持滑条/步进，并为可写变量提供硬上下限、最大变化率限制与一键回滚。

### 中远期差异化能力

- [ ] 实拍视频 + 波形/3D 时间轴同步回放：同步录制或对齐外部视频流，拖动光标时画面与波形逐帧联动。
- [ ] URDF / MJCF 整机关节数字孪生：将电机与姿态变量绑定至多关节模型，支持目标虚影与实际姿态叠加对比。
- [ ] 系统辨识与工作点热力图：结合扫频激励绘制 Bode 图定位谐振峰；在 XY 视图支持扭矩-转速热力图与外特性包络。
- [ ] 多源融合时间轴与无线边缘代理：统一对齐多探针、SocketCAN 与 ROS2 Topic；支持车载轻量代理局域网低延迟推流。
- [ ] 独立可交互 HTML 复盘包（`.ldsnap`）：将故障波形、3D、配置与批注打包为单文件网页分享。

### 范式级创新构想（长期）

- [ ] 影子算法与热插拔接管：单片机运行原算法的同时，上位机以高频率运行新算法（Python/Rust/ONNX）实时对比输出分歧；确认安全后通过 Deadman 安全键平滑接管控制权，松手即切回板载算法。
- [ ] 现实世界 AR 透视调试：通过摄像头与 ArUco/手眼标定对齐真机坐标系，在实时视频画面上直接叠加关节温度、扭矩条、目标/实际轨迹与限幅告警，并支持录制成带 HUD 的复盘视频。
- [ ] 差分体检胶囊（Golden Baseline）：以“黄金基准”运行为参照，对新采集数据做时序对齐（DTW）并自动输出结构化异常诊断（机械阻力增大、控制滞后、新增谐振峰等）。
- [ ] 安全贝叶斯自动调参（Safe BO）：在安全红线（电流、超调、角速度）约束下自动下发激励并搜索参数，输出“响应速度 vs 抖动/能耗”帕累托前沿供一键切换手感。
- [ ] 零插桩活体代码透视：结合 ELF DWARF、高频 PC 采样与状态变量，在源码视图实时高亮热点函数与状态机分支，并支持从波形尖峰反向定位执行上下文。
- [ ] 芯片内部 X 光机：通过后台只读采样外设寄存器与 RAM 栈魔数，实时展示各任务栈水位线、CAN/DMA/UART 吞吐与错误计数以及控制环周期抖动。

### AI-Native 调试与实验台规划（面向 AI Agent 自主调试）

定位：将 LiveDebug 的 MCP 能力从零散控制命令升级为 AI 操控硬件的“安全神经系统与实验台”，强调语义压缩、硬件兜底、原子实验与量化反馈。

- [ ] 语义事件时间线（Semantic Telemetry）：Rust 底层将高频原始采样压缩为按时间排序的因果事件流（状态机跳变、外设错误突增、阈值越界、限幅持续时间、发散/谐振检测），并提供 `describe_window` 等特征摘要查询原语，避免原始 CSV 撑爆上下文。
- [ ] 本地硬件级安全沙箱与毫秒级熔断器（AI Safety Guardrails）：变量写入白名单、物理上下限与最大单步变化率硬锁；本地高频监控电流、温升、角速度、位置越界与发散红线，触发时 10ms 级自动回滚上一个安全快照或软急停，不依赖 AI 推理响应。
- [ ] 原子化实验原语（Experiment-as-a-Tool）：将“保存快照 → 开启黑匣子 → 施加安全激励 → 本地盯熔断 → 恢复原值 → 计算指标/FFT/事件时间线”封装为单次确定性工具调用。
- [ ] 差分体检与奖励反馈（Golden Baseline Diff）：每次改参或改码后自动与黄金基准对齐对比，输出结构化指标变化（谐振降幅、超调、上升时间、丢帧、栈水位），作为 AI 迭代优化的客观依据。
- [ ] 硬件 Preflight 体检与语义符号图谱：调试前自动汇报固件/ELF 一致性、栈水位、CAN/DMA 错误计数、控制周期抖动与 CPU 热点；向 AI 提供带物理单位、安全范围及源码读写关系的符号索引。
- [ ] 异常关键帧抓拍与影子对拍：触发熔断或异常时自动抓取前/中/后实拍关键帧（可选 AR 叠层）补齐纯数据盲区；支持 AI 新算法先在影子模式与真机数据对拍验证后再申请接管或烧录。

### SystemView 借鉴与可选兼容（零侵入优先 + 协议复用）

参考 SEGGER SystemView 的实时追踪设计，按“默认不改固件、进阶直接兼容标准协议（不自研插桩库）”分两层落地：

- [ ] 事件泳道与因果时间轴（零侵入层）：在波形下方增加对齐同一时间轴的事件泳道，呈现状态机跳变、限幅触发、CAN 错误、自动熔断与人工书签，并支持事件过滤与双游标精确测距（Delta-T）。
- [ ] 极值耗时与周期抖动统计：对采样节拍、控制周期及（有追踪数据时）任务/中断执行提供 `Min / Max / Avg`、周期抖动（Run-to-Run Jitter）和分时段负载统计，同时输出给人类视图与 AI Preflight 体检。
- [ ] 显式丢帧与采样超期标记：在实时流、自动原始历史及黑匣子中显式记录数据溢出、丢帧数量与采样超时区间（借鉴 SystemView Overflow 事件与 Post-Mortem 环形快照模式），防止人和 AI 将采样卡顿误判为控制异常。
- [ ] 可选兼容标准 SystemView 协议（进阶插桩层）：直接支持解析标准 SEGGER SystemView RTT 数据流与 `.SVDat` 录像文件，将微秒级 RTOS 任务/中断泳道、因果唤醒连线与 `Marker Start/Stop` 耗时区间叠加到 LiveDebug 的波形、3D 与 AI 诊断时间线上。

## Rust 迁移进度补充 · 当前编辑直接回放

工程菜单“按当前工程回放 CSV”与采集共用 launch_session，将当前配置通过标准输入传给新窗口。回放仅校验 CSV 与监视项，不执行硬件采集计划。已用 Gimbal 临时工程将两个监视项改成单个十六进制 uwTick，回放首值 42 显示 0x0000002A，原工程字节不变且无临时副本。LIVEDEBUG_SMOKE_OPEN 指定 CSV 路径，配合 LIVEDEBUG_SMOKE_REPLAY=1 和 LIVEDEBUG_SMOKE_WATCH=uwTick 可复测。历史章节中关于回放仅读取磁盘工程的限制已解除。

## Rust 迁移进度补充 · 新建波形窗口

工作区“＋ 波形”支持选择通道并轮流分配到 1 至 4 个子图。保存时 Rust 将 newWave 转为 wave 窗口，复用已有子图校验。用 Gimbal ELF 工程从零窗口开始，离线和模拟采集各新增一个窗口并另存，重开确认 wave-1、wave-2 都保留 CYCCNT_LAST 和 uwTick 的双子图分配。可用 LIVEDEBUG_SMOKE_NEW_WAVE=1 配合 LIVEDEBUG_SMOKE_SAVE_AS 和 --smoke 复测。本轮未连接真机。

## Rust 迁移进度补充 · 工作区关闭窗口

Project.qml 用 closed 记录已关闭的窗口下标，隐藏面板和标签，保留原槽位以免姿态网格和编辑状态错位。还原布局时清空该列表。project.rs 在按原顺序应用布局编辑后统一移除已关闭窗口。窗口对象在当前工作区内保留以支持还原。
离屏测试用 LIVEDEBUG_SMOKE_CLOSE_WINDOW 指定从零开始的下标，配合 LIVEDEBUG_SMOKE_SAVE_AS 验证关闭、还原、再次关闭和另存。模拟采集下关闭 XY 与 FFT 之间的波形窗口后，比对剩余窗口完整数据并重开验证两者绘制。另测关闭唯一窗口并重开空布局。

## Rust 迁移进度补充 · 分屏整理和标签菜单

Project.qml 的 stage.arrange 跳过已关闭窗口，展开最小化窗口。三窗口网格为左上、左下、右半，超过四个按原版循环使用四个位置。并排超过两窗采用浮动矩形，显示最小宽度为 240 像素，空间不足时可能重叠。标签左键保留最后一个可见窗口，右键菜单可显式最小化。
离屏 --smoke 可设 LIVEDEBUG_SMOKE_ARRANGE 为 h、grid 或 cascade，触发标签菜单和整理操作，结合 LIVEDEBUG_SMOKE_SAVE_AS 检查布局。已用模拟采集验证 1 至 4 窗口、关闭中间窗口后整理、另存及重开。测试直接触发 QML 菜单信号，未验证物理鼠标操作。

## Rust 迁移进度补充 · 3D 姿态窗口与对象绑定

Project.qml 的 poseDialog 按原版六种模式编辑对象，支持新增和移除末项，保持已有文件模型的网格索引。取消丢弃草稿，还原布局撤销绑定编辑。project.rs 校验窗口类型与 1 至 10 个对象的数量，保留对象其他字段。离线数组候选最多展开前 4096 项。文件模型选择、颜色和尺寸编辑尚需补齐。
LIVEDEBUG_SMOKE_NEW_POSE=1 配合 --smoke 和 LIVEDEBUG_SMOKE_SAVE_AS 验证模式切换、选通道、添加对象及取消修改。LIVEDEBUG_SMOKE_POSE_COUNT 指定最后一个窗口的预期绘制对象数。离线新建后模拟采集重开绘制 2 个对象，Python norm_pose_obj 复核绑定。合成 CSV 回放六种模式同时绘制 6 个对象。未测真机。

## Rust 迁移进度补充 · 3D 外观与文件模型

已补齐上一节的模型选择、尺寸、颜色和轨迹颜色编辑。球体使用经纬面片绘制，与 Python 原版的大圆画法有差异。选择“无”跳过实体绘制。修改文件或面数后，采集和回放工作区通过 QtConcurrent 调用 Rust load_meshes，沿用 attach 的整体面数预算，按原窗口和对象下标取网格。还原布局或再次切换时用版本号丢弃旧结果。重载期间文件模型会短暂隐藏，离线编辑需在采集或回放时查看效果。
离屏模拟采集用 LIVEDEBUG_SMOKE_MODEL 指向模型文件，最后一个姿态窗口需有两个已绑定对象。先提交缺失路径，再切换有效模型与球体，配合 LIVEDEBUG_SMOKE_POSE_COUNT=2 和 LIVEDEBUG_SMOKE_SAVE_AS 验证绘制与保存。中文名 STL 和 3MF 均已重开验证。测试通过信号模拟选择，未操作系统文件对话框。

## Rust 迁移进度补充 · 3D 轨迹拾取与平移

Recording::trail_samples 从每个位移通道保留至多 241 个真实采样时间（含首尾），合并三轴后投影。拖动期间保留按下时的拾取点，避免回退后无法向前拖。点击暂停 CSV 播放并同步波形视口。运行中 Alt 悬停仅查看，停止采集后才能定位，未实现原版从实时采集直接进入历史回放。右键平移量不写入工程。
LIVEDEBUG_SMOKE_TRAIL=1 配合 --smoke --replay 使用末窗为姿态、至少四个分离可见轨迹点的工程。离屏发送 Qt 鼠标事件，验证 10 至 12 秒非均匀 CSV 上的点击、往返拖动、波形光标可见性和右键平移 24 × 17 像素。未连接真机。

## Rust 迁移进度补充 · 实时采集期间回看历史

已补齐上一节的实时回看入口。Project.qml 以 reviewTime 保存绝对采样时间，每次 pump 后重新计算光标比例，使采集和 CSV 录制继续。波形、3D、XY、FFT 和监视值共享定位，返回实时无需重启探针。归档轨迹取各桶首尾和极值的原时间，属于压缩估算，不能还原全部原始样本。
离屏模拟采集开启 --record 和 LIVEDEBUG_SMOKE_REVIEW=1，在末个姿态窗口的可见轨迹发送 Alt 点击，检查采集时长增长、光标时间不变和返回实时。叠加 LIVEDEBUG_SMOKE_HISTORY=1 先等待归档再定位。实测归档点固定在 0.967 秒，CSV 继续到 14.175 秒。另测 CSV 拖动回放、波形联动与平移。未测真机。

## Rust 迁移进度补充 · DWARF 枚举与位域解析和采样

desktop/src/layout.rs 已补齐 DW_TAG_enumeration_type（含底层整型符号推断、负枚举值与 enum_map 映射、枚举数组传播）和 DW_TAG_member 位域解析（兼容 DWARF4/5 DW_AT_data_bit_offset 与 DWARF2/3 MSB DW_AT_bit_offset 及紧凑打包边界检查，拒绝浮点位域）。
desktop/src/watch.rs 支持只读采集位域与枚举变量：校验已保存的 bit_offset/bit_size 是否相对当前 ELF 漂移，按小端读取存储单元并执行位掩码与有符号位域符号扩展，模拟模式同步生成有效位段跳变数据。desktop/src/project.rs 在新增监视项时保留 bit_offset、bit_size 和 enum_map，并拒绝将位域错误添加为浮点或拆分数组。
Project.qml 与 MCP（desktop/src/mcp.rs、desktop/src/mcp/live/display.rs）按原版规则展示类型标签（enum / enum:N / dtype:N）、自动枚举名称映射与按位宽截断的十六进制/二进制文本，兼容未写入 bit_size/enum_map 的 Python 工程文件在加载时从当前 ELF 补齐。已通过 55 项 Rust 单测（含 cc 编译真实 ELF 枚举/位域端到端测试）、Clippy、probe-rs 特性编译检查、离屏 QML 模拟采集和 MCP 快照验证。未连接真机，不含写入与指针解引用。

## Rust 迁移进度补充 · CMSIS-SVD 外设寄存器窗口

desktop/src/svd.rs 复用 roxmltree 实现 CMSIS-SVD XML 解析，支持设备/外设/寄存器级 derivedFrom 继承（带环保护）、cluster 递归、dim/dimIncrement/dimIndex 数组展开、bitRange / bitOffset+bitWidth / lsb+msb 三种位域语法、enumeratedValues 枚举、access 权限归一化与 readAction 副作用标识，并内置与原版一致的 STM32F407_Demo 示例外设（RCC / GPIOA / TIM1 / USART1）及只读模拟寄存器值。文件读取限制普通文件且不超过 32 MiB。
desktop/src/SvdView.qml 作为独立资源组件嵌入工作区（＋ SVD 按钮新建 svd-N 窗口，project.rs 校验并保存 svd_path、use_mock_svd、periph_name、search、auto、include_side_effects，另存为自动重定位 svd_path）。通过 QtConcurrent 后台异步加载 SVD，提供外设/寄存器/位域联合筛选、行内展开位域与枚举解码、变动高亮，并默认跳过只写（WO）与带 readAction 的读副作用寄存器。
离屏验证通过 LIVEDEBUG_SMOKE_SVD=1 与 LIVEDEBUG_SMOKE_SVD_FILE：模拟采集核验 RCC.CFGR.SWS 解码为 PLL (2)、USART1.DR 默认跳过且勾选含读副作用后读取、另存与重开；另将本机 Ozone 的 STM32F407IG.svd（46 个外设）复制到含中文空格路径，验证异步加载、跨目录另存为相对路径、不带参数重开及 Python load_project_file/load_svd_file 回读一致。57 项 Rust 单测、Clippy、probe-rs 特性编译检查均通过。当前为只读外设浏览与模拟刷新，未接入真机 MMIO 读写及系统 SVD 自动扫描。

## Rust 迁移进度补充 · A/B 区间曲线拟合

desktop/src/recording/fit.rs 实现与原版 core.py::fit_interval_curve 对齐的 8 种时间函数拟合模型（线性、1–10 阶多项式、正弦、阻尼正弦、指数、对数、幂函数、高斯脉冲），采用列缩放 Householder QR、rustfft 主频初值估计与带边界约束的 Levenberg-Marquardt 非线性最小二乘求解，兼容归档段数据与 Q 格式换算，输出数学公式、代码表达式、R²、RMSE、最大误差与绘图网格。
desktop/src/FitDialog.qml 接入波形窗口 A/B 区间工具栏（拟合按钮），支持切换通道、8 种模型、时间基准与模型参数，支持复制公式并在波形子图上绘制与缩放/平移/归一化联动的虚线拟合叠加曲线。已通过 58 项 Rust 单测（覆盖全部 8 模型精度）、Clippy、probe-rs 编译检查及 LIVEDEBUG_SMOKE_FIT=1 离屏 QML 模拟拟合叠加验证。

## Rust 迁移进度补充 · 内存监视窗（Memory Hex Dump）

desktop/src/memory.rs 提供只读内存十六进制视图的 8/16/32 位小端分组、ASCII 映射、相邻刷新变动高亮、模拟 SRAM/STM32 外设页数据以及防覆盖 .txt/.bin 导出。desktop/src/MemView.qml 作为资源组件嵌入工作区（＋ 内存新建 mem-N 窗口），支持地址输入定位、前后翻页、ELF 符号地址跳转、位宽与 128B–4KB 页大小切换、自动刷新及导出。project.rs 校验并保存 base_addr、page_size、unit_bytes、auto。已通过 59 项 Rust 单测、Clippy、probe-rs 检查，以及 LIVEDEBUG_SMOKE_MEM=1 离屏验证（含 .txt 导出、另存、重开与 Python load_project_file 回读）。当前仅限只读模拟页，未接入真机任意地址内存读写。

## Rust 迁移进度补充 · SEGGER RTT 终端与二进制流

desktop/src/rtt.rs 实现 32 位 _SEGGER_RTT 控制块解析与环形缓冲区回绕切片、ANSI 16/RGB SGR 彩色转安全 HTML、JustFloat（00 00 80 7F 帧尾）与 Fixed（可选帧头 + 多类型小端）二进制流解码器，以及模拟 RTT 终端日志与命令回显。desktop/src/RttView.qml 嵌入工作区（＋ RTT 新建 rtt-N 窗口），自动识别 ELF 中的 _SEGGER_RTT 地址，支持时间戳、自动滚底、关键字过滤、二进制流配置与预览、命令历史和 HEX 发送。project.rs 校验并保存完整 RTT 状态字段。已通过 61 项 Rust 单测、Clippy、probe-rs 检查，以及 LIVEDEBUG_SMOKE_RTT=1 离屏验证（另存、重开与 Python 回读）。当前仅接入模拟演示流，未接入真机探针 RTT 传输。

## Rust 迁移进度补充 · 多级指针、手动地址监视、ELF 热重载与 SVD 自动发现

desktop/src/layout.rs 补齐带环保护的指针目标展开（*p、p->member、多级指针与位域成员），输出 is_dynamic_ptr、ptr_root 与 deref_offsets。desktop/src/watch.rs 支持每周期按指针链安全解引用（Cortex-M 地址合法性校验，空指针或野指针优雅输出 NaN 而不中断采集）以及手动地址监视（@0x... 标量与数组），并均支持模拟采集。
desktop/src/project.rs 与 Project.qml 支持保存动态指针监视、＋ 手动地址弹窗以及 1.5s 轮询 elf_signature 触发 ELF 符号热重载（保留监视列表、格式与窗口布局，更新重定位地址标记）。desktop/src/svd.rs 新增 discover_svds 自动扫描工程目录及本机 CubeIDE / Ozone / 系统目录，按芯片型号打分排序，SvdView.qml 提供下拉一键切换。已通过 63 项 Rust 单测（含 cc 编译自引用链表 ELF 的指针解引用、手动地址、热重载端到端测试）、Clippy、probe-rs 检查与离屏 QML 冒烟验证。

## Rust 迁移进度补充 · HardFault 解码与连续地址块合并读

desktop/src/fault.rs 迁移 ARM Cortex-M HardFault / BusFault / MemManage / UsageFault 解码器，完整解析 HFSR、CFSR（MMFSR/BFSR/UFSR）、MMFAR/BFAR 地址区域提示、EXC_RETURN 主/线程栈与 FPU 帧标志及压栈上下文，并复用 native/src/code.rs 将 PC/LR 映射回 ELF 函数与源码行号，内置 6 种模拟故障场景（不含真机停核与复位）。desktop/src/FaultDialog.qml 接入顶栏「故障诊断」弹窗并支持复制完整诊断报告。
desktop/src/watch.rs 新增 coalesce_read_blocks 与 Plan::sample_coalesced（按 32 位对齐合并间隔 ≤64B、跨度 ≤256B 的静态监视区间，减少 SWD/USB 往返次数），desktop/src/jlink.rs 已切换至合并读取。已通过 65 项 Rust 单测、Clippy、probe-rs 编译检查及 LIVEDEBUG_SMOKE_FAULT=1 离屏 QML 验证。

## Rust 迁移进度补充 · MCP 扩展工具与安全影子控制引擎

desktop/src/ai_engine.rs 迁移安全影子计算引擎（const/sine/square/triangle/step/chirp 信号发生器、LQR 矩阵控制律、多层 MLP 前向推理，全链路硬限幅且绝不写入目标内存）。desktop/src/mcp.rs 与 desktop/src/mcp/live/wave.rs 将 Rust MCP 从 6 个只读工具扩展至 12 个，新增 ld_list_svd_peripherals、ld_read_svd_register（默认跳过 readAction 读副作用）、ld_diagnose_fault、ld_read_rtt、ld_eval_shadow 以及实时模式下的 ld_fit_curve（复用 8 模型拟合）。
已通过 67 项 Rust 单测、Clippy、probe-rs 特性编译检查、跨进程 --mcp --monitor=demo 端到端工具验证以及 164 项 Python 回归测试。

## Rust 迁移进度补充 · 探针全链路、HTTP/MCP 桥接、Material 3 视觉重构与实机回归（核心迁移完成）

1. **单会话 J-Link 全链路与探针发现（`desktop/src/stream.rs`, `desktop/src/jlink.rs`, `desktop/src/recording.rs`）**
   - `jlink::discover_probes()` 自动扫描 USB SEGGER J-Link（`JLINKARM_EMU_GetList` + 活跃会话重入保护）与可选 `probe-rs` 探针，采集弹窗自动填充序列号。
   - 在单一 `Stream::hardware_unpaced` 后台工作线程内通过 `ProbeOp` 串行复用 J-Link 句柄：支持连续块合并高速 SWD 采样、外设 SVD 寄存器实时读取（`SvdView.qml`）、任意地址内存页读取（`MemView.qml`）、无侵入 SCB HardFault 读取与可选深度栈帧解码（`FaultDialog.qml`）、安全锁保护下的标量与位域 RMW 在线写入、带时间轴无缝补偿的暂停/继续（退出前若处于暂停态自动恢复内核，遵循 §2.3 安全铁律）以及运行复位/复位暂停。
2. **本地 HTTP/MCP 桥接与版本检查（`desktop/src/http_bridge.rs`, `desktop/src/updater.rs`, `desktop/src/mcp.rs`）**
   - 新增 `--http=PORT [--monitor=demo|jlink:SERIAL]` 模式，严格绑定 `127.0.0.1`，提供 `GET /health`、`GET /state`、`POST /mcp`（Streamable HTTP JSON-RPC 2.0）与 `POST /controller/step`（外部控制器/影子策略步进）。
   - MCP 工具扩展至 14 项（新增 `ld_discover_probes`、`ld_read_memory`）。`updater.rs` 提供语义化版本比较与 GitHub Release 解析。
3. **Material Design 3 主题系统、设置窗口与桌面工作台外壳（`desktop/src/config.rs`, `Theme.qml`, `PillButton.qml`, `SettingsDialog.qml`, `HudCapsule.qml`, `SymbolPaletteDialog.qml`, `Project.qml`）**
   - 完整移植原版 12 套 Material Design 3 深/浅护眼色板（`dark/neon/cyber/ide/crypto/forest/light/indigo/teal/ocean/paper/lavender`），原子持久化至 `~/.config/LiveDebug/quick_config.json`。
   - 3 页签 `SettingsDialog.qml` 严格遵守“仅点击应用/确定生效、取消丢弃草稿”；统一圆角胶囊按钮与输入控件；全屏渐变/自定义壁纸桌面、磨砂玻璃子窗口、3D 地面网格与 XYZ 世界坐标轴、可拖动/折叠悬浮监视胶囊 `HudCapsule.qml`、以及 `Ctrl+K` 符号快搜弹窗 `SymbolPaletteDialog.qml`。
4. **实机与全量回归结果（J-Link `29734569` + `HeavyEngineer_Gimbal.elf` / `STM32F407IG`，全程只读无侵入）**
   - `cargo test --locked`：71 项通过、0 失败；`cargo clippy --all-targets -- -D warnings` 与 `cargo check --features probe-rs --all-targets` 全绿。
   - `cargo test --locked real_hardware_readonly_smoke -- --ignored --nocapture` 通过：自动发现 `SAM-ICE (#29734569)`，SWD 实测采样率 **2249–2318 Hz**（`uwTick` 单调递增），实机 `RCC.CR=0x03037F83` / `RCC.CFGR=0x0000940A`，实机 SRAM `0x20000000` 256B 读取与无侵入 SCB Fault 体检全部通过。
   - 实机 GUI + 真实 `STM32F407IG.svd`（46 外设）+ 实时 CSV 录制（~1670 帧）+ Python `import_watch_csv` 回读一致；实机 `--mcp --monitor=jlink:29734569` 14 项工具端到端通过；全量 Python `unittest` **164/164** 通过；退出后零残留探针进程。
   - 启动方式：`./desktop/run.sh [工程.livedebug|固件.elf|数据.csv]`；当前保持在 `feature/rust-qml`，待用户确认后再决定是否合并 `main` 与发布打包。

## Rust 迁移进度补充 · 1:1 功能齐平（T1–T7）与体验/视觉深度打磨（P1–P4）

在 `feature/rust-qml` 上已完成相对 Python 原版的全面 1:1 功能对齐及多轮实机与视觉体验升级：

1. **无损长时存储与性能架构（`82fdb3f`）**：默认无损原始采样保留（1.5 GiB 内存上限）+ L1(64)/L2(1024) 两级 Min/Max 金字塔 + 百万倍缩放上限，500 万点 × 10 通道全视口渲染约 `0.34 ms`。
2. **T1–T7 全量功能对齐（`176e698`–`88a30a3`）**：
   - **T1 设置/导出/交互**：Ozone 等间隔重采样与 3–15 位精度 CSV 导出、HUD 直接导出防覆盖、`MultiEffect` 背景模糊与窗体透明度、`Ctrl+L` 日志切换、HUD 拖拽排序、`recent_svds`；
   - **T2 异步在线更新**：`updater.rs` + `UpdateDialog.qml`（Git 远程检查 + GitHub Releases 回退 + 脏工作区拒绝 + `--ff-only`）；
   - **T3 完整 RTT**：SRAM 自动扫描 `_SEGGER_RTT`、多路环形读写回写 `rd_off`/`wr_off`、UTF-8 日志导出、JustFloat/Fixed/FireWater 状态化解码直通 `rtt.ch*` 虚拟波形；
   - **T4 J-Link HSS**：原生 FFI 硬件高速采样、跨包残余拼接、32 位微秒回绕与自动回退 SWD；
   - **T5 实时双向 AI 闭环**：18 个工具实时派发、闭环注入器、外部策略 `/controller/step` 看门狗安全降级与一键急停；
   - **T6 GPU 3D 渲染**：原生 C++ `PoseGeometry`（`QSGGeometryNode` + `QSGVertexColorMaterial`）零 JSON 渲染、3MF 多色材质、二进制磁盘缓存与标准球体；
   - **T7 多探针后端**：`probes/` 模块支持 ST-Link、CMSIS-DAP、OpenOCD TCL RPC、PyOCD、TCP GDB Server RSP、`multi:` 顺序回退与地址段路由及统一 USB 发现。
3. **P1–P4 实测问题修复与视觉/交互升级（`9ed07bb`–P4）**：
   - **P1 核心修复**：`mesh.rs` 重构为流式 XML 快速扫描 + 扁平子采样网格抽稀（上限 512 MiB ZIP / 2 GiB XML / 1500 万面，支持跨文件组件、URL 解码与 Bambu `paint_color`，实测用户 56 个真实 3MF 100% 解析成功，686 MiB XML 模型 3.58s 完成并写入缓存）；波形近最新处滚轮缩放自动对齐最新时间、双击复位全景、`Space` 切换时光机回放；修复底部日志抽屉空白问题并升级为彩色分级 `ListView` + 全模块/AI 操作日志；底栏新增「⏱ 时光机」重开按钮；AI 接口弹窗补齐第 4 张滚动「给 AI 的提示词」实时上下文卡片；全应用文件弹窗按类别持久化目录记忆并增加桌面/下载快捷入口；彻底清除原生黄色 `ToolTip.` 提示。
   - **P2 变量胶囊与 AI 隔离**：底层采样计划 `watches` 与用户变量胶囊 `hud_vars`、AI 变量胶囊 `ai_vars` 双向彻底解耦（兼容旧 `.livedebug`）；实现变量胶囊短拖排序与 260 ms 长按/水平拖出跨窗口拖拽（支持展开子成员，精准投放波形子图、FFT、XY 双轴及 3D 姿态智能识别 + 14 项模糊项共享选槽菜单）；新增独立悬浮「AI 变量」胶囊集中展示 AI 观测变量与 `ai.*`/`nn.*`/`shadow.*` 虚拟曲线。
   - **P3 视觉与动效升级**：新增 `AuraBackdrop.qml`（五组错位非对称椭圆柔光云团 + 暗角，替代同心圆背景）、`ThemedColorDialog.qml`（替换全应用 5 处系统原生取色器）、T3 Code 风格「主题与外观」页（双色圆球主题卡片、自定义主题创建/编辑/复制/JSON 导入导出、对比度 80–140%、毛玻璃不透明度 45–100%、面板动画时长 0–600 ms 与实时迷你面板动画预览）、`PopupMotion.qml` / `GlassPanel.qml` 统一补齐全部弹窗、菜单、4 窗口抽屉、时光机底栏与窗口贴靠平铺平滑动效及标题栏双击最大化/还原。
   - **P4 AI 闭环引擎补齐**：`desktop/src/ai_engine/{expr.rs,mlp.rs}` 1:1 复刻 Python `ai_engine.py` 的白名单安全数学表达式注入器（`kind: "expr"`，22 个数学函数、Python 优先级、链式比较、短路逻辑、条件表达式与变量名清洗）及外部 `.npz`（纯 Rust NPY v1/v2/v3，零 pickle）/ `.json` MLP 权重文件加载与 `gelu` 激活（1,152 组输出与 NumPy 最大误差 `4.44e-16`）。
   - **方案 A · 探针线程直写注入与回放文案统一**：
     - 界面用户可见「时光机」文案统一调整为「回放」（底栏 `⏱ 回放` 与波形右键菜单）。
     - 针对实机云台调试发现的「Qt UI 线程调度 + 无界 FIFO 导致 `ld_inject_signal` 经 J-Link 写入出现 10–20 ms 离散台阶、在高带宽窄步长 TD（如 `h = 0.0015 s`）+ 高 `Kd` 下诱发锯齿力矩震荡」问题，新增 `desktop/src/stream/injection.rs` 将实机 `write` 注入彻底迁出 Qt 线程、直接由 Rust 探针工作线程 `stream.rs` 到期瞬间实时求值直写（`write` 默认 `1000 Hz`、上限 `2000 Hz`，未开采样也可独立运行，停核暂停、急停/到期/断连同线程写回安全值，零 FIFO 堆积），并暴露 `actual_write_hz / p95_dt_ms / max_dt_ms / late_count / write_count` 遥测至 `ld_get_state`、`ld_inject_signal(action:"list")`、日志与 AI 提示词；同时注明 USB Full-Speed 探针约 ~1 ms 物理帧粒度边界（极窄 TD 精度验收建议配合板端连续波形或放宽滤波步长）。
   - **CMSIS-DAP v2 / DAPLink 原生高速后端与 OpenOCD 0.12 修复**：
     - **定位的 3 处实机根因**：① 系统 `/usr/bin/openocd`（`0.11.0`）不兼容 `Horco CMSIS-DAP` 返回的 2 字节 `DAP_Info(CAPS)`（`13 01`），报 `Error: CMSIS-DAP: SWD not supported`，而 `launch.rs` 此前将 CubeIDE `0.12+` 排在 `PATH` 之后且未配对 `st_scripts`；② CubeIDE `plugins/` 下逆序排序导致 `.mpu.debug.openocd_` 遮蔽 `.mcu.debug.openocd_`（前者缺少 `interface/cmsis-dap.cfg`）；③ `tcl.rs` 缺少 Python 版编译态 Jim Tcl `_ld_p` 批量缓存过程，`launch.rs` 也未显式传入 `cmsis_dap_backend usb_bulk`（防止回退至约慢 16× 的 HID）。
     - **零依赖原生 Linux 后端**：新增 `desktop/src/probes/cmsis_dap.rs`（`usbdevfs` + `DAP_Transfer` 打包 + `1 KiB` CoreSight `AP.TAR` 自动换行保护 + `USBDEVFS_SUBMITURB`/`REAPURBNDELAY` + `poll(POLLOUT)` 异步流水线，按 `PacketCount`/`PacketSize` 动态并发且绝不触碰 CDC/MSC 接口），并支持 `VID:PID[:SN]` / 序列号 / 留空自动选择；`Backend::coalesce_limits()` 接入 `watch.rs` 的 `Plan::set_coalesce_limits`，使原生 CMSIS-DAP v2 采用 `(4, 256)` 仅合并相邻字（避免无谓读 64B 空洞间隙），而 OpenOCD/J-Link/GDB 保持 `(64, 256)`。
     - **OpenOCD 回退链加固**：`launch.rs` 优先选择 CubeIDE `0.12+` 与含 `interface/cmsis-dap.cfg` 的 `.mcu.debug.openocd_/*/resources/openocd/st_scripts`，对 `cmsis-dap` 显式优先 `cmsis_dap_backend usb_bulk`（旧版不支持时自动去掉重试），补齐 `pyocd` 兜底与 `0.11` 报错中文提示；`tcl.rs` 补齐 `_ld_p` 过程缓存与异常回退；`cmsis-dap` 驱动优先级调整为 Linux 原生 v2 Bulk → `probe-rs`（编译启用时）→ OpenOCD `0.12+` → `pyocd`。
     - **实机只读基准（`Horco CMSIS-DAP` `faed:4873` SN `d5671773` + `STM32F407IG` / `HeavyEngineer_Gimbal`，`DBGMCU_IDCODE = 0x101f6413`，零停核/零写入）**：

       | 场景 | 修复前默认 (`openocd` 0.11) | CubeIDE OpenOCD 0.12 (`usb_bulk` + `_ld_p`) | 原生 Rust `cmsis_dap.rs` (v2 Bulk + URB 流水线) | 相对 OpenOCD 0.12 提升 |
       | --- | ---: | ---: | ---: | ---: |
       | `1ch (4B)` | 失败（`SWD not supported`） | `8,343.7 Hz` (`0.120 ms`) | **`11,453.2 Hz`** (`0.087 ms`) | **+37%** |
       | `4ch contig (16B)` | 失败 | `6,532.1 Hz` (`0.153 ms`) | **`9,430.1 Hz`** (`0.106 ms`) | **+44%** |
       | `16ch contig (64B)` | 失败 | `3,473.4 Hz` (`0.288 ms`) | **`3,879.5 Hz`** (`0.258 ms`) | **+12%** |
       | `64ch contig (256B)` | 失败 | `1,670.2 Hz` (`0.599 ms`) | **`1,702.7 Hz`** (`0.587 ms`) | **+2%** |
       | `4ch dispersed` | 失败 | `2,289.8 Hz` (`0.437 ms`) | **`6,410.4 Hz`** (`0.156 ms`) | **2.8×** |
       | `10ch dispersed` | 失败 | — | **`3,345.2 Hz`** (`0.299 ms`) | — |
       | `16ch dispersed` | 失败 | `629.8 Hz` (`1.588 ms`) | **`2,457.5 Hz`** (`0.407 ms`) | **3.9×** |
       | `64ch dispersed` | 失败 | — | **`750.4 Hz`** (`1.333 ms`) | — |

     - **端到端验证与已知边界**：只读 Flash 校验了 8/16/32 位窄读、非对齐多包读与跨 `1 KiB` 边界读；`discover_probes()` 正确识别 `Horco CMSIS-DAP`；`Recording::connect_in_place("cmsis-dap:", ...)` 4 路离散通道实测 **`3,996.8 Hz`**，`uwTick` 单调递增、`f0 = 0x20020000` 校验一致，退出后无残留 `openocd` 进程。Windows/macOS 仍依赖 `probe-rs` / OpenOCD `0.12+`；DAPLink 实机写内存、停核/复位与 RTT 尚未单独实测。
   - **ST-Link V2/V2-1/V3 原生高速后端与 OpenOCD 回退链修复**：
     - **定位的 3 处实机坑位**：① STM32CubeIDE OpenOCD `0.12` 中 `interface/stlink.cfg`（`hla_swd`）会与 `target/swj-dp.tcl` 发生 `swj_newdap` ↔ `hla newtap` 无限递归崩溃，而 `launch.rs` 此前将其排在 `stlink-dap.cfg` 之前；② ST-LINK/V2（实测 `0483:3748` `V2J46S7`）空闲态上报 `MODE_MASS (0x01)`，若发送 `0xF9` 退出命令会使 USB 端点挂起直至 USB 复位；同时 `READMEM_8BIT` 读 1 字节时返回 2 字节（首字节有效），短伪造序列号（如 `'w'`）不可传给 `ST-LINK_gdbserver -i`；③ `ST-LINK_gdbserver` 走 TCP+RSP 十六进制编解码开销大，且默认 `(64, 256)` 合并阈值在 ST-Link V2 上会因空洞读显著拖慢离散变量。
     - **零依赖原生 Linux 后端**：新增 `desktop/src/probes/stlink.rs`（`usbdevfs` 同步 Bulk，实测比异步重叠 URB 更快），支持 V2/V2-1/V3 端点自动解析（兼容 V2 OUT `0x02` 与 V2-1/V3 OUT `0x01`，跳过 Trace/CDC/MSC）、V2 `SWDCLK` 分频（`4 MHz`）与 V3 `COM_FREQ`（最高 `24 MHz`）、`READMEM_8BIT` 1 字节兼容、`GET_LAST_RW_STATUS2` 按需/每 16 批校验以及显式读写与控核全校验；实测 `ST-Link V2J46 @ 4 MHz` 合并盈亏平衡点为 **`24 B`**，故 `coalesce_limits()` 设为 `(24, 256)`（`gap=64B` 时单读分离比合并快 79%）。
     - **驱动回退链**：`launch.rs` 将 `stlink` 顺序调整为 Linux 原生 USB Bulk → `ST-LINK_gdbserver`（跳过 `<4` 字符伪序列号）→ `probe-rs`（编译启用时）→ OpenOCD（改为优先 `interface/stlink-dap.cfg` `dapdirect_swd`，后备 `stlink.cfg`）。
     - **实机只读基准（`ST-LINK/V2` `0483:3748` `V2J46S7` + `STM32F407IG` / `HeavyEngineer_Gimbal`，`DBGMCU_IDCODE = 0x101f6413`，`4 MHz`，零停核/零写入）**：

       | 场景 | OpenOCD 0.12 (`stlink.cfg` `hla_swd`) | OpenOCD 0.12 (`stlink-dap.cfg`) | 原默认 (`ST-LINK_gdbserver`) | 原生 Rust `stlink.rs` (USB Bulk) | 相对 `ST-LINK_gdbserver` 提升 |
       | --- | ---: | ---: | ---: | ---: | ---: |
       | `1ch (4B)` | 无限递归崩溃 | `2,649.6 Hz` (`0.377 ms`) | `3,538.1 Hz` (`0.283 ms`) | **`5,930.0 Hz`** (`0.169 ms`) | **+68%**（相对 OpenOCD **2.24×**） |
       | `4ch contig (16B)` | 崩溃 | `2,158.6 Hz` (`0.463 ms`) | `2,901.9 Hz` (`0.345 ms`) | **`4,374.4 Hz`** (`0.229 ms`) | **+51%** |
       | `16ch contig (64B)` | 崩溃 | `1,342.9 Hz` (`0.745 ms`) | `1,474.5 Hz` (`0.678 ms`) | **`1,973.3 Hz`** (`0.507 ms`) | **+34%** |
       | `64ch contig (256B)` | 崩溃 | `519.1 Hz` (`1.927 ms`) | `553.2 Hz` (`1.808 ms`) | **`611.1 Hz`** (`1.636 ms`) | **+10%** |
       | `4ch dispersed` | 崩溃 | `716.2 Hz` (`1.396 ms`) | `927.3 Hz` (`1.078 ms`) | **`1,502.7 Hz`** (`0.665 ms`) | **+62%** |
       | `16ch dispersed` | 崩溃 | `182.3 Hz` (`5.485 ms`) | `229.5 Hz` (`4.357 ms`) | **`373.9 Hz`** (`2.675 ms`) | **+63%** |

     - **端到端验证与已知边界**：只读 Flash 校验了 8/16/32 位窄读、非对齐与跨 `1 KiB` 边界读；`discover_probes()` 正确识别 `STM32 STLink`（短伪造序列号已归一化为空）；`Recording::connect_in_place("stlink:", ...)` 4 路离散通道实测 **`1,490.4 Hz`**（效率 99.2%），`uwTick` 单调递增、`f0 = 0x20020000` 校验一致；OpenOCD `stlink-dap.cfg` 回退实测 `2,694.9 Hz`（`1ch`），退出后无残留探针进程。Windows/macOS 仍依赖 `ST-LINK_gdbserver` / `probe-rs` / OpenOCD `0.12+`；ST-Link V3 实机高速时钟及 ST-Link 写内存/停核/复位/RTT 尚未单独实测。
   - **发布打包与日常启动体验（M1，`5fcac2e`，CodexO）**：
     - `desktop/Cargo.toml` / `Cargo.lock` 版本对齐至 `0.2.2`（`updater.rs` 自动读取 `CARGO_PKG_VERSION`，未改依赖）；
     - `desktop/run.sh` 默认启用 `--features probe-rs`（支持 `LIVEDEBUG_NO_PROBE_RS=1` 关闭、`LIVEDEBUG_REBUILD=1` 强制重编），源码与特性印记未变时直接 `exec` release 二进制跳过 Cargo 启动开销；
     - 新增 `desktop/install_desktop.py` 与 `Makefile` 目标 `desktop-rust` / `uninstall-desktop-rust` / `bundle-linux`（保留 Python 原版安装入口不变）；
     - 新增 `desktop/package_linux.sh` 产出独立 `dist/LiveDebug-0.2.2-linux-x86_64.tar.gz`（**48.9 MB**，解压 134 MiB，含 70 个 `.so`、11 个插件、215 个 QML 文件及 `.sha256`），在 `env -i` 无 Conda/ldqtdev/Cargo 环境及含空格路径下通过离屏 `XY rendered: true` 验证；
     - 补齐 `Theme.qml` / `ThemedFileDialog.qml` 的 Windows 分隔符与盘符处理，以及 `jlink.rs` 的 Windows/macOS 动态库查找候选（Linux 顺序不变并附单测）；双语 README 已同步（Windows/macOS 安装包及实机验证标注暂未支持/未测试）。
   - **`Project.qml` 模块化拆分（M2，Codex）**：
     - `desktop/src/Project.qml` 由 **7,089 行缩减至 3,627 行（−48.8%）**，拆出 8 个独立 QML 组件并全部注册至 `desktop.qrc`、`build.rs` 与 `view.cpp`：`WaveView.qml`（1,297）、`PoseView.qml`（635）、`WorkspacePanel.qml`（568）、`FftView.qml`（430）、`PoseDialog.qml`（294）、`XyView.qml`（236）、`ReplayBar.qml`（126）、`LogDrawer.qml`（64）；
     - 14 处共享 `ThemedMenu` 均保持在 delegate 外部，`ToolTip.` 零命中；12 项离屏烟测（Blank+Mock 7 项拖拽/4 抽屉/12 截图、XY、FFT、FIT、THEME、SVD、RTT、TRAIL、REVIEW、MODEL、NEW_POSE、NEW_WAVE）全绿且零 QML 运行时警告/错误。
4. **最新全量验证基线**：
   - `cargo test --locked`：**138 通过，0 失败，8 忽略**；`cargo clippy --all-targets -- -D warnings` 零警告；`cargo check --features probe-rs --all-targets`、`cargo test --features probe-rs --locked --no-run`、`cargo build --release --locked --features probe-rs` 与 `git diff --check` 全通过；
   - 离屏 `--release` 烟测全绿（M2 全 12 项烟测通过，协调者复测 `UserCtl` XY 烟测 `XY rendered: true`）；
   - 独立包：`dist/LiveDebug-0.2.2-linux-x86_64.tar.gz` 在 `env -i` 含空格路径下通过离屏 XY 烟测；
   - 真机回归：`Horco CMSIS-DAP` 原生 v2 Bulk 与 OpenOCD 0.12 + `_ld_p`、`ST-LINK/V2 V2J46S7` 原生 USB Bulk 与 OpenOCD `stlink-dap.cfg` 基准全通过；J-Link `SAM-ICE #29734569` 上轮基线 `2347.6 Hz`。

## v1.0.0 独立化收尾与合并准备（W1/W2）

- W1 清理 Python 应用及旧打包链，将 `code.rs`、`dwarf.rs`、`symbols.rs` 收入 `desktop/src/`。更新器、HTTP 和 MCP 使用 Cargo 包版本，Git 更新检查读取远端 Cargo 清单。桌面入口统一为 `live-debug.desktop`，安装时清理旧入口。
- W2 同步双语 README、更新日志和协作规范，采用真实 `DISPLAY=:1` 截图 `media/showcase_*.png`，分别展示波形、姿态、主题和 AI 接口。
- Linux 发行包 `dist/LiveDebug-1.0.0-linux-x86_64.tar.gz`（约 47 MB）已校验 SHA-256，在 `env -i` 和含空格路径下通过离屏 XY 烟测。包内 `udev/` 收录 J-Link、ST-LINK、ARM DAPLink 与 Horco 的普通用户访问规则。
- W1 本地测试 139 通过、0 失败、8 忽略。Clippy 零警告，带 `probe-rs` 的全目标检查与 release 构建通过。Ubuntu 24.04 / Qt 6.9 CI 模板已存放于 `desktop/ci/ci.yml.example`（因当前推送凭据无 `workflow` 权限，复制到 `.github/workflows/ci.yml` 即可启用），尚未在托管环境运行。
- **真机三探针非只读回归全部通过**（`STM32F407IG` / `HeavyEngineer_Gimbal.elf`，`livedebug` @ `0x2000660c`，`uwTick` @ `0x20000994`，`http_bridge::hw_tests::real_hardware_nonreadonly_regression`）：
  - **SEGGER J-Link (`SAM-ICE #29734569`)**：写读回全位一致；500 ms `1000 Hz` 注入（采样中、零 GUI 轮询）实测 **`1,000.37 Hz`**（`502` 次、`P95=1.247 ms`、`Max=1.410 ms`、`late=0`、`sat=0`）；急停写回 `0.0`；Halt `120762→120762` / Resume `120763→120814`（`Δ=51`）；Reset `120815→147→197`（`Δ=50`）；RTT 扫描优雅返回未找到；无残留进程。
  - **Horco CMSIS-DAP (`faed:4873` 原生 v2 Bulk)**：写读回全位一致；500 ms `1000 Hz` 注入实测 **`1,000.01 Hz`**（`502` 次、`P95=1.056 ms`、`Max=1.382 ms`、`late=0`、`sat=0`）；急停写回 `0.0`；Halt `19277→19277` / Resume `19278→19328`（`Δ=50`）；Reset `19329→174→224`（`Δ=50`）；RTT 扫描优雅返回未找到；无残留进程。
  - **ST-LINK/V2 (`0483:3748` `V2J46S7` 原生同步 USB Bulk)**：写读回全位一致；500 ms `1000 Hz` 注入实测 **`1,001.16 Hz`**（`503` 次、`P95=1.226 ms`、`Max=1.368 ms`、`late=0`、`sat=0`）；急停写回 `0.0`；Halt `34834→34834` / Resume `34835→34886`（`Δ=51`）；Reset `34886→174→225`（`Δ=51`）；RTT 扫描优雅返回未找到；无残留进程。
- **SEGGER J-Link (`SAM-ICE #29734569`, 4 MHz `ReadMemEx`) 同口径 6 场景只读基准**（`jlink::live_jlink_readonly_benchmark`，`DBGMCU_IDCODE = 0x101f6413`）：`1ch (4B)` **`4,622.9 Hz`** (`0.216 ms`)、`4ch contig (16B)` **`3,767.9 Hz`** (`0.265 ms`)、`16ch contig (64B)` **`1,920.4 Hz`** (`0.521 ms`)、`64ch contig (256B)` **`689.6 Hz`** (`1.450 ms`)、`4ch dispersed` **`1,152.3 Hz`** (`0.868 ms`)、`16ch dispersed` **`292.1 Hz`** (`3.424 ms`)；无残留 `JLinkGUIServerExe`。
- **未覆盖边界**：`HeavyEngineer_Gimbal.elf` 未编译 `_SEGGER_RTT`，故真机双向 RTT 数据流尚待在含 RTT 控制块的固件上实测；ST-Link V3 高速时钟、J-Link HSS 高速机型与 Windows / macOS 安装包及实机验证留待后续版本。

### v1.0.0 后续修复 · 变量胶囊滚动位置

- Qt Quick 的 ListView 在替换 JS 数组模型时会重置滚动位置。HudCapsule 在换表前保存相对 originY 的偏移，按根监视项、层级和成员键定位点击行。子成员同时单独监视时，上方新增的行也要计入偏移。收起后按固定行高与间距限制滚动范围。
- 在仓库根目录运行 `desktop/tests/run_hud.sh`（Qt 6 Quick Test，可设 `QMLTESTRUNNER`）。覆盖普通与 AI 胶囊、嵌套数组、重复成员、监视增删、底部收起及快速点击。旧版离屏烟测只验证子项存在，不能替代这里的像素位置断言。

### v1.0.0 后续修复 · 探针失联后断开

- 用户报告 J-Link 线松动后点击断开卡死。原调用路径在 Qt 主线程析构 Stream，可能同步等待恢复指令和采集线程退出。用本地模拟驱动阻塞 ReadMemEx、延迟 Close，旧版需等待驱动返回才显示新建菜单。
- GUI 和 GUI 的 AI 控制入口统一调用 Recording::disconnect_from_ui。界面先解除会话绑定，旧读取仅能更新原会话缓存。采集线程收到关闭请求后放弃积压命令，清理注入器，若此前暂停成功则尝试恢复 MCU，再释放驱动。CLI 等同步调用仍保留原退出语义。
- 界面每 100 ms 检查一次释放状态，约 2 秒仍未完成会提示检查连线。后台驱动返回前禁止重连，不在其他线程强制关闭 USB 句柄。若恢复失败，界面提示无法确认 MCU 运行状态。拔线时无法保证恢复命令送达。
- 离线运行 `cargo test --locked --manifest-path desktop/Cargo.toml ui_disconnect_`。两个测试分别阻塞模拟采集与恢复操作，检查界面能立即断开、重复断开仍阻止过早重连、释放后可重新连接，以及暂停后先恢复再退出的顺序。
- 真机只读回归使用 HeavyEngineer_Gimbal.elf 与 STM32F407IG，命令为 `cargo test --locked --manifest-path desktop/Cargo.toml jlink::real_hardware_readonly_smoke -- --ignored --nocapture`。增加断开后界面状态及 J-Link 句柄释放检查。实际失联使用模拟驱动验证，真机不拔线、不写入、不复位。
