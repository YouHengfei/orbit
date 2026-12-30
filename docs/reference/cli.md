# CLI Reference

Every `orbit` command supports `--root <ROOT>` (auto-detected via `ORBIT_TARGET_ROOT`, ancestor `ORBIT.md`/`.orbit/`, or Git common dir) and `--timeout <SECS>`. Most commands support `--format json | text`.

Run `orbit` with no subcommand for a quick workspace overview / getting-started card, or `orbit <command> --help` for full option details. For a task-oriented walkthrough of everyday commands and scripting, see the [CLI Workflow Guide](../guides/cli-workflow.md). See [Configuration Files](configuration.md) for all `~/.config/orbit/` and `.orbit/` config files.

---

## Installation, Setup & Health

| Command | What it does | Example |
|---|---|---|
| `orbit` *(bare)* | Print a workspace summary (inside an Orbit repo) or quick-start card (in an empty dir) | `orbit` |
| `orbit install --global` | Interactive EN/ZH guided installer (`--yes`, `--profile full\|core\|minimal`, `--skills`, `--harnesses`, `--lang en\|zh`, `--dry-run`, `--no-hooks` to skip agent hook adapters) | `orbit install --global` |
| `orbit init` | Initialize `ORBIT.md` and `.orbit/` in any Git repo, linked worktree, or plain folder (`--vendor` adds Python `coord.py`) | `orbit init` |
| `orbit update` | SHA256SUMS-verified online (or `--source-dir`) self-update with `CHANGELOG.md` delta (`--dry-run` / `--apply` / `--yes`) | `orbit update` |
| `orbit uninstall` | Safe-by-default global or `--repo` uninstall (preserves `~/.config/orbit/` & repo `.orbit/tasks/` unless `--purge` / `--purge-tasks`) | `orbit uninstall --dry-run` |
| `orbit doctor` | Strictly read-only workspace health check (schema, torn JSONL, links, stale claims) | `orbit doctor --format text` |
| `orbit migrate` | Lossless, paused-writer & backup-gated `v4` Markdown → `v5` JsonlDir migration | `orbit migrate --dry-run` |
| `orbit guide [topic]` | Print compile-time embedded offline guides (`trust`, `tools`, etc.) | `orbit guide trust` |

---

## Tasks, Handoffs, Decisions & Slices

| Command | What it does | Example |
|---|---|---|
| `orbit status` | Read-only global or single-task (`--task <id>`) status with `[STALE?]` hints | `orbit status --format text` |
| `orbit init-task` | Create a new task folder (`.orbit/tasks/<id>/`) as a `cowork` or `solo` working unit (defaults to `--execution auto-wake`; pass `--execution manual` to opt out; `always-on` accepted as alias) | `orbit init-task --task hello --goal "fix bug" --by planner --mode solo` |
| `orbit handoff` | Record an atomic CAS-checked handoff updating `State` and `Next` (`--to <seat\|role>` sets `Next` if `--next` is omitted, or routes wake to `--to` while storing `--next` text; `--wake` / `--no-wake`) | `orbit handoff --task hello --by planner --state ready --to executor:backend --next "executor:backend — run tests" --msg "Ready"` |
| `orbit notify` | Wake a bound seat or role without transferring `Next` (coalesced when busy; recorded in `## Notices`) | `orbit notify --task hello --by planner --to reviewer:security --msg "Please audit auth diff"` |
| `orbit decide` | Record an atomic decision (`--kind correction` for retrospective lessons) | `orbit decide --task hello --by planner --msg "Use JSONL SSOT"` |
| `orbit set-state` | Transition workflow state (`ready`, `running`, `blocked`, `review`, `done`, `cancelled`) | `orbit set-state --task hello --state done --by planner` |
| `orbit slice` | Manage parallel slices (`upsert`, `list`, `ready`) with `(slice_id, attempt_id)` fencing, `--owner <seat>`, `--write-scope`, & DAG edges | `orbit slice upsert --task hello --slice api --owner executor:api --write-scope "src/api/**" --title "Add test" --by planner` |
| `orbit ready` | List zero-blocker ready tasks or slices respecting `blocks` edges | `orbit ready --task hello --format text` |
| `orbit card` | Open/list/answer HITL Decision Cards (`select`, `confirm`, `input`, `editor`) | `orbit card list --task hello` |
| `orbit exec` | Run a bounded command capturing `runs/<run_id>/{output.log,run.json}` | `orbit exec --task hello -- pytest` |

---

## Claims, Worktrees & Search

| Command | Purpose |
|---|---|
| `orbit claim` | Acquire an exclusive resource claim (`--task`, `--session`, `--resource`, `--pid`, `--ttl <secs>`) |
| `orbit release` | Release an active resource claim (`--task <id> --session <session> --claim <claim_id>`) |
| `orbit worktree` | Manage linked Git worktrees sharing one canonical `.orbit/` root |
| `orbit index` / `orbit search` | `orbit search` scans `.orbit/` directly (always fresh, no SQLite cache); `orbit index {search,rebuild,status}` is deprecated for one version and prints a warning to stderr while keeping stdout JSON valid |

---

## Wake Transports, ACP Always-On, Seats & Daemon

