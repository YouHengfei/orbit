# 终端驾驶舱（`orbit tui`）

`orbit tui` 是内置在 `orbit` 二进制中的纯 Rust **Ratatui** 终端驾驶舱——无需 Neovim 或任何外部插件，天然兼容 SSH 与 `tmux`，所有写操作均经由 CAS 安全校验。

!!! info "与你的 Agent CLI 配合协作，而非替代它们"
    `orbit tui` 是共享任务驾驶舱，**不是**新的 AI 对话客户端。请继续在你常用的编码 Agent CLI（如 **Antigravity (`agy`)**、**Pi (`pi`)**、**Codex CLI** 或 **Claude Code**）中正常对话和写代码，同时在旁边的终端窗格打开 `orbit tui` 实时观察任务板、Live 执行流、文件与 Diff。

![Rex 多 Agent 协同引导图：左侧 orbit tui 伴随驾驶舱、右上 Pi Executor、右下 Antigravity Planner 与 orbitd 自动唤醒闭环](../assets/display-case01-guided.png)

---

## 启动命令与常用参数

```bash
cd /path/to/your-project && orbit tui   # 未初始化目录也可直接运行（自动弹出 Workspace Init）
orbit tui --theme dark                  # 主题：terminal | gray | dark | light
orbit tui --ascii                       # 纯 ASCII 边框与符号（也可用 ORBIT_ASCII=1）
orbit tui --task orbit_opt              # 启动后直接聚焦指定任务
orbit tui --readonly                    # 只读模式浏览任务板、文件与 Diff
ORBIT_LANG=zh orbit tui                 # 临时切换中文界面（或在 orbit install --global 永久设置）
```

- **内置 Workspace Init 弹窗：** 在尚未初始化的 Git 仓库或普通目录中运行 `orbit tui`，会弹出原生 **Workspace Init** 对话框——按 **`Enter`** 自动执行 `orbit init`（随后顺畅进入 `orbitd` 健康检查），按 **`Esc`** 零写入退出。一旦已存在 `ORBIT.md` 或 `.orbit/`（或启用 `--readonly`）则绝不打扰。
- **空看板单键建任务：** 当工作区尚无活跃任务时，看板会提示 **`按 n 创建第一个任务`**（随时也可 `Ctrl-P` → `New task`），直接弹窗填写目标、可编辑任务 ID、`cowork`/`solo` 与 `auto-wake`/`manual`。

### 配置与环境变量

| 配置项 | CLI 参数 | 环境变量 | 配置文件（`settings.json`） |
|---|---|---|---|
| **主题** | `--theme terminal\|gray\|dark\|light` | `ORBIT_THEME` | `"tui_theme"` |
| **ASCII 降级** | `--ascii` | `ORBIT_ASCII=1` | 非 UTF-8 终端自动启用 |
| **界面语言** | `orbit install --lang en\|zh` | `ORBIT_LANG=en\|zh` | `"language": "en" \| "zh"` |
| **Live `[THOUGHT]` 显隐** | Live 内按 `v` | `ORBIT_LIVE_SHOW_THOUGHTS` | `orbit acp config --live-thoughts on\|off` |
| **Live 内存行数上限** | — | `ORBIT_LIVE_HISTORY_LINES` | `orbit acp config --live-history 500` |

完整配置文件结构与优先级见 [配置文件说明](../reference/configuration.md)。

---

## 4 个核心标签页

随时按 **`1` / `2` / `3` / `4`** 或用鼠标点击顶部标签栏切换：

### `1` 看板（Board）— 共享任务真相与控制面

![Orbit TUI 看板四要素标注：Task、State、Role、Next](../assets/tui-board-annotated.svg)

- **左侧栏：** `进行中（ACTIVE）`、`已关闭（CLOSED，按 c 切换）`、`资源占用（CLAIMS，按 C 切换）`；展开任务可浏览 `state.md`、`stages/`（右侧对齐显示实时进度 `done`/`已完成` 或 `k/n`）、`assets/` 与 `README.md`。
- **主面板：** 宽度自适应 Markdown 表格与语法高亮代码块、突出显示的 `Current state`（含实时 `● running (<role>)` 与阶段进度）、**角色席位（Role Seat Roster）**（每 ~200ms 综合 `orbitd` 与本地会话 JSONL 探测实时同步 `working`/`idle`，高亮展示传输协议 `acp` / `rex_block` / `herdr_pane` / `tmux_pane`；ACP 权限暂停时在对应角色行显示琥珀色 `[PERM · 2 Live]` 提示并将审批留在 Tab `2` `实时`）、任务级待处理决策卡（`a` 应答）与活跃切片表；按 **`l`** 打开底部实时 `runs/*.log` 追踪分屏。
- **常驻底部状态栏（`orbitd` 健康检测与 `auto-wake` 模式切换）：**
  - 左下角在全部 4 个标签页（`看板`、`实时`、`文件`、`差异`）中并排常驻展示项目级守护进程健康状态与当前任务的唤醒模式：**`● orbitd · auto-wake 0/10`**（或 **`manual`**、**`⚠ orbitd off`**、**`⚠ orbitd stale`**）。
  - **启动健康检查：** 打开 `orbit tui` 时执行 `<1ms` 只读扫描；当存在活跃 `auto-wake` 任务或待派发唤醒而 `orbitd` 未运行/PID 失效时，会弹出单键 **`orbitd Health Check`** 弹窗，按 `Enter` 即可后台启动（`Esc` 保持关闭；`--readonly` 或纯 `manual` 仓库绝不打扰）。
  - 随时点击左下角 **`⚠ orbitd off`** / **`⚠ orbitd stale`**（或按 **`Ctrl-P`**）启停守护进程，点击 **`auto-wake`** / **`manual`**（或按 **`M`**）即时切换当前任务的唤醒模式。

