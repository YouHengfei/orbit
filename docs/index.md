# Orbit

**Keep agents in orbit around a single shared board.**

Orbit is a lightweight local-first coordination layer that runs **alongside** your existing coding-agent CLIs (**Antigravity, Pi, Codex CLI, Claude Code**) — letting multiple roles inside one task share state, hand off work cleanly, and automatically wake each other without replacing your agent's native TUI.

Run these 5 steps to create your first task, start automatic wake-ups, and see it live in `orbit tui` — works in any Git repository **or** plain empty folder.

---

## Try Orbit in 5 steps

### 1. Install `orbit` & run guided setup

Downloads the SHA-256 verified single `orbit` binary (bundling the CLI, the companion `orbit tui` cockpit, the `orbitd` wake daemon, and agent skills) and launches the interactive EN/ZH setup wizard so you can pick your harnesses and wake transport.

=== "macOS / Linux"

    ```bash
    curl -fsSL https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh | sh -s -- --version v0.3.5
    ```

=== "Windows (PowerShell)"

    ```powershell
    irm https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.ps1 | iex
    ```

    *Note:* Installs `orbit.exe` to `%LOCALAPPDATA%\orbit\bin` and adds it to your User `PATH` automatically (open a new PowerShell window if `orbit` is not recognized yet).

*What you should see:* `✓ Installed orbit (...)`, followed by the interactive setup wizard and `✓ Orbit global install complete (v0.3.5)`.

*Upgrading or removing Orbit later?* See [Update & Uninstall](getting-started/update-uninstall.md) (`orbit update` / `orbit uninstall` or `scripts/update.sh` / `scripts/uninstall.sh`).

### 2. Initialize a workspace (`orbit init`)

**Why:** Orbit needs a canonical root folder to store shared task boards so all roles (and any linked Git worktrees) read and write the exact same source of truth.
**What happens:** Creates `ORBIT.md` (project index) and `.orbit/` (task storage, automatically excluded from Git) in ~1 second — works in a Git repo, linked worktree, **or** plain non-Git directory.

```bash
cd /path/to/your-repo && orbit init
```

*What you should see:* `✓ Orbit workspace initialized (/path/to/your-repo)` with `ORBIT.md` and `.orbit/` created.

### 3. Create & bind your first `task`

**Why:** A **`task`** (`.orbit/tasks/<id>/`) is Orbit's working unit — one isolated folder that holds the task's `state.md` board, decisions, and handoffs so one agent (`solo`) or multiple roles (`cowork`: Planner / Executor / Reviewer) collaborate without polluting sibling tasks.
**What happens:** Creates `.orbit/tasks/<task_id>/state.md` (defaulting to **`always-on`** wake mode) and binds your current agent session to a role **seat** (`planner`, `executor`, or `solo`).

Open a fresh chat in your coding-agent CLI (**Antigravity, Pi, Codex CLI, or Claude Code** — reload skills first if already open: Antigravity `/skills reload`, Pi `/reload`) and run **`/create-task`**:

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

### 4. Start `orbitd` (for `always-on` role wake-ups)

**Why:** New tasks default to **`always-on`**, meaning when one role finishes and runs `orbit handoff`, the lightweight background daemon **`orbitd`** automatically wakes the next bound role in the same task. Explicitly choosing `always-on` is your automation consent (`trust.json` has been sunset; executable/socket overrides stay global-only in `~/.config/orbit/settings.json`).
**What happens:** Starts `orbitd` in the background for this repo to watch handoffs and deliver wakes *(skip this step if you only want `manual` mode)*.

```bash
orbit daemon start --background --root .
```

*What you should see:* Confirmation that `orbitd` is running in the background.

### 5. Open the companion cockpit (`orbit tui`)

**Why:** **`orbit tui`** is a pure-Rust mission-control cockpit that runs in a side terminal pane **alongside** your coding-agent CLIs — it does **not** replace Antigravity, Pi, Codex, or Claude Code's own interactive TUI. Keep chatting and coding directly in your agent CLI while `orbit tui` gives you one shared live view of all tasks, role seats, files, and diffs.
**What happens:** Opens the 4-tab terminal cockpit (`Board`, `Live`, `Files`, `Diff`) synced live with `.orbit/` and `orbitd`.

```bash
orbit tui
```

*What you should see:* Your task listed on the left rail (`NEEDS YOU` / `ACTIVE`), its **Role Seat Roster**, live **State**, and **Next** action on the right, and a permanent **`● orbitd`** / **`⚠ orbitd off`** health indicator in the bottom-left status bar *(if `orbitd` isn't running yet, `orbit tui` offers a 1-key startup prompt to start it in the background)*:

![Orbit TUI Board annotated with Task, State, Role, and Next](assets/tui-board-annotated.svg)

Press `q` to quit `orbit tui` anytime.

**Next:** Follow [First Task](getting-started/first-task.md) for the 60-second Orbit glossary and wake transport guide, or [Cowork (Multi-Agent)](getting-started/cowork.md) to pair a Planner and Executor with `/bind-task`.

---

## How `orbit tui` works alongside your Agent CLIs

**`orbit tui` is a companion cockpit, not a replacement for your agent's TUI.**

- **What your Agent CLI keeps owning:** Your normal interactive chat, prompt box, model/thinking controls, and coding experience inside **Antigravity, Pi, Codex CLI, or Claude Code**.
- **What Orbit provides:** Shared per-task truth (`.orbit/tasks/<id>/`), role-seat binding, automatic cross-role wake-ups (`orbitd`), live `working` / `review` triage (including automatic alerts when an agent pauses for command authorization), workspace `Files`, 6-layer Git `Diff`, and HITL Decision Cards.
- **How to run them together:** Open a terminal multiplexer (**Rex**, **Herdr**, or **tmux**) — place **`orbit tui`** in one side pane and your **Planner** / **Executor** agent CLIs in the other panes:

![Guided multi-agent workspace in Rex showing orbit tui side pane, Pi Executor CLI, Antigravity Planner CLI, and orbitd auto-wake loop](assets/display-case01-guided.png)

### Automatic role-to-role wake-ups (`orbitd`)

Inside a single task, roles (**Planner ↔ Executor ↔ Reviewer**) can **wake each other automatically on `orbit handoff`** — no manual copy-pasting between terminals. Orbit supports four wake transports:

| Transport | How wake-ups work | Real-time watching? |
|---|---|---|
| **`rex`** (`rex_block`)<br>**`herdr`** (`herdr_pane`)<br>**`tmux`** (`tmux_pane`) *(Recommended)* | `orbitd` injects the wake prompt directly into your already-open interactive agent pane (with streaming & unsent-draft guards). | **Yes — real-time watching** inside your native agent TUI, plus instant human takeover in the exact same chat. |
| **`acp`** *(ACP v1 JSON-RPC)* | `orbitd` runs the woken turn headlessly in the background over JSON-RPC stdio (no multiplexer required). | **No live terminal pane watching yet** — monitor turns & approve `[PERM]` gates in `orbit tui` Tab `2` (`Live`), and resume the agent's CLI session to converse directly. |

---

## Already tried it? Dive deeper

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
