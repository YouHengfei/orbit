# Multi-Role Teams & Role Registry

Orbit supports **pluggable custom roles**, **multiple concurrent seats per role** (for example `executor:backend`, `executor:ui`, `reviewer:security`), **explicit `handoff` vs. `notify` routing**, **zero-waste team awareness (`## Team`)**, and **safe seat/role retirement** — without bloating your always-on `AGENTS.md` prompt.

---

## Core separation: Role vs. Goal vs. Assignment

To keep roles reusable across tasks and keep context tiny across `/compact` and restarts, Orbit separates three concerns:

| Layer | Where it lives | What it defines |
|---|---|---|
| **Role definition** | 4-layer `ROLE.md` registry | Reusable specialty and "use when" trigger (`planner`, `executor`, `reviewer`, `tracker`, `solo`, or custom) |
| **Task goal & live team** | `.orbit/tasks/<id>/state.md` + `stages/` | What this task is building, plus the auto-projected **`## Team`** table of seats currently bound to *this* task |
| **Seat assignment** | `## Slices` (`Owner` + `Scope`) + `handoff` / `notify` | Which specific seat (`executor:backend`, `reviewer:security`) owns which module and acts next |

---

## 1. Built-in roles & the 4-layer `ROLE.md` registry

Orbit ships **5 built-in roles** out of the box:

| Role | Default "Use when" description |
|---|---|
| `planner` | Scope, design, plans, core code, task splits, or final acceptance |
| `executor` | Bounded implementation slices, test runs, benchmarks, or raw evidence |
| `reviewer` | Independent read-only audit of diffs, tests, security, or edge cases |
| `tracker` | Monitoring issues, PRs, CI runs, stale claims, or run logs |
| `solo` | Single-session end-to-end ownership of planning, code, and checks |

### Layered precedence (highest wins on matching `id`)

1. **Task-local:** `.orbit/tasks/<task_id>/roles/<id>/ROLE.md`
2. **Repo:** `.orbit/roles/<id>/ROLE.md` *(legacy `.orbit/reviewer.md` automatically falls back into `reviewer` when `.orbit/roles/reviewer/ROLE.md` is absent)*
3. **Global:** `~/.config/orbit/roles/<id>/ROLE.md`
4. **Built-in:** embedded in `orbit`

### Single-file `ROLE.md` format

Every custom role or override is a single Markdown file with strict YAML frontmatter (unknown keys fail loudly):

```markdown
---
id: security_reviewer
description: Auth, permissions, token handling, or security-sensitive diffs
status: active
---
Do not edit source code. Inspect authentication boundaries, symlink/path guards,
secret handling, and negative tests. Return PASS | WARN | BLOCK with file:line evidence.
```

!!! tip "Write `description` as a \"Use when\" trigger"
    `description` (1 line, `≤ 120` chars) is projected directly into `## Team` inside `state.md`. Write when peers should route work to this role (for example *"Auth, permissions, and token handling diffs"*) rather than a generic title.

### Managing roles via CLI

```bash
# List active roles (add --all to include retired roles; --format text|json|compact)
orbit role list --format text

# Inspect a role's resolved description, brief, and source layer
orbit role show security_reviewer --format text

# Register or update a role (--scope global|repo|task; --task required for task scope)
orbit role register security_reviewer \
  --desc "Auth, permissions, token handling, or security-sensitive diffs" \
  --brief "Do not edit source code. Audit auth boundaries and return PASS|WARN|BLOCK." \
  --scope repo

# Soft-retire (blocks new bindings while keeping history readable) and restore later
orbit role retire security_reviewer --scope repo
orbit role restore security_reviewer --scope repo
```

---

## 2. Multi-seat per role (`<role>:<slot>`) & vertical module ownership

Any registered role in `cowork` mode can hold **multiple concurrent seats** by adding `--slot <name>` (creating seat key `<role>:<slot>`):

```bash
# Bind two parallel executors and a security-focused reviewer
orbit bind --task auth_v2 --role executor --slot backend --session executor:backend/pi-1 \
  --harness pi --transport rex_block
orbit bind --task auth_v2 --role executor --slot ui --session executor:ui/pi-2 \
  --harness pi --transport rex_block
orbit bind --task auth_v2 --role reviewer --slot security --session reviewer:security/c1 \
  --harness claude-code --transport rex_block
```

*(You can also bind slotted or custom roles directly from `/bind-task` or `/create-task`.)*

Pair multi-seat executors with **sticky slice ownership** so Planner can route follow-up fixes back to the warm seat that built that module:

```bash
orbit slice upsert --task auth_v2 --slice api \
  --title "Token refresh endpoints" \
  --owner executor:backend --write-scope "crates/api/**" --by planner/p1

orbit slice upsert --task auth_v2 --slice web \
  --title "Login form & error states" \
  --owner executor:ui --write-scope "web/src/auth/**" --by planner/p1
```

---

## 3. Explicit routing: `orbit handoff --to` vs. `orbit notify --to`

