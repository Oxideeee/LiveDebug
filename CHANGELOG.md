# 更新日志

## v1.0.0

- **独立桌面应用**。Rust 负责调试与数据处理，Qt Quick 6.9 和 C++17 负责界面与渲染。ELF/DWARF 和源码定位模块已迁入 `desktop/src/`，QML 按工作区、视图和对话框拆分。应用运行不再依赖 Python/PySide6。
- **探针与分析**。新增 Linux 原生 CMSIS-DAP v2 Bulk（URB 流水线）与 ST-LINK 同步 USB Bulk 后端。支持 J-Link HSS/SWD、多级波形缩放、A/B 标尺、拟合、FFT、XY、回放、GPU 姿态与 3MF 流式加载，以及 SVD、十六进制内存、HardFault 和 RTT 视图。
- **AI 调试**。HTTP 和 MCP 接口支持表达式、LQR 与 MLP。写入注入器移至探针线程，默认 1,000 Hz，上限 2,000 Hz，配有写入锁、限幅、看门狗与急停。录制期间模拟界面停顿 120 ms 的离线测试达到 999.89 Hz。
- **更新与分发**。修复更新器依赖旧 Python 文件定位仓库和读取版本的问题，改用 [Cargo 清单](desktop/Cargo.toml)。Linux x86_64 发行包附带 Qt、桌面快捷方式安装脚本及 [udev 规则](desktop/udev/99-livedebug-probes.rules)。新增 [Ubuntu 24.04 / Qt 6.9 CI 模板](desktop/ci/ci.yml.example)（复制到 `.github/workflows/ci.yml` 启用，托管环境尚未运行）。
- **验证范围**。[探针基准](README_zh.md)仅涵盖真机只读采样。J-Link、DAPLink 和 ST-LINK 的写入、暂停、复位及 RTT 回归待执行。Windows 与 macOS 仅为实验性源码支持，未提供安装包或完成硬件验证。

## v0.2.2

Python/PySide6 版本归档于附注标签 [v0.2.2-python](https://github.com/Oxideeee/LiveDebug/tree/v0.2.2-python)（`a945912`），已从当前源码树移除。
