# CLI 工作流指南

本页按真实使用流程介绍 Orbit 命令行操作：从首次安装到日常协作、脚本自动化与升级卸载。想快速查看常见命令可运行 `orbit --help`；完整参数见 [CLI 命令参考](../reference/cli.md)。

---

## 1. 安装并初始化项目

一条命令完成全局二进制、技能与配置安装：

```bash
orbit install --global
```

在交互式终端中，安装器会自动检测系统语言与已安装的 Harness，并首先展示一键确认的 **推荐配置（Recommended Setup）** 页面（核心技能、`orbit tui`、`auto` 唤醒传输与默认 `auto-wake`）。如需调整语言、技能档位、目标工具、TUI 选项或唤醒传输，选择 **逐步自定义（Customize step-by-step）** 即可。已有安装仍会先显示独立的 `快速刷新` / `重新配置` / `取消` 页面。

在任意 Git 仓库、linked worktree 或普通文件夹中初始化：

```bash
cd /path/to/your-project
orbit init
```

也可以在尚未初始化的目录直接运行 `orbit tui`：内置的 **工作区初始化（Workspace Init）** 弹窗会询问并代你执行 `orbit init`，完成后继续进入启动健康检查。

安装选项、离线/更新细节与卸载行为见 [安装指南](../getting-started/install.md) 与 [更新与卸载](../getting-started/update-uninstall.md)。

---

## 2. 不依赖技能创建并绑定任务

没有加载 Agent 技能也能完整使用 Orbit：在任意终端直接运行交互式命令即可完成相同的任务与席位配置。

### 交互式创建任务

```bash
orbit init-task
```

在交互式 TTY（且省略 `--task` / `--goal` / `--by`）时会依次引导：

1. **目标（Goal）** — 这个任务要完成什么。
2. **任务 ID** — 根据目标生成的 `snake_case` 标识，可编辑。
3. **协作模式** — `cowork`（多 Agent 协同，推荐）或 `solo`（单会话端到端）。
4. **唤醒模式** — `auto-wake`（默认）或 `manual`。
5. **是否立即绑定席位？** — 选择后可创建任务并马上进入绑定流程。

在脚本或非交互管道中，可显式传入参数以获得确定性行为：

```bash
orbit init-task --task fix_retry_timeout --goal "将 HTTP 重试超时上限设为 3 秒" --by planner --mode cowork
```

### 交互式绑定席位

打开第二个终端、切换 Harness，或上下文快满需要新开会话继续时，运行：

```bash
orbit bind
```

交互式选择器会依次询问：

1. **任务** — 若仅有一个活跃任务则自动选中，否则从当前活跃任务中选择。
2. **角色** — `planner`、`executor`、`reviewer` 或 `solo`。
3. **席位与传输协议** — Orbit 会自动发现本机实时席位并明确标注 `auto-wake` 与 `manual wake only`（同时自动生成如 `planner/rex`、`executor/pi` 等会话标签）：
   - **实时终端席位（`herdr_pane`、`rex_block`、`tmux_pane`）** — 支持在已打开的交互式 Agent 终端中同会话实时唤醒与观看（当前窗格/块置顶）。
   - **ACP（`acp`）** — 后台无头 JSON-RPC 唤醒（可选新建或绑定最近会话）；在 `orbit tui` 的 `2 实时` 标签查看进度并审批权限。
   - **手动模式（`external_card`）** — 仅手动唤醒，不由守护进程自动唤醒。

在终端复用器内运行时，终端句柄会从环境变量自动填充；否则可显式传入 `--handle`。确定性绑定示例：

```bash
orbit bind --task fix_retry_timeout --role planner --session planner/agy-rex \
  --harness antigravity --transport rex_block --replace
```

### 在 `orbit tui` 中创建任务

打开终端驾驶舱：

```bash
orbit tui
```

当工作区还没有活跃任务时，空看板会显示精简提示：**按 `n` 创建第一个任务**。内置的 **创建任务（Create Task）** 弹窗会收集目标、可编辑的自动任务 ID、`cowork`/`solo` 与 `auto-wake`/`manual`，并通过同一套 `orbit init-task` 流程落盘。

---

## 3. 日常查看、交接、决策与切片

### 查看任务板

```bash
orbit status
orbit seats
```

在交互式 TTY 中，`orbit status` 会输出易读摘要：活跃任务、状态、阶段、下一步与需要注意的标记。输出被管道接走时默认转为 JSON，方便脚本直接解析。

### 记录交接

`orbit handoff` 会原子更新任务板，并在 `auto-wake` 模式下按需唤醒下一角色：

```bash
orbit handoff --task fix_retry_timeout --by planner --state ready \
  --next "Executor: 实现重试上限并补测试" --msg "方案已确认"
```

