# AI 协作与提交署名

以下规则适用于整个 `LiveDebug` 仓库及所有子项目（开发与实机规范见 [HANDOVER.md](HANDOVER.md) 第 2 节）。

## 1. Git 作者与 AI 署名

- 保留人类开发者的 Git 主作者身份和已有署名。不要为了补署名改写已发布的历史。
- 创建提交时，若 AI 实际参与了本次提交的代码、测试或文档编写，在提交说明末尾空一行，按参与者分别添加一行署名。同一参与者只署名一次。仅咨询或审阅无需署名。
- Codex 参与时使用 `Co-authored-by: Codex <noreply@openai.com>`。
- Claude 参与时使用 `Co-authored-by: Claude <noreply@anthropic.com>`。
- Qwen Code 参与时使用 `Co-authored-by: Qwen-Coder <qwen-coder@alibabacloud.com>`，见 [Qwen Code 默认配置](https://github.com/QwenLM/qwen-code/blob/main/packages/core/src/config/config.ts)。仅通过其他工具调用通义千问模型时，不沿用 Qwen Code 的工具署名。
- Gemini、DeepSeek、Kimi、豆包、GLM、Grok、GitHub Copilot 及其他 AI 参与时，若已核实官方共同作者邮箱，使用 `Co-authored-by: 名称 <邮箱>`。不要猜测邮箱或借用同名账号。
- 无法核实邮箱时，使用项目自定义的 `AI-assisted-by` 记录参与情况，例如 `AI-assisted-by: Gemini` 或 `AI-assisted-by: DeepSeek`。此标记仅用于项目记录，不关联 GitHub 共同作者账号。
- 提交作者由 Git 提交记录，PR 创建者由发起请求的 GitHub 账号决定。

## 2. 验证、联动与及时推送闭环

- **先验后提、简体中文提交**：所有提交说明统一使用简体中文写明改动内容。
- **不攒未推送更改**：每次开发或修复后，在仓库根目录执行 `cargo test --locked --manifest-path desktop/Cargo.toml`。进入 `desktop/` 后按 §3.5 完成其余验证。全部通过后，核对 `git status` 与 `.gitignore`（严格保护 `project/` 与 `*.livedebug` 等本地调试工程），及时按分工提交并推送至对应远端分支。
- **推送前自检**：执行 `git log -1 --format=full` 核对主作者与署名；安装/用法/系统适配/贡献者变化同步 [README.md](README.md) 与 [README_zh.md](README_zh.md)，模块/架构/坑位/测试基线变化更新 [HANDOVER.md](HANDOVER.md)。首次有新的 AI 工具参与开发时，同步更新两份根目录 README 的贡献者名单。
- **每次同步桌面安装版**：每次功能开发或修复通过验收后，由主工作区负责人主动更新本机桌面快捷方式和应用菜单指向的安装版，无需用户另行提醒。使用带 `probe-rs` 的 Release 构建，先在独立目录验证启动和模拟采集，再切换入口并核对安装版对应的提交。保留上一版供回退，不强制关闭正在运行的程序或中断调试。交付时说明同步结果及是否需要重启。子智能体不操作本机安装版。

## 3. 多智能体协作规范（协调者与子智能体）

适用于采用「主协调者 + 多个实现子智能体」并行或分波次推进开发（v1.0.0 独立桌面应用）的场景：

### 3.1 角色与职责边界
- **协调者（Parent / Reviewer）**：
  - 负责依据 [桌面应用入口](desktop/src/main.rs) 与现有模块拆分任务、明确文件边界与验收标准、按波次调度子智能体。
  - 负责逐行审查子智能体产出、解决跨任务合入冲突、执行全量回归与真机实测、决定放行或打回返工，并统一提交与推送。
- **实现子智能体（Worker）**：
  - 仅在分配的独立 `worktree` 内专注完成自身任务，**不得修改任务范围外的无关代码**，不得自行 `git push` 或合并分支，不得再次派生子智能体。
  - 若需要新增依赖，优先复用 `desktop/Cargo.toml` 现有依赖以保持 `--locked` 离线可编译；确需引入新 crate 须先在汇报中说明并由协调者批准。

### 3.2 并行隔离与波次调度
- 单仓库工作区下并行写任务应使用独立 `worktree`（`isolation: "worktree"`），同波不超过 **2 个** 且文件边界互不重叠，且须在已提交的干净基线上派发。
- 在多仓库聚合工作区下，若 `worktree` 会从默认分支（`main`）切出而非当前开发分支（如 `feature/rust-qml`），则改用 `isolation: "shared"` **严格单写者串行推进**（同一时刻仅运行 1 个写代码子智能体，复用 `desktop/target` 增量编译缓存；待协调者审查、全量验证并提交推送后再派发下一任务），严禁多个写子智能体并发改动同一工作区。
- 涉及多探针驱动、底层协议栈或跨模块架构改造的重型任务应单独成波、串行推进并单独测试。

### 3.3 硬件独占与安全红线
- 真实调试探针（如 SEGGER J-Link）为独占 USB 设备：**并行子智能体一律禁止打开真机 USB 探针、禁止执行真机烧录/写内存/复位**，仅在各自 worktree 内运行离线单元测试、`clippy`、`probe-rs` 编译检查与 `QT_QPA_PLATFORM=offscreen` 离屏烟测。
- 真机只读/实测验证统一由协调者在合入主工作区后串行执行，测试结束后必须保持 MCU 正常运行且清理残留后台进程（使用 `pkill -x JLinkGUIServerExe`，禁止 `pkill -f`）。

### 3.4 模型路由与额度兜底
- 实现子智能体默认在 **CodexO**（`providerInstanceId: "codex_codexo"`）与 **Codex**（`providerInstanceId: "codex"`）之间**按任务交替分配**（均使用 `model: "gpt-6.3-astra"`, `reasoningEffort: "medium"`），以均衡两侧额度消耗。
- 当当前轮次分配的一侧额度见底或触发限流时，自动切换至另一侧继续完成任务。
- 若 `CodexO` 与 `Codex` 均额度耗尽，**立即暂停派发并通知用户**，不得擅自切换至其他未授权模型。

### 3.5 代码规范与五关验收标准
子智能体实现与协调者验收须同时满足以下五关，缺一不可：
1. **1:1 行为一致**：逐项对照 `v0.2.2-python` 标签中的 Python 原版逻辑实现，禁止保留假 UI/空壳配置或破坏现有功能与交互习惯。
2. **Qt 6.9 / 并发安全**：
   - `ListView` / `Repeater` delegate 内禁止嵌套 `ThemedMenu`（必须提升到列表外部共享，防止析构 `setParentMenu(nullptr)` 段错误）。
   - 暴露给 QML 的栈/C++ 宿主对象必须显式 `QQmlEngine::setObjectOwnership(..., QQmlEngine::CppOwnership)`；不在 UI 主线程同步阻塞 USB/网络 I/O。
   - 不得引入 `clippy` 警告或无理由 `#[allow(...)]`。
3. **离线全量门禁**：
   - `cargo test --locked` 全绿（新增核心逻辑必须附带单元测试）；
   - `cargo clippy --all-targets -- -D warnings` 零警告；
   - `cargo check --features probe-rs --all-targets` 通过；
   - `cargo build --release --locked` 通过，并跑通相关 `QT_QPA_PLATFORM=offscreen` `--release` 烟测。
4. **真机与集成回归**：合入主工作区后，由协调者重新运行全量离线门禁；涉及探针、HSS、RTT、写入或 AI 控制的改动必须追加真机回归。
5. **交付汇报与署名提交**：
   - 子智能体交付时须清晰汇报：① 修改文件与逐项功能对照；② 本地执行的检查/测试命令与实测输出；③ 已知边界或未覆盖项。
   - 审查不达标时，小修由协调者直接补齐，结构性缺失或功能未达标则明确列出缺陷打回返工。
   - 验收通过后由协调者按第 1 节署名规则（例如子智能体 Codex 编写时附 `Co-authored-by: Codex <noreply@openai.com>`，协调者同步修改时附 `AI-assisted-by: Gemini`）独立提交，在 `feature/rust-qml` 分支工作时推送至 `origin/feature/rust-qml`（不提前合入 `main`）。
