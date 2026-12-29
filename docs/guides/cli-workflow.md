# CLI Workflow Guide

This guide walks through real Orbit command-line workflows, from first install to daily collaboration, scripting, and upgrades. Use `orbit --help` for the concise everyday command list, and see the [CLI Reference](../reference/cli.md) for every flag.

---

## 1. Install & initialize a project

Install the global binary, skills, and configuration with one command:

```bash
orbit install --global
```

On an interactive terminal, the installer detects your system language and harnesses, then leads with a one-confirmation **Recommended Setup** screen (core skills, `orbit tui`, `auto` wake transport, and `auto-wake` default). Choose **Customize step-by-step** if you want to change language, skills profile, harnesses, TUI options, or the wake transport. Existing installations keep the separate `Refresh` / `Reconfigure` / `Cancel` screen.

Initialize any Git repository, linked worktree, or plain folder:

```bash
cd /path/to/your-project
orbit init
```

You can also open `orbit tui` directly in an uninitialized directory: its native **Workspace Init** popup offers to run `orbit init` for you, then continues to the startup check.

For installation options, offline/update details, and uninstall behavior, see [Install](../getting-started/install.md) and [Update & Uninstall](../getting-started/update-uninstall.md).

---

## 2. Create & bind a task without skills

You do not need agent skills to use Orbit. Bare interactive commands guide you through the same task-and-seat setup from any shell.

### Create a task interactively

```bash
orbit init-task
```

On a TTY (and when `--task` / `--goal` / `--by` are omitted), Orbit prompts for:

1. **Goal** — what the task should accomplish.
2. **Task ID** — an editable `snake_case` slug generated from the goal.
3. **Mode** — `cowork` (multi-agent, recommended) or `solo` (single session end-to-end).
4. **Wake mode** — `auto-wake` (default) or `manual`.
5. **Bind a seat now?** — optional immediate create-then-bind flow.

If you prefer deterministic flags (useful in scripts or non-TTY pipelines), pass them explicitly:

```bash
orbit init-task --task fix_retry_timeout --goal "Cap HTTP retries at 3s" --by planner --mode cowork
```

### Bind a seat interactively

When you open a second terminal, switch harnesses, or resume later in a fresh chat, run:

```bash
orbit bind
```

The interactive picker asks for:

1. **Task** — auto-selected if only one active task exists, otherwise pick from active tasks.
2. **Role** — `planner`, `executor`, `reviewer`, or `solo`.
3. **Seat / transport** — Orbit discovers live seats via `discover_seats()` and labels each option as `auto-wake` vs `manual wake only` (auto-generating a session label such as `planner/rex` or `executor/pi`):
   - **Terminal seats (`herdr_pane`, `rex_block`, `tmux_pane`)** — auto-wake into an already-open interactive agent terminal for live same-session watching (current pane/block listed first).
   - **ACP (`acp`)** — headless JSON-RPC background wake (`--new-session` or `--latest`); monitor and approve permissions in `orbit tui` Tab `2` (`Live`).
   - **Manual (`external_card`)** — manual wake only; no daemon wake-ups.

Inside a multiplexer, terminal handles auto-fill from environment variables; otherwise pass `--handle` explicitly. For deterministic use:

```bash
orbit bind --task fix_retry_timeout --role planner --session planner/agy-rex \
  --harness antigravity --transport rex_block --replace
```

### Create a task from `orbit tui`

Open the cockpit:

```bash
orbit tui
```

When the workspace has no active tasks, the empty board shows a concise card: **press `n` to create your first task**. The native **Create Task** modal collects the goal, an editable auto-slugged task ID, `cowork`/`solo`, and `auto-wake`/`manual`, then creates the task through the same `orbit init-task` workflow.

---

## 3. Everyday check, handoff, decisions & slices

### Check the board

```bash
orbit status
orbit seats
```

On a TTY, `orbit status` prints a readable summary of active tasks, state, stage, next step, and attention flags. Piped output defaults to JSON so scripts can parse it directly.

### Hand off work

`orbit handoff` updates the task board atomically and optionally wakes the next role under `auto-wake`:

```bash
orbit handoff --task fix_retry_timeout --by planner --state ready \
  --next "Executor: implement retry cap and tests" --msg "Plan approved"
```

