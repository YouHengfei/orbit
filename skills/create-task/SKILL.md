---
name: create-task
description: "Usage: /create-task [goal or task_id] [solo|cowork] — Guided flow to create an Orbit task, set wake mode, and optionally bind this session. Accepts zero arguments or natural language."
disable-model-invocation: true
---

# Create task

Run only when invoked. Bare `/create-task` or `/create-task <goal>` is **recommended**. Batch choices into **one picker call** (`ask_question`/`AskUserQuestion`) or **one numbered message** (`1 1 1 1`/`defaults`) in text-only chat (Pi/Codex). Put `(Recommended)` first, accept **zero arguments**, partial args, or **natural language** (EN/ZH), skip answered steps, and match user language (`settings.json`/prompt).

## Pre-flight (1 turn)

1. Run **one** command: `orbit status --format text && orbit seats --format text && orbit trust check --root . && echo "HERDR=${HERDR_PANE_ID:-} REX=${REX_BLOCK:-} TMUX=${TMUX_PANE:-}"` (fallback: `coord.py status --format text`), reading `~/.config/orbit/settings.json` in parallel (never parse `trust.json` directly). If uninitialized, confirm `orbit init` first.
2. Check if **already bound** via `$HERDR_PANE_ID`, `$REX_BLOCK`, `$TMUX_PANE`, or Session ID (no PID trees). If bound, confirm unbinding first.
3. If another active task occupies the checkout, offer `--worktree <path>` and `--write-scope`.

## Guided flow (skip answered steps)

1. **Goal & name** *(skip if given)*: Ask goal + optional `snake_case` `task_id` (<=64 chars; auto-derive if omitted).
2. **Batch remaining choices (one picker call / one numbered message):**
   - **Mode:** `cowork (Recommended)` — Planner + Executor (+ Reviewer); `solo` — single session.
   - **Wake** *(skip in `solo`)*: `always_on (Recommended)` — Auto-wake via `orbitd` (asks `orbit trust add` only if `orbit trust check` returned `false`); `manual` — Human triggers roles.
   - **Bind role** *(defaults to `solo` in `solo`)*: `planner (Recommended)` — Scope/plans/core; `executor` — Slices/tests; `reviewer` — Audit; `Skip binding` — Board only.
   - **Transport** *(order & `(Recommended)` via `settings.json` `transport.default`/`fallback_order`, else `herdr_pane`>`rex_block`>`tmux_pane`>`acp`>`external_card`)*:
     - List enabled terminal backends (`herdr_pane`, `rex_block`, `tmux_pane`) even if sandbox hides env — Live wake.
     - `acp` *(ACP-capable)* — Headless wake + `orbit tui` Live.
     - `external_card` — Manual focus; no daemon.

## Execute (1 step)

Run `orbit init-task --task <task_id> --goal "<goal>" --by <planner|solo> --mode <cowork|solo>` (defaults to `always_on`; pass `--execution manual`, `--worktree <path>`, or `--write-scope`). Only if `orbit trust check` returned `false` and `always_on` was chosen, confirm and run `orbit trust add --root .` (`orbit mode` edits existing tasks). `orbit init-task` creates the board only; if binding (after confirmed `orbit unbind`), run `orbit bind` (no `--help`/multiplexer probes; `herdr_pane`/`rex_block`/`tmux_pane` auto-fill from env, else ask `--handle`; pass `--acp-session <id>`, `--transport acp --latest`, or `external_card`), retry `--replace` outside sandbox if `unverifiable`, verify exit 0 + `orbit seats --format text`, and report bind errors clearly instead of claiming bound. Report `.orbit/tasks/<task_id>/state.md`, mode, seat status, and `orbit tui` tip.
