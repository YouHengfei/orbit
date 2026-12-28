# Orbit

**Keep agents in orbit around a single shared board — 让多个 Agent 围绕同一块共享任务板轻量协同。**

Orbit 是一套轻量、本地优先的多 Agent 协同层，**配合你现有的编程 Agent CLI（Antigravity、Pi、Codex CLI、Claude Code）一起使用**——不替代 Agent 原生终端界面，而是让同一任务内的多个角色共享任务板、清晰交接并相互自动唤醒。

按下面 5 步创建第一个任务、启动自动唤醒，并在 `orbit tui` 中实时查看看板——无论在 Git 仓库**还是**普通空目录都可以运行。

---

## 5 步跑通 Orbit

### 1. 安装 `orbit` 并完成全局引导配置

下载并校验 SHA-256 后安装单一 `orbit` 二进制（内置 CLI、伴随式 `orbit tui` 驾驶舱、`orbitd` 唤醒守护进程与技能集），并自动启动中英文交互式安装向导，帮助你选择已装 Harness 与唤醒传输协议。

=== "macOS / Linux"

    ```bash
    curl -fsSL https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh | sh -s -- --version v0.3.5
    ```

=== "Windows（PowerShell）"

    ```powershell
    irm https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.ps1 | iex
    ```

    *提示：* 自动将 `orbit.exe` 安装到 `%LOCALAPPDATA%\orbit\bin` 并写入用户 `PATH`（若当前终端未识别 `orbit`，重开一个 PowerShell 窗口即可）。

*你应该看到：* `✓ Installed orbit (...)`，随后进入交互式向导并输出 `✓ Orbit 全局安装完成（v0.3.5）`。

*需要升级或卸载？* 直接查看 [更新与卸载](getting-started/update-uninstall.md)（`orbit update` / `orbit uninstall` 或 `scripts/update.sh` / `scripts/uninstall.sh`）。

### 2. 初始化当前工作区（`orbit init`）

**为什么需要：** Orbit 需要一个唯一的共享任务板根目录，确保同一仓库（及所有 linked Git worktree）下的各个角色读写同一份状态真相。
**运行后会发生什么：** 1 秒内生成 `ORBIT.md`（项目索引）与 `.orbit/`（任务存储目录，在 Git 仓库中自动配置本地忽略）——支持普通 Git 仓库、Git worktree **或**普通非 Git 目录。

```bash
cd /path/to/your-repo && orbit init
```

*你应该看到：* `✓ Orbit 仓库初始化完成`，同时生成 `ORBIT.md` 与 `.orbit/`。

### 3. 创建并绑定第一个 `task`（任务）

**为什么需要：** **`task`**（`.orbit/tasks/<id>/`）是 Orbit 的基本工作单元——每个任务拥有独立的 `state.md` 任务板、决策和交接记录，既可由单 Agent 独立推进（`solo`），也可由多角色协同（`cowork`：Planner / Executor / Reviewer），且绝不串读兄弟任务。
**运行后会发生什么：** 生成 `.orbit/tasks/<task_id>/state.md`（默认启用 **`always-on`** 自动唤醒模式），并将你当前的 Agent 会话绑定为一个角色**席位（seat）**。

打开一个新的编程 Agent CLI 对话（**Antigravity、Pi、Codex CLI 或 Claude Code**；如已打开先重载技能：Antigravity `/skills reload`、Pi `/reload`），运行 **`/create-task`**：

=== "通过 Agent 技能（推荐）"

    ```text
    # 交互式创建新任务并自动绑定当前会话（协作模式、角色、always-on 与传输协议）：
    /create-task

    # 将另一个会话（如 Executor）绑定到已有任务：
    /bind-task
    ```

    *你应该看到：* 单屏交互选择器（Pi/Codex 为单次回复清单），确认后自动生成 `.orbit/tasks/<task_id>/state.md`、绑定你的角色席位并输出任务板路径。

=== "纯 CLI（无需 Agent）"

    ```bash
    orbit init-task --task hello --goal "one-line change" --by planner --mode solo
    ```

    *你应该看到：* 确认任务 `hello` 已创建，状态为 `ready`，默认执行模式为 `always_on`。

### 4. 启动 `orbitd`（开启 `always-on` 角色自动唤醒）

**为什么需要：** 新建任务默认处于 **`always-on`** 模式——当某个角色完成阶段工作并执行 `orbit handoff` 时，轻量级后台守护进程 **`orbitd`** 会自动唤醒同一任务里的下一个绑定角色。显式选择 `always-on` 即代表你的自动化授权（旧版 `trust.json` 门槛已下线；可执行文件/Socket 路径覆盖严格限定于全局 `~/.config/orbit/settings.json`）。
**运行后会发生什么：** 在后台为当前仓库启动 `orbitd` 持续监听交接并派发唤醒*（如仅使用 `manual` 手动模式，可跳过此步）*。

```bash
orbit daemon start --background --root .
```

*你应该看到：* 确认 `orbitd` 已在后台正常运行。

### 5. 打开伴随式终端驾驶舱（`orbit tui`）

**为什么需要：** **`orbit tui`** 是纯 Rust 伴随式任务控制面板，放在你的编程 Agent CLI 旁边的侧栏窗格里一起使用——它**不会替代** Antigravity、Pi、Codex 或 Claude Code 原生的对话 TUI。你依然在自己熟悉的 Agent CLI 里对话和编码，`orbit tui` 负责集中展示所有任务、角色席位、文件与差异。
**运行后会发生什么：** 启动 4 标签终端驾驶舱（`看板`、`实时`、`文件`、`差异`），实时同步 `.orbit/` 状态与 `orbitd` 运行态势。

```bash
orbit tui
```

