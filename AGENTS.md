# AI 协作与提交署名

以下规则适用于整个 LiveDebug 仓库及所有子项目。

- 保留人类开发者的 Git 主作者身份和已有署名。不要为了补署名改写已发布的历史。
- 创建提交时，若 AI 实际参与了本次提交的代码、测试或文档编写，在提交说明末尾空一行，按参与者分别添加一行署名。同一参与者只署名一次。仅咨询或审阅无需署名。
- Codex 参与时使用 `Co-authored-by: Codex <noreply@openai.com>`。
- Claude 参与时使用 `Co-authored-by: Claude <noreply@anthropic.com>`。
- Gemini、DeepSeek、Qwen（通义千问）、Kimi、豆包、GLM、Grok、GitHub Copilot 及其他 AI 参与时，若已核实官方共同作者邮箱，使用 `Co-authored-by: 名称 <邮箱>`。不要猜测邮箱或借用同名账号。
- 无法核实邮箱时，使用项目自定义的 `AI-assisted-by` 记录参与情况，例如 `AI-assisted-by: Gemini` 或 `AI-assisted-by: DeepSeek`。此标记仅用于项目记录，不关联 GitHub 共同作者账号。
- 提交后用 `git log -1 --format=full` 核对作者和署名。首次有新的 AI 工具参与开发时，同步更新根目录 README.md 和 README_zh.md 的贡献者名单。
