# Orbit

**Keep agents in orbit around a single shared board — 让多个 Agent 围绕同一块共享任务板轻量协同。**

按下面 4 步直接跑通你的第一个任务并在 `orbit tui` 中看到实时看板——无论在 Git 仓库**还是**普通空目录都可以运行。

---

## 4 步跑通 Orbit

### 1. 安装 `orbit` 并完成全局引导配置

下载并校验 SHA-256 后将 `orbit`（内置原生 `orbit tui`）安装到 `~/.local/bin/orbit`，并自动启动交互式中英文安装向导（加 `--no-setup` 可跳过，之后随时可运行 `orbit install --global` 重新配置）。

```bash
curl -fsSL https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh | sh -s -- --version v0.3.4
```

*你应该看到：* `✓ Installed orbit (...) -> ~/.local/bin/orbit`，随后进入交互式向导并输出 `✓ Orbit 全局安装完成（v0.3.4）`。

*需要升级或卸载？* 直接查看 [更新与卸载](getting-started/update-uninstall.md)（`orbit update` / `orbit uninstall` 或 `scripts/update.sh` / `scripts/uninstall.sh`）。

### 2. 初始化当前工作区

在目标目录创建 `ORBIT.md` 和 `.orbit/`（普通 Git 仓库、Git worktree **或**普通非 Git 目录均可）。

```bash
cd /path/to/your-repo && orbit init
```

*你应该看到：* `✓ Orbit 仓库初始化完成`，同时生成 `ORBIT.md` 与 `.orbit/`。

### 3. 创建并绑定第一个任务

打开一个新的编程 Agent CLI 对话（**Antigravity、Pi、Codex CLI 或 Claude Code**；如已打开先重载技能：Antigravity `/skills reload`、Pi `/reload`），运行 **`/create-task`** 即可一步完成任务创建与当前会话绑定。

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

### 4. 打开终端驾驶舱看板

启动内置的 Ratatui 终端驾驶舱，立即看到刚创建的 `hello` 任务。

```bash
orbit tui
```

*你应该看到：* 左侧 `ACTIVE (1)`（中文界面为 `进行中 (1)`）下显示 **`hello`**，右侧清晰展示 **State**、**Next** 与 **Role**：

![Orbit TUI 看板四要素标注：Task、State、Role、Next](assets/tui-board-annotated.svg)

随时按 `q` 退出 `orbit tui`。

**下一步：** 继续阅读 [第一个任务](getting-started/first-task.md)（60 秒核心术语与传输协议说明），或查看 [多 Agent 协同（Cowork）](getting-started/cowork.md) 用 `/bind-task` 组合 Planner 与 Executor。

---

## 已用过再看：深入了解 Orbit

### 真实开发实拍（Rex 多 Agent 协同工作区）

![Orbit 在 Rex 中的真实多 Agent 协同界面：左侧 orbit tui 实时看板配合右上 Pi Executor 与右下 Antigravity Planner](assets/display-case01.png)

*Rex 真实开发工作区：左侧 `orbit tui` 同步监控 4 个并行任务（`orbitd · always-on`、`rex_block` 席位与阶段进度），右侧同时运行 Pi Executor（上）与 Antigravity Planner（下）。*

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