*你应该看到：* 左侧栏按 `NEEDS YOU` / `ACTIVE` 列出任务，右侧展示 **Role Seat Roster（角色席位）**、实时 **State** 与 **Next** 下一步动作，左下角常驻显示 **`● orbitd`** / **`⚠ orbitd off`** 健康状态*（若 `orbitd` 尚未启动，`orbit tui` 会在启动时提示按 `Enter` 一键后台拉起）*：

![Orbit TUI 看板四要素标注：Task、State、Role、Next](assets/tui-board-annotated.svg)

随时按 `q` 退出 `orbit tui`。

**下一步：** 继续阅读 [第一个任务](getting-started/first-task.md)（60 秒核心术语与传输协议说明），或查看 [多 Agent 协同（Cowork）](getting-started/cowork.md) 用 `/bind-task` 组合 Planner 与 Executor。

---

## `orbit tui` 如何与你的 Agent CLI 配合使用

**`orbit tui` 是伴随式任务驾驶舱，并不替代 Agent 原生 TUI。**

- **你的 Agent CLI 继续负责：** 在 **Antigravity、Pi、Codex CLI 或 Claude Code** 中的日常对话、模型/思考档位控制与交互式编程体验。
- **Orbit 负责提供：** 以任务为单位的共享真相（`.orbit/tasks/<id>/`）、角色席位绑定、`orbitd` 跨角色自动唤醒、实时 `working` / `review` 状态聚合（Agent 暂停等待命令授权时自动上浮提醒）、工作区 `文件` 浏览、6 层 Git `差异` 审计与人工决策卡。
- **推荐搭配方式：** 在终端复用器（**Rex**、**Herdr** 或 **tmux**）中分屏——一侧打开 **`orbit tui`**，另一侧打开你的 **Planner** 和 **Executor** Agent CLI：

![Rex 多 Agent 协同引导图：左侧 orbit tui 伴随驾驶舱、右上 Pi Executor、右下 Antigravity Planner 与 orbitd 自动唤醒闭环](assets/display-case01-guided.png)

### 任务内角色自动互唤醒（`orbitd`）

在同一个任务内，不同角色（**Planner ↔ Executor ↔ Reviewer**）可以在执行 `orbit handoff` 后**自动唤醒对方**——无需人工来回复制粘贴上下文。Orbit 支持四种唤醒传输协议：

| 传输协议 | 唤醒方式 | 是否支持实时观看？ |
|---|---|---|
| **`rex`**（`rex_block`）<br>**`herdr`**（`herdr_pane`）<br>**`tmux`**（`tmux_pane`）*（推荐）* | `orbitd` 直接向你已打开的交互式 Agent 窗格投递唤醒提示（内置流式输出与未发送草稿保护）。 | **支持实时观看**——直接在 Agent 原生 TUI 里看它实时输出，随时无缝接管同一会话。 |
| **`acp`** *（ACP v1 JSON-RPC）* | `orbitd` 通过 JSON-RPC stdio 在后台无头执行被唤醒轮次（无需终端复用器）。 | **暂不支持终端实时观看**——需在 `orbit tui` 的 `2 实时` 标签观察进度与审批 `[PERM]`，若要直接对话需通过 Agent CLI 恢复对应会话。 |

---

## 已用过再看：深入了解 Orbit

### 核心工作单元：以一个 `task` 为中心（单 Agent 或多 Agent 协同）

Orbit 以 **`task`**（`.orbit/tasks/<id>/`）作为最小工作单元，一个任务既可以由单个 Agent 独立完成，也可以由多个 Agent 协同完成：

- **单 Agent 模式（`solo`）：** 单个会话端到端负责目标、代码修改与验证，随时可断点续做。
- **多 Agent 模式（`cowork`）：** 高推理 **Planner** 与低成本 **Executor**（及可选 **Reviewer**）跨 **Antigravity、Pi、Codex CLI、Claude Code 或任意 ACP v1 Harness** 围绕同一任务板接力，且绝不串读其他兄弟任务上下文。

### Orbit 与原生 Subagent 的边界

**厂商让单个技术栈里的 Agent 更聪明；Orbit 让不同 Agent 与人类围绕同一块可审计任务板协同。**

| 场景 | 更适合的选择 |
|---|---|
| 只在一个编码 Agent 内快速拆分，不需要跨厂商交接 | **原生 Subagent / Goal / Swarm** |
| 不同 Agent、Harness 或人类需要共享可审计任务真相、显式交接、人工关卡与低上下文隔离 | **Orbit**（`orbit` CLI + `.orbit/` 共享任务板） |

### 架构概览

![Orbit 架构概览](assets/orbit-arch.jpg)

| 主题 | 文档入口 |
|---|---|
| 首个任务完整步骤、核心术语与传输协议 | [第一个任务](getting-started/first-task.md) |
| 安装方式、交互向导与 `orbit init` | [安装指南](getting-started/install.md) |
| 全局升级（`orbit update` / `update.sh`）与安全卸载（`orbit uninstall` / `uninstall.sh`） | [更新与卸载](getting-started/update-uninstall.md) |
| 多 Agent `always-on` 协同（Herdr / Rex / tmux 与 ACP） | [多 Agent 协同（Cowork）](getting-started/cowork.md) |
| 真实工作流与典型配方 | [典型用例](guides/use-cases.md) |
| 4 标签终端驾驶舱（`看板` / `实时` / `文件` / `差异`） | [终端驾驶舱（`orbit tui`）](guides/tui.md) |
| 无头 ACP v1 自动唤醒（`orbitd`） | [ACP Always-On 自动唤醒](guides/acp-always-on.md) |
| 全部按需显式技能 | [技能集](guides/skills.md) |
| 配置文件与 CLI 命令参考 | [配置文件说明](reference/configuration.md) · [CLI 命令参考](reference/cli.md) |