| Command | Purpose |
|---|---|
| `orbit transport doctor` | Inspect available wake transports (`herdr_pane`, `rex_block`, `tmux_pane`, `acp`, `external_card`) and explain active selection |
| `orbit transport use <backend>` | Persist your preferred default wake transport (`auto`, `herdr_pane`, `rex_block`, `tmux_pane`, `acp`, `external_card`) globally or `--local` |
| `orbit transport config` | Configure fallback priority (`--fallback`) or explicit backend binary/socket paths (`--bin`, `--socket`) |
| `orbit watch --task <id> --role <r>` | Focus or attach to a live interactive terminal seat (`herdr_pane`, `rex_block`, `tmux_pane`) for same-session watching |
| `orbit acp list` | Show all 14 ACP v1 harnesses (availability, tier, command) |
| `orbit acp use <harnesses...>` | Persist your default ACP harnesses in global (or `--local`) `settings.json` |
| `orbit acp doctor` | Live-probe configured (or `--all` / `--harness`) ACP adapters via `initialize` (zero LLM spend) |
| `orbit acp sessions --harness <h>` | List discoverable ACP sessions (`initialize` + `session/list`) |
| `orbit acp models --harness <h>` | Live-discover available models and thinking levels (zero LLM spend) |
| `orbit acp config` | View/set default ACP model/thinking profiles and Live tab settings (`--live-thoughts`, `--live-history`) |
| `orbit acp logs --task <id>` | Print coalesced ACP live transcript blocks from `acp_events.jsonl` |
| `orbit role list\|show\|register\|retire\|restore` | Inspect and manage the 4-layer `ROLE.md` registry (built-ins `planner`, `executor`, `reviewer`, `tracker`, `solo` + `--scope global\|repo\|task` custom roles, `--task <id>` for task scope) |
| `orbit bind` / `orbit unbind` / `orbit seats` | Bind/unbind human-controlled role seats (`--role`, `--slot <name>` for multi-seat `<role>:<slot>`, `--notify` to ping a live planner on join, `--transport herdr_pane\|rex_block\|tmux_pane\|acp\|external_card`, `--handle`, `--acp-session`, `--latest`, `--new-session`, `--cwd`, `--model`, `--thinking`, `--replace`). `orbit seats` is strictly read-only and merges `.orbit/seat-status/` runtime state (`ACP > hook > probe`): JSON adds skip-if-none `runtime_state`, `runtime_source`, `last_event`, `unacked`, and `runtime_detail`; text shows concise badges such as `[live · working]`, `[live · stalled (compact)]`, `[crashed]`, `[unacked]` |
| `orbit hook report --harness <id>` | Single Rust SSOT hook consumer (stdin JSON payload or `--event`/`--state`/`--detail`/`--pid`/`--agent-session-id`/`--cwd`/`--handle` flags; harnesses `antigravity`/`agy`, `pi`, `codex`, `claude-code`, `opencode`). Writes volatile `.orbit/seat-status/<task_id>/<seat>.json` with zero `board_revision` churn; antigravity always prints `{}` | `echo '{"hook_event_name":"Stop"}' \| orbit hook report --harness claude-code --pid "$PPID"` |
| `orbit seat retire` | Safely retire a seat (`--task`, `--seat <role\|role:slot>`): cancels queued wakes, blocks stale `Next` / active claims unless `--next` / `--release-claims` / `--force` |
| `orbit mode` | Configure `auto-wake` (default; `always-on` accepted as alias) vs `manual`, `--acp-permissions supervised\|workspace_auto`, `--max-hops`, `--reset-hops` (`--by` optional, defaults to `human`) |
| `orbit wake` | Explicitly enqueue a wake for a bound role (`--force` bypasses soft draft/busy deferrals while keeping policy & seat checks) |
| `orbit daemon start\|status\|stop\|tick` | Manage the optional background `orbitd` wake daemon (`start --background`) |
| `orbit run` | Run a wrapped persistent session (binds seat on start, auto-unbinds on exit) |

---

## Terminal Cockpit

| Command | Purpose |
|---|---|
| `orbit tui` | Launch the 4-tab Ratatui cockpit (`--theme terminal\|gray\|dark\|light`, `--ascii`, `--task <id>`, `--readonly`) |

---

## Seat Status, Hooks & Tuning Environment Variables

### `orbit hook report` & unified seat status

- `orbit hook report --harness <antigravity|pi|codex|claude-code|opencode> [--pid <pid>] [--event <name>] [--state working|blocked|idle|exited] [--detail <text>] [--cwd <dir>] [--handle <handle>]` reads an optional native JSON payload from stdin and updates the bound seat's volatile runtime snapshot under `.orbit/seat-status/<task_id>/<seat_key>.json` (`state`, `source`, `last_event`, `unacked`, `deferred`) without touching `state.md` / `board_revision`.
- Consumers (`orbit tui`, `orbit seats`, `orbit daemon status`) arbitrate per seat with strict precedence **`ACP > hook > probe`**. Verified `idle` is preserved; `stalled` (`stalled after compact`), `crashed`, and `unacked` wake warnings are surfaced directly.
- `orbit doctor` is read-only and reports per-harness hook health (`harness_hooks`: `installed` / `missing` / `unmanaged` / `invalid`) plus non-fatal `hook_warnings` (corrupt JSON configs, Codex `config.toml` `hooks = false` / pending `/hooks` trust).
- Hook adapters are installed non-destructively by `orbit install --global` / `orbit update` (opt out with `--no-hooks`, persisted as `enable_agent_hooks: false` in `~/.config/orbit/settings.json`) and removed cleanly by `orbit uninstall`.

### Tuning environment variables

| Variable | Default | Purpose |
|---|---|---|
| `ORBIT_WAKE_ACK_GRACE_SECS` | `20` | Unacknowledged-wake (`unacked`) grace window after delivery |
| `ORBIT_STALL_DEBOUNCE_SECS` | `20` | Idle time after compaction before `stalled after compact` |
| `ORBIT_TMUX_MIN_WIDTH` | `40` | Minimum `tmux` pane width before `pane_too_small` deferral |
| `ORBIT_TMUX_MIN_HEIGHT` | `8` | Minimum `tmux` pane height before `pane_too_small` deferral |