### `2` 实时（Live）— ACP 实时执行流

![Orbit TUI 实时（Live）标签四要素标注：角色席位树、流与工具折叠、行内 PERM 审批与 ACP 观察边界](../assets/tui-live-preview.svg)

任意 ACP 角色运行时，`Live` 标签会亮起小圆点提示（不打断当前焦点）：

- **左侧 `Task → Role → Seat` 树：** `↑`/`↓` 或鼠标点击切换席位，显示实时 `● running · 12s` / `○ idle`。
- **双视图（`m`）：** `Single`（单席位聚焦）与 `Merged`（任务级按时间合并流，左侧色条区分角色，`R` 循环过滤角色）。
- **高可读排版：** 无方括号的 `── seat · ts ──` 轮次头；浅灰 `│` 思考过程严格由 **`v`** 全局切换显隐；单行工具调用（`▸ ✓ Read ...`、`▸ ✓ $ ...`）及连续成功工具聚合（按 **`t`** 展开/收起详情）；向上滚动暂停自动滚底并显示 `↓ N new`，按 **`End`** 或 **`f`** 恢复追底。
- **行内 `[PERM]` 权限审批：** 遇到敏感操作时直接弹出橙色权限卡，按 **`a`** 选择选项、**`y`** 单次放行或 **`n`** 取消。
- **直接对话说明：** `Live` 负责观察与审批；如需在 ACP 唤醒后与该 Agent 进行交互对话，请重新进入该 Agent 自身会话（如 `agy --resume <id>`、`pi --session <id>`）。

### `3` 文件（Files）— 项目文件树与 Markdown 预览

![Orbit TUI 文件（Files）标签四要素标注：折叠 Git 文件树、模糊找与全文搜、Markdown 渲染与行引用交接](../assets/tui-files-preview.svg)

- 默认折叠、带 Git 状态徽章的工作区文件树 + 渲染 Markdown / `syntect` 代码高亮预览（按 **`r`** 切换源码与渲染态）。
- 按 **`f`** 模糊找文件、**`F`** 全文搜索、**`V` 选行后按 `h`** 直接将代码行范围引用进交接弹窗。

### `4` 差异（Diff）— 6 层并排 Git 审计

![Orbit TUI 差异（Diff）标签四要素标注：6 层 Git 范围栏、改动文件清单、并排差异与 Hunk 导航](../assets/tui-diff-preview.svg)

- 宽终端（`>=88` 列）默认并排 Diff（按 **`v`** 切换统一/并排），顶部提供可点击的 **6 层视图栏**（`Unstaged` / `Staged` / `Local` / `Unpushed` / `Branch` / `History`，`g` 切换、`H` 选提交历史），`]c` / `[c` 跳 hunk，`z` 切换全文上下文，`V` 后按 `h` 引用 diff 行到交接中。

---

## 快捷键速查（应用内按 `?` 随时查看）

| 按键 | 功能 |
|---|---|
| `1` / `2` / `3` / `4` | 切换 `看板` / `实时` / `文件` / `差异` |
| `Tab` / `Shift-Tab` | 切换焦点面板 / 切换打开的任务标签 |
| `j` / `k` / `↑` / `↓` / `Home` / `End` | 移动光标或滚动（支持鼠标滚轮与拖拽分隔线） |
| `b` / `c` / `C` / `l` | 切换侧栏 / `CLOSED` / `CLAIMS` / 底部 `runs/*.log` 实时日志 |
| `n` / `h` / `D` / `S` / `a` | 创建任务（Create Task）/ 交接（Handoff）/ 记录决策（Decide）/ 改状态 / 应答决策卡 |
| `Live: m / v / t / f / R / a,y,n` | Single↔Merged / 显隐 `[THOUGHT]` / 折叠工具 / 自动滚底 / 过滤角色 / `[PERM]` 审批 |
| `Files/Diff: f / F / r / v / ]c,[c / V+h` | 模糊搜 / 全文搜 / Markdown 源码切换 / 并排切换 / 跳 hunk / 引用行到交接 |
| `T` / `p` / `e` / `Ctrl-P` / `?` / `q` | 切主题 / 复制接力提示词 / `$EDITOR` 打开 / 命令面板 / 帮助 / 退出 |
