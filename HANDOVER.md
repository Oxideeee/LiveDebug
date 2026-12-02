# 交接文档 — live-debug（J-Link 实时变量调试器）

> 生成时间：2026-12-01
> 版本：0.2.0　│　目录：`/home/oxide/live_debug_app`
> 定位：仿 Ozone 的桌面调试器，**不改固件**，用 J-Link 直接读 RAM，实时看变量 / 波形 / 3D 姿态

---

## 0. 一句话现状

主体功能完整、20 个单测通过、深/浅主题与自绘文件对话框都已落地；
**真实 J-Link 上的两种连接模式（Download/Attach）和 PyInstaller 打包尚未回归验证**，
Windows/macOS 未测。

---

## 1. 快速上手

```bash
cd /home/oxide/live_debug_app

# 必须用系统 Python（Tk 8.6 需要 fontconfig，anaconda 的 Tk 中文会乱码）
/usr/bin/python3 -m pip install -e .
/usr/bin/python3 -m pip install -e ".[jlink]"     # 需要连真机时

live-debug                                        # 或 /usr/bin/python3 -m live_debug
live-debug --elf build/xxx.elf --theme dark
python install_desktop.py                         # 装到应用菜单
```

配置：`~/.config/live_debug/config.json`（29 个键，含 `cfg_version` 迁移）。

---

## 2. 功能清单（当前）

- **符号**：ELF `.symtab` + DWARF 类型，结构体/数组可展开（`demo_pid.Kp`、`q[0]`、嵌套结构体数组）。
- **监视表**：双击加入；**值列内联编辑**（Enter 写入 / Esc 取消 / 失焦提交）；**颜色列**双击换色。
- **连接**：`● 连接 ▾` 两个模式 —— `Download & Reset Program` / `Attach to Running Program`。
- **波形**：原生 Canvas 绘制；显示频率 1–1000 Hz、Fit width、时间窗、每波颜色、描点/阶跃、拖动回看、悬停读数、Y 缩放三模式。
- **历史**：默认全精确保存（可开"归档压缩"）；Ozone 格式 CSV 导出。
- **3D 姿态**：6 种输入（四元数单变量/四分量的、欧拉角单变量/三分量、旋转矩阵 9 元、4×4 HTM 16 元）+ 位置；多物体 ≤10（正方体/球/文件）；3MF/STL 逐面材质色；每物体轨迹与颜色；左键旋转、右键平移、滚轮缩放。
- **主题**：VS Code 深色/浅色，设置对话框可改字体/字号/颜色。

---

## 3. 架构与数据流

```
┌──────────── 主线程（Tk）────────────┐        ┌──── 轮询线程 ────┐
│ UI 构建 / 绘制 / after 定时器        │◀──────│ backend.read()   │
│ 波形、3D、表格都用 after 消费快照    │ 快照   │ 按 poll_ms 节拍   │
└──────────────────────────────────────┘        └──────────────────┘
        ▲                                              │
        │ J-Link / Mock                                │
   backend.py（JLinkBackend / MockBackend）────────────┘
```

关键点：**Tk 只能在主线程碰**。轮询线程只往 `_snapshot` 写数据，主线程用 `after()` 取，避免 `RuntimeError: main thread is not in main loop` / `Tk var` 跨线程崩溃。

### 模块地图

| 文件 | 行数 | 职责 |
|---|---|---|
| `live_debug/app.py` | ~3700 | 全部 UI 与业务：`LiveDebugApp`（429）、`_build_ui`（596）、plots（848）、backend（1120）、DWARF（1344）、tree 展开（1419）、symbols（1503）、polling（1702）、plots 绘制（1916）、波形拖动（2260）、历史/CSV（2352）、多物体 3D（2978）、设置（3359/3526）、`main()`（3720+） |
| `live_debug/backend.py` | 290 | `Var`、`pack_value/unpack_value`、`MockBackend`、`JLinkBackend` |
| `live_debug/elfsyms.py` | 340 | `Symbol`、`TypeNode`、`list_symbols`、`load_dwarf_types`（DWARF 解析）、`infer_dtype` |
| `live_debug/filedialog_theme.py` | 300 | 自绘主题化文件对话框 `ThemedFileDialog` + `ask_file()` |
| `live_debug/mesh3mf.py` | 240 | 3MF/STL 解析、顶点聚类抽稀、逐面颜色 |
| `tests/` | — | 20 个单测：DWARF/展开、3MF/STL、姿态数学、文件对话框 |

---

## 4. 关键设计决策（含理由）

1. **波形用 Tk Canvas 自绘，不用 matplotlib**
   matplotlib 整图重绘实测 52 FPS，且在 250 Hz 轮询下 `draw_idle` 会被事件循环饿死；改 Canvas 后 113 FPS，且能逐像素列画 min/max 包络。

2. **文件对话框自绘（`filedialog_theme.py`）**
   Tk 原生 `TkFDialog` 的文件区是 Canvas + 大量经典控件，`option_add` 盖不住、`ttk` 样式也管不到；改成 `ttk.Toplevel` 自绘后深浅色完全一致。