Orbit separates **ownership transfer** from **parallel pings** — both use explicit routing (no autonomous event-subscription storms); `handoff` can infer the target from `--next` (optional `--to`), while `notify` always requires `--to`:

| Primitive | Mutates `State` / `Next`? | When to use |
|---|---|---|
| **`orbit handoff --to <seat>`** | **Yes** (`--to` sets `Next` when `--next` is omitted; when both `--to X` and `--next Y` are passed, `Next` stores `Y` while wake routes explicitly to `X`) | Transfer the active turn to `executor:backend`, `reviewer:security`, or back to `planner` |
| **`orbit notify --to <seat>`** | **No** (`Next`, `State`, `Stage` stay untouched; logged in `## Notices`) | Ping a peer for parallel review, tracking, or advisory work while you keep ownership |

```bash
# Transfer ownership to a specific slot
orbit handoff --task auth_v2 --by planner/p1 --state ready --to executor:backend \
  --msg "Implement token refresh slice and run cargo test -p api"

# Ping a reviewer in parallel without changing Next
orbit notify --task auth_v2 --by planner/p1 --to reviewer:security \
  --msg "Please audit crates/api/src/jwt.rs diff"
```

### Coalescing & safety rules

- **Unambiguous bare roles:** If only **1 live seat** exists for a role (for example `executor:ui` is live and `executor:backend` exited), targeting bare `executor` resolves to `executor:ui`. If **≥ 2 live seats** exist, `handoff`/`notify` fail closed with a `role_ambiguous` Decision Card (and `orbit wake`/`orbit watch` exit `2` listing available `<role>:<slot>` keys).
- **`wake` beats `notify` on coalescing:** If a seat is busy and receives both a pending `wake` (handoff) and a later `notify`, `orbitd` delivers the `wake` as primary and appends the latest notice summary so handoffs are never downgraded.
- **No self-notify:** `orbit notify` rejects self-pings before writing an event while allowing sibling-slot notifications (`executor:backend` → `executor:ui`).

---

## 4. Zero-waste team awareness (`## Team` & `roster-seen/`)

When a specialist binds mid-task, Orbit keeps Planner and peers aware **without** burning unsolicited wake turns:

1. **Auto-projected `## Team` table in `state.md`:** Lists only seats currently bound to this task with each role's 1-line `Use when` description (omitted on 1-seat `solo` tasks; deduplicated in `orbit tui` Board view where the native Role Seat Roster strip already renders above):
   ```markdown
   ## Team
   | Seat | Use when |
   |---|---|
   | executor:backend | Bounded implementation slices, test runs, benchmarks, or raw evidence |
   | planner | Scope, design, plans, core code, task splits, or final acceptance |
   | reviewer:security | Auth, permissions, token handling, or security-sensitive diffs |
   ```
2. **Per-seat `roster-seen/<seat>.json` snapshots (non-revisioned, dot slot separator e.g. `roster-seen/executor.ui.json`):** Tracks which peer seats and `ROLE.md` descriptions each seat last saw (ignoring liveness/PID/model noise).
   - When `orbitd` delivers the seat's next wake/notify, it appends a compact suffix (`| Team: +reviewer:security (see ## Team)`) within the 240-char prompt limit and commits the snapshot **only after `EffectStatus::Delivered`**.
   - On `handoff` and `notify`, Orbit prints a 1-line `Team changed: ...` notice (and optional `team_delta` in JSON); `slice upsert` includes `team_delta` in its JSON output; all commit the snapshot.
   - Read-only `orbit status --task <id> --role <r>` reports `Team note: ...` **without** modifying disk or acquiring write locks.
3. **Opt-in immediate ping:** `orbit bind` stays silent by default (zero wasted turns while setting up panes). Pass **`--notify`** on `orbit bind` (or answer `y` in the interactive bare `orbit bind` wizard) to ping a live `planner` immediately.

---

## 5. Safe seat & role retirement

Retire finished seats cleanly with **`orbit seat retire`** (or **`orbit unbind --seat`**):

```bash
# Refuses with exit 3 if Next still points to this seat or it holds active claims
orbit seat retire --task auth_v2 --seat reviewer:security --by planner/p1

# Hand Next off atomically and release claims in one step
orbit seat retire --task auth_v2 --seat executor:backend --by planner/p1 \
  --next "planner/p1 — audit final diff" --release-claims
```

Retirement atomically:
1. Refuses stale `Next` (`seat_owns_next`, exit `3`) unless `--next` or `--force` is given (never auto-reassigns to a random peer; `--force` hands `Next` to `human`).
2. Refuses active resource claims (`seat_holds_claims`, exit `3`) unless `--release-claims` or `--force` is given.
3. Cancels queued non-forced `wake`/`notify` tickets for that seat as `superseded` (`seat_retired`).
4. Removes the seat from `.orbit/sessions.json`, updates `state.md`, deletes its `roster-seen/` snapshot, and logs `SeatUpdated { action: "retired" }`.

Inside any coding-agent chat, you can also run **`/bind-task`** on an already-bound pane and pick **`Retire / leave task`** (or run `/bind-task retire`).