需要交回审核时设置 `--state review`，并在 `--next` 中指明 Planner 或 Reviewer。若只想记录交接但不触发 `orbitd`，使用 `--no-wake`。

### 记录决策

把原因与纠偏记录在任务板上，避免散落在聊天记录里：

```bash
orbit decide --task fix_retry_timeout --by planner --msg "重试上限为 3 秒并带抖动"
```

### 使用切片与就绪列表

较大任务可拆成边界清晰的切片并声明依赖，再用 `orbit ready` 找出当前无阻塞工作：

```bash
orbit slice upsert --task fix_retry_timeout --slice s1 --title "增加重试上限" --by planner
orbit slice list --task fix_retry_timeout
orbit ready --task fix_retry_timeout
```

### 搜索整个工作区

```bash
orbit search "重试上限"
```

`orbit search` 直接扫描 `.orbit/`，无需构建索引即可获得最新结果。

---

## 4. Auto-wake 与 `orbitd` 生命周期

新建任务默认使用 `auto-wake` 执行模式。只要 `orbitd` 在运行，角色交接就会自动为已绑定席位入队唤醒；`orbitd` 本身绝不会另行启动新 Agent。

### 切换模式与查看席位

```bash
orbit mode --task fix_retry_timeout --execution auto-wake
orbit mode --task fix_retry_timeout --execution manual
orbit seats
```

`orbit mode --by` 可省略，默认是 `human`。也可以在 `orbit tui` 左下角状态栏点击 `auto-wake` / `manual` 切换。

### 管理 `orbitd`

```bash
orbit daemon start --background
orbit daemon status --format text
orbit daemon stop
```

在 `orbit tui` 中，左下角 `orbitd` 状态条会显示运行中/未启动/过期状态，并支持一键或点击启动。诊断或测试时可运行一次前台策略推进：

```bash
orbit daemon tick
```

### 观察实时席位

```bash
orbit watch --task fix_retry_timeout --role executor
```

`orbit watch` 会聚焦或附着到交互式终端席位（`herdr_pane`、`rex_block`、`tmux_pane`），让你在同一个会话里查看 Orbit 唤醒的内容。对于 ACP 席位，可用以下命令持续跟踪合并后的日志块：

```bash
orbit acp logs --task fix_retry_timeout --role executor --follow
```

---

## 5. 机器可读脚本与 Agent 自动化

Orbit 会根据调用环境选择输出格式：

- **交互式 TTY：** 默认输出人类可读的 `text`，错误信息在 stderr 以简洁的 `error: ...` 呈现。
- **管道 / 重定向 stdout：** 默认输出 `json`，保持既有机器解析兼容性。
- **显式 `--format`：** 始终优先级最高，即使在 PTY 内也如此。终端里需要 JSON 就传 `--format json`，管道里需要文本就传 `--format text`。

```bash
# 交互式人类摘要
orbit status --format text

# 脚本/Agent 使用的稳定 JSON（即使位于 PTY 内）
orbit status --format json
orbit seats --format json
orbit daemon status --format json
```

写操作命令同样支持 `--format`，需要机器可读结果时请显式传 `--format json`。在自动化脚本中始终加上 `--format json`，可避免人类默认格式变化影响解析。

完整参数请查阅 [CLI 命令参考](../reference/cli.md)。

---

## 6. 更新、健康检查与安全卸载

### 健康检查

```bash
orbit doctor
```

`orbit doctor` 严格只读，检查 schema 健康、断行 JSONL、任务链接、过期锁与工作区结构。升级后或推送共享任务前建议先运行一次。

### 更新

```bash
orbit update
```

`orbit update` 会使用 `SHA256SUMS` 校验发布资产、展示 `CHANGELOG.md` 增量，并更新已安装的二进制与全局资源。可用 `--dry-run` 预览，或在自动化环境中传 `--apply` / `--yes`。详见 [更新与卸载](../getting-started/update-uninstall.md)。

### 安全卸载

```bash
orbit uninstall --dry-run
orbit uninstall --yes
```

默认卸载只移除二进制、受管技能与生成资源，会保留 `~/.config/orbit/` 与项目内全部 `.orbit/tasks/` 任务板。只有明确需要彻底清理时才使用 `--purge` 或 `--repo --purge-tasks`，并建议先用 `--dry-run` 预览所有路径。

---

## 相关指南

- 初次上手：阅读 [第一个任务](../getting-started/first-task.md) 与 [多 Agent 协同（Cowork）](../getting-started/cowork.md)。
- 想使用实时终端唤醒或无头 ACP 循环：阅读 [唤醒机制与终端行为](../transport/wake-up.md) 与 [ACP Always-On 自动唤醒](acp-always-on.md)。
- 查询全部命令与参数：[CLI 命令参考](../reference/cli.md)。
