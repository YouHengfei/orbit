# Orbit

**Keep agents in orbit around a single shared board.**

Run these 4 commands to create your first task and see it live in `orbit tui` — works in any Git repository **or** plain empty folder.

---

## Try Orbit in 4 steps

### 1. Install `orbit` & run guided setup

Downloads the SHA-256 verified single binary (`orbit` + native `orbit tui`) into `~/.local/bin/orbit` and automatically launches the interactive EN/ZH setup wizard (pass `--no-setup` to skip, or re-run `orbit install --global` anytime).

```bash
curl -fsSL https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh | sh -s -- --version v0.3.4
```

*What you should see:* `✓ Installed orbit (...) -> ~/.local/bin/orbit`, followed by the interactive setup wizard and `✓ Orbit global install complete (v0.3.4)`.

*Upgrading or removing Orbit later?* See [Update & Uninstall](getting-started/update-uninstall.md) (`orbit update` / `orbit uninstall` or `scripts/update.sh` / `scripts/uninstall.sh`).

### 2. Initialize a workspace

Creates `ORBIT.md` and `.orbit/` in your project root (works in a regular Git repo, linked worktree, **or** plain non-Git directory).

```bash
cd /path/to/your-repo && orbit init
```

*What you should see:* `✓ Orbit workspace initialized (/path/to/your-repo)` with `ORBIT.md` and `.orbit/` created.

### 3. Create & bind your first task

Start a fresh chat in your coding agent CLI (**Antigravity, Pi, Codex CLI, or Claude Code** — reload skills first if already open: Antigravity `/skills reload`, Pi `/reload`) and use **`/create-task`** to create a task and bind your current session in one guided step.

=== "Agent skills (Recommended)"

    ```text
    # Create a new task & bind this session interactively (mode, role, always-on, transport):
    /create-task

    # Attach another session (e.g. Executor) to an existing task:
    /bind-task
    ```

    *What you should see:* A guided 1-screen picker (or single-reply prompt on Pi/Codex) that creates `.orbit/tasks/<task_id>/state.md`, binds your role seat, and prints the board path.

=== "CLI only (no agent needed)"

    ```bash
    orbit init-task --task hello --goal "one-line change" --by planner --mode solo
    ```

    *What you should see:* Confirmation that task `hello` was created with `state: ready` and `execution_mode: always_on`.

### 4. Open the Board

Launches the built-in Ratatui terminal cockpit showing your new `hello` task immediately.

```bash
orbit tui
```

*What you should see:* **`hello`** listed under `ACTIVE (1)` on the left rail, with its **State**, **Next**, and **Role** shown on the right:

![Orbit TUI Board annotated with Task, State, Role, and Next](assets/tui-board-annotated.svg)

Press `q` to quit `orbit tui` anytime.

**Next:** Follow [First Task](getting-started/first-task.md) for the 60-second Orbit glossary and wake transport guide, or [Cowork (Multi-Agent)](getting-started/cowork.md) to pair a Planner and Executor with `/bind-task`.

---

## Already tried it? Dive deeper

### Orbit in action (live multi-agent workspace in Rex)

![Orbit live multi-agent workspace in Rex: orbit tui side pane alongside Antigravity Planner and Pi Executor](assets/display-case01.png)

*Real development session inside Rex: `orbit tui` on the left tracking 4 parallel tasks (`orbitd · always-on`, `rex_block` seats, stage badges) alongside a Pi Executor (top-right) and Antigravity Planner (bottom-right).*

### How Orbit works: one `task` as the working unit

Orbit organizes all work around a **`task`** (`.orbit/tasks/<id>/`). One task is a self-contained working unit that can be owned by:

- **One agent (`solo` mode):** a single session owns planning, edits, and tests end-to-end with resumable history.
- **Multiple agents (`cowork` mode):** a high-reasoning **Planner** and faster **Executor** (plus optional **Reviewer**) collaborate on the same task across **Antigravity, Pi, Codex CLI, Claude Code, or any ACP v1 harness** without leaking sibling tasks into context.

### Orbit vs. native subagents

**Vendors make agents smarter inside one stack. Orbit makes different agents and humans collaborate on one shared, auditable task board.**

| Situation | Best fit |
|---|---|
| One agent inside one product; quick internal decomposition; no cross-vendor handoff needed | **Native subagents / goals / swarms** |
| Multiple agents, harnesses, or a human sharing one auditable task truth, explicit handoffs, human gates, and low-context role isolation | **Orbit** (`orbit` CLI + `.orbit/` shared board) |

### Architecture overview

![Orbit architecture overview](assets/orbit-arch.jpg)

| Area | Guide |
|---|---|
| Step-by-step first task, Orbit terms & wake transports | [First Task](getting-started/first-task.md) |
| Install channels, interactive wizard & `orbit init` | [Install](getting-started/install.md) |
| Upgrade globally (`orbit update` / `update.sh`) & safe uninstall (`orbit uninstall` / `uninstall.sh`) | [Update & Uninstall](getting-started/update-uninstall.md) |
| Multi-agent `always-on` Cowork (Herdr / Rex / tmux & ACP) | [Cowork (Multi-Agent)](getting-started/cowork.md) |
| Real-world workflows & recipes | [Use Cases & Recipes](guides/use-cases.md) |
| 4-tab terminal cockpit (`Board`, `Live`, `Files`, `Diff`) | [Terminal Cockpit (`orbit tui`)](guides/tui.md) |
| Headless ACP v1 wake-ups (`orbitd`) | [ACP Always-On](guides/acp-always-on.md) |
| All explicit skills | [Skills Kit](guides/skills.md) |
| Config files & CLI reference | [Configuration Files](reference/configuration.md) · [CLI Reference](reference/cli.md) |