When handing back for review, set `--state review` and point `--next` at the reviewer or planner. Use `--no-wake` when you want to record a handoff without triggering `orbitd`.

### Record decisions

Keep rationale and corrections on the task board instead of scattering them across chat:

```bash
orbit decide --task fix_retry_timeout --by planner --msg "Retry cap is 3s with jitter"
```

### Work with slices and readiness

For larger tasks, split work into bounded slices with dependencies and use `orbit ready` to find unblocked work:

```bash
orbit slice upsert --task fix_retry_timeout --slice s1 --title "Add retry cap" --by planner
orbit slice list --task fix_retry_timeout
orbit ready --task fix_retry_timeout
```

### Find anything across the workspace

```bash
orbit search "retry cap"
```

`orbit search` scans `.orbit/` directly, so results are always fresh without an index build.

---

## 4. Auto-wake & `orbitd` lifecycle

`auto-wake` is the default execution mode for new tasks. Once `orbitd` is running, role handoffs enqueue wakes for bound seats automatically; `orbitd` never spawns new agents on its own.

### Switch mode and inspect seats

```bash
orbit mode --task fix_retry_timeout --execution auto-wake
orbit mode --task fix_retry_timeout --execution manual
orbit seats
```

`orbit mode --by` is optional and defaults to `human`. You can also click the `auto-wake` / `manual` chip in the bottom-left status bar of `orbit tui`.

### Manage `orbitd`

```bash
orbit daemon start --background
orbit daemon status --format text
orbit daemon stop
```

Inside `orbit tui`, the bottom-left `orbitd` chip shows live/off/stale status and can start `orbitd` with one key or click. Use `orbit daemon tick` for a single foreground wake-policy pass in diagnostics or tests.

### Watch a live seat

```bash
orbit watch --task fix_retry_timeout --role executor
```

`orbit watch` focuses or attaches to a live interactive terminal seat (`herdr_pane`, `rex_block`, `tmux_pane`) so you can follow the same session Orbit wakes. For ACP seats, stream coalesced transcript blocks with:

```bash
orbit acp logs --task fix_retry_timeout --role executor --follow
```

---

## 5. Machine-readable scripting & agent automation

Orbit adapts its output to the caller:

- **Interactive TTY:** human-readable `text` output by default, with concise human `error: ...` messages on stderr.
- **Piped / redirected stdout:** `json` output by default, preserving backward-compatible machine parsing.
- **Explicit `--format`:** always wins, even inside a PTY. Pass `--format json` for JSON in a terminal, or `--format text` for readable output in a pipeline.

```bash
# Interactive human summary
orbit status --format text

# Stable JSON for scripts/agents (even inside a PTY)
orbit status --format json
orbit seats --format json
orbit daemon status --format json
```

Write commands also accept `--format` and print clean JSON when requested. Keep `--format json` on automation commands so human-oriented default changes never break parsing.

For full flags, see the [CLI Reference](../reference/cli.md).

---

## 6. Update, health checks & safe uninstall

### Health check

```bash
orbit doctor
```

`orbit doctor` is strictly read-only and checks schema health, torn JSONL tails, task links, stale claims, and workspace structure. Run it after upgrades or before pushing shared tasks.

### Update

```bash
orbit update
```

`orbit update` verifies release assets against `SHA256SUMS`, shows the `CHANGELOG.md` delta, and updates the installed binary and global assets. Use `--dry-run` to preview, or `--apply` / `--yes` for non-interactive automation. See [Update & Uninstall](../getting-started/update-uninstall.md).

### Safe uninstall

```bash
orbit uninstall --dry-run
orbit uninstall --yes
```

By default, uninstall removes the binary, managed skills, and generated assets while preserving `~/.config/orbit/` and all project `.orbit/tasks/` boards. Use `--purge` or `--repo --purge-tasks` only when you explicitly want destructive cleanup, and start with `--dry-run` to preview every path.

---

## Related guides

- New to Orbit? Start with [First Task](../getting-started/first-task.md) and [Cowork (Multi-Agent)](../getting-started/cowork.md).
- Want live terminal wake-ups or headless ACP loops? Read [Wake-Up Mechanics & Terminals](../transport/wake-up.md) and [ACP Always-On Wake-Ups](acp-always-on.md).
- Need every command and flag? Use the [CLI Reference](../reference/cli.md).