3. **值内联编辑而非弹窗**
   需求原话："直接在值那个窗口内修改，这样也方便我从值内提取值"。用 `watch_tree.bbox(iid, "#3")` + `place()` 覆盖单元格；结构体行禁用（只读 hex）。

4. **连接双模式**
   `Download & Reset` = 连接后 `reset()` + `go()`；`Attach` = 只连接不复位。UI 上是一个 `tk.Button` + `tk_popup`（`tk.Menubutton` 在本机 Tk 下点了不弹，已踩过）。

5. **3D 用 Canvas 正交投影，不用 matplotlib 3D**
   需要拖拽旋转/平移、多物体、逐面着色、轨迹；matplotlib 3D 的交互和性能都不合适。

6. **历史默认全精确**
   保证任意时间窗、悬停、CSV 都是原始样本；内存换正确性。1000 Hz 下每变量约 0.8 GB/小时，需要时开"归档压缩"。

7. **配置 29 键 + `cfg_version` 迁移**
   主题色全部落盘，迁移时保留非颜色键、丢弃旧色值（否则换主题换不干净）。

8. **轮询节拍对齐**
   按 `poll_ms` 对齐计时，读慢时顺延、落后太多自动跳拍，不漂移、不追发。

---

## 5. 最近改动（2026-11-20 这一批）

| 文件 | 内容 |
|---|---|
| `live_debug/app.py` | ① 补 `import re`（修复"停止再开始后 3D 重绘报 `name 're' is not defined`"）；② `_last_dir(kind)`：ELF/模型/CSV 独立记忆；③ 连接菜单（Download/Attach）；④ 3D 右键平移 `_panx/_pany`；⑤ 值内联编辑；⑥ 色块改 22×14 Canvas（原 `tk.Button("■")` 字号一大就巨大，且与 `边长` 同排放不下点不到） |
| `live_debug/filedialog_theme.py` | 新增：自绘主题化文件对话框，替代原生 `askopenfilename` |
| `tests/test_filedialog.py` | 新增：模式匹配 + 大小格式化（修 1.6 MB 显示成 0.0 MB 的 ÷1024 错误） |
| `README.md` | 补连接模式、内联编辑、3D 四种输入、独立目录、自绘对话框 |

---

## 6. 验证状态

- `python -m unittest discover -s tests -q` → **20 tests OK**
- 截图：`media/filedialog_dark.png` / `filedialog_light.png` / `pose_swatch.png` / `app_vscode_dark.png` 等
- Mock 后端下：连接、开始/暂停/停止、内联写值、3D 多物体、波形绘制均正常
- **未验证**：真实 J-Link 的 Download/Attach 两模式、PyInstaller 产物、Windows/macOS

---

## 7. 已知问题与限制

1. **内存**：1000 Hz 全精确保存会线性增长，长时间采集需开归档压缩或缩短时间窗。
2. **采样率**：J-Link 实读速率随变量数量下降，界面显示的"采样 Hz"才是真值。
3. **自绘对话框**：不支持多选、没有侧边栏/最近位置；只按文件类型过滤。
4. **HTM 位置 vs 位置栏**：HTM 模式会取矩阵 3/7/11 作为位置，但"位置"栏填了值时优先——文档里要提醒。
5. **Tk 8.6 无 fontconfig**：必须用 `/usr/bin/python3`，否则中文方块。
6. **`tk.Menubutton` 在本机 Tk 下不弹菜单**（已用 Button+popup 绕过）。
7. **`choose_color` 的 grab**：窗口未映射时 `grab_set` 会抛 `TclError: grab failed: window not viewable`，必须 `wait_visibility` 后再 grab。

---

## 8. 待办

**P0（回归）**
1. 真实 J-Link 上验证 Download & Reset / Attach 两种模式（尤其 Attach 不能复位目标）。
2. 重新跑一次 PyInstaller 打包（`make app`），确认新加的 `filedialog_theme.py` 被打进去。
3. 在 Windows 上至少跑一次（字体/桌面图标路径是 Linux 专用）。

**P1（体验）**
4. 波形分组/多 Y 轴、自动缩放、导出 PNG。
5. 监视表搜索/过滤框。
6. 自绘对话框记住上次目录、支持"最近位置"。
7. 3D 轨迹点的抽稀（长时间采集轨迹会很长）。

**P2（扩展）**
8. 后端插件化（OpenOCD / pyOCD），现在只有 J-Link + Mock。
9. 脚本接口（headless 读变量 / 批量导出），便于自动化测试。

---

## 9. 陷阱清单

- 截图必须用 `winfo_rootx/rooty` + `winfo_width/height` 取 bbox（`winfo_id` 不是顶层窗口）。
- 冒烟测试要 `root.update()` 泵事件；`sleep` 会卡住 `after` 回调。
- 原生文件对话框是模态、自带事件循环，测试时要用 `after()` 定时截图再 `destroy` 它。
- 主题切换后要 `_apply_cfg()` 重新配置 ttk 样式（clam 的 Treeview 白边需 `lightcolor/darkcolor/bordercolor`）。
- 值写入整型 dtype 前要 `int(round(v))`，否则 `struct.pack` 报 "required argument is not an integer"。
