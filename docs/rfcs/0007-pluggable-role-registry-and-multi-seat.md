# RFC 0007: Pluggable Role Registry, Multi-Seat Roster, `notify`, and Safe Retirement

- **Status:** Implemented (v1 Scope Landed in [PR #42](https://github.com/orbit-harness/orbit/pull/42) @ `7b8acc2`; v2 Items Deferred)
- **Tracking Issue:** [#28](https://github.com/orbit-harness/orbit/issues/28) (`[RFC] [W2 · Roles] Extensible Roles (Tracker), Multi-Seat Roster, Reviewer Rules & Worktrees`)
- **Base Release:** `v0.3.7-rc.2` (`fa7c497`; originally drafted against `v0.3.7-rc.1` `802ea5f`)
- **Created:** 2026-12-29 · **Implemented:** 2026-12-29 ([PR #42](https://github.com/orbit-harness/orbit/pull/42))
- **Related:** [RFC 0002](0002-orbit-v03-architecture-and-roadmap.md) (v0.3 Architecture) · [RFC 0004](0004-native-transport-protocol.md) (Native Transport & `termd`, [#20](https://github.com/orbit-harness/orbit/issues/20)) · [RFC 0005](0005-orbit-v04-optimization-roadmap.md) (v0.4+ Optimization Roadmap, Pillar 4, [#17](https://github.com/orbit-harness/orbit/issues/17)) · [RFC 0006](0006-crate-layout-refactor.md) (Crate Layout Refactor, [#37](https://github.com/orbit-harness/orbit/issues/37))

---

## 1. Summary

This RFC replaces Orbit's hardcoded 4-role allowlists (`planner`, `executor`, `reviewer`, `solo`) and 1-seat-per-role storage model with a deliberately slim, pluggable v1 role architecture built around **four concrete deliverables**:

1. **Single-file layered Role Registry (`ROLE.md`):** Built-in roles (`planner`, `executor`, `reviewer`, `tracker`, `solo`) embedded in `orbit-core`, extensible via drop-in YAML-frontmatter Markdown files (`ROLE.md`) or `orbit role` CLI across global, repo, and optional task-local layers — unifying project-specific reviewer rules (RFC 0005's `.orbit/reviewer.md`) into one mechanism.
2. **Multi-seat per role (`<role>` and `<role>:<slot>`):** Any registered role supports multiple concurrent seats (e.g. `executor:backend`, `executor:ui`, `reviewer:security`) keyed cleanly in `.orbit/sessions.json` and `TaskStateV5::seats`, paired with sticky `slice_id → owner (<seat_key>)` tracking so Planner can re-route follow-ups back to the warm seat that built a module.
3. **Explicit `handoff` vs. `notify`:** Separates ownership transfer (`orbit handoff --to <seat|role>`, updates `Next` and wakes target) from non-owning pings (`orbit notify --to <seat|role>`, wakes target without changing `Next`, coalesced per busy seat in `orbitd`).
4. **Safe seat and role retirement:** Retiring a seat cancels queued wakes for that seat, guards against active claims, refuses to strand `Next` pointing at the retired seat (never silently auto-reassigning), and records intentional `retired` events distinct from unexpected process crashes (`exited`). Retiring a role definition (`status: retired`) hides it from new bindings while keeping historical boards and `events.jsonl` 100% readable.

Deliberately **deferred to v2** (preserving clean additive seams): declarative `wake_on` event subscriptions, `kind`, `max_seats`, `can_handoff_to`, `source_access` schema enforcement, and autonomous `auto-spawn`.

> [!NOTE]
> **Implementation note ([PR #42](https://github.com/orbit-harness/orbit/pull/42), `7b8acc2`):** All four v1 deliverables shipped in `v0.3.7-rc.2` alongside dogfooding refinements: an auto-projected `## Team` table in `state.md` (omitted on 1-seat `solo`, deduplicated in `orbit tui` Board), non-revisioned per-seat `roster-seen/<seat>.json` delta snapshots (using collision-free `.` slot separators, read-only `orbit status`, locked `state.md` refresh on `ROLE.md` edits, and post-`Delivered` commit in `orbitd`), opt-in `orbit bind --notify`, `/bind-task` retirement support, `wake`-over-`notify` coalescing that preserves merged notices across `Deferred` retries and stale `wake`s, and the bilingual [Multi-Role Teams & Role Registry guide](../guides/multi-role.md). Remaining `#28` items (dedicated Reviewer verdict-card/adversarial E2E & trust-gated commands, plus Supplement S3 first-class worktree orchestration) stay tracked under `#28`.

---

## 2. Goals and Non-Goals

### 2.1 Goals

- Eliminate all hardcoded 4-role allowlists across `orbit-core`, `orbit-actions`, `orbitd`, `orbit-cli`, `orbit-tui`, templates/skills, and Python `orbit/tools/coord_lib/`.
- Ship `tracker` as a first-class built-in role alongside `planner`, `executor`, `reviewer`, and `solo`.
- Allow one task to combine multiple role types and multiple named seats of the same role without seat eviction or inbox collisions.
- Keep **zero always-on context regression**: `+0 words` in `AGENTS.md`, net reduction in `ORBIT.md`, byte-identical prompt-cache prefixes, and targeted on-demand loading of `ROLE.md` briefs only for the bound seat's own role.
- Maintain strict backward compatibility with existing v5 `state.json`, `sessions.json`, `events.jsonl`, `orbit bind --role <r>`, and zero-daemon Layer-0 operation.
- Enforce strict separation between **reusable Role Definitions (`ROLE.md`)**, **per-task Goals (`state.md` + `stages/`)**, and **per-seat Assignments (`slices[]` + `handoff`/`notify`)**.

### 2.2 Non-Goals (Deferred to v2)

- **Declarative `wake_on` pub-sub rules:** Deferred to avoid implicit wake storms and uncontrolled token burn (e.g., per-message wake amplification observed in Orca #67209). v1 uses explicit `handoff` and `notify` targeting only.
- **Role capability taxonomy (`kind`, `max_seats`, `can_handoff_to`, `source_access`):** Deferred from `ROLE.md` frontmatter in v1. Orbit cannot OS-sandbox an external coding agent's file edits; read-only contracts are stated honestly in `ROLE.md` body text. Accidental duplicate default seats are prevented via explicit `--slot` opt-in rather than numeric `max_seats` config.
- **Autonomous `auto-spawn`:** Orbit preserves RFC 0005 Invariant #2 (*"Humans own the roster; `orbitd` never autonomously spawns agent processes"*). Human-approved spawn (via Decision Card + headless ACP / `termd`) is a separate follow-up after this RFC lands.
- **Replacing Layer-0 Markdown SSOT or adding a database:** All state stays in existing JSON/JSONL/Markdown files under `.orbit/`.

---

## 3. Current State & Structural Bottlenecks (`v0.3.7-rc.1`, `802ea5f`)

A static audit of the post-PR #39 workspace reveals that Orbit's runtime is **already partially multi-seat-ready** (`orbitd` worker lanes and `orbit-tui` `Live` tab), while validation, storage keys, and board views remain locked to 4 fixed strings:

| Layer | Current Hardcoded Bottlenecks | Existing Multi-Seat Readiness |
|---|---|---|
| **`orbit-core`** | `VALID_ROLES = &["planner", "executor", "reviewer", "solo"]` (`common.rs:17`); `is_valid_session` prefix check (`common.rs:53-77`); `check_role_name` (`v5/schema.rs:765`); `check_bindable_role` (`v5/sessions.rs:177`); `TaskStateV5::seats: BTreeMap<String, RoleSeat>` keyed by `role` (`v5/schema.rs:419`); `bind_role` uniqueness on `(task_id, role)` (`v5/sessions.rs:299-349`); fixed header fields (`planner`, `owner`, `executors`, `reviewer`); `v5` leaves `TaskStatus.role_guidance` empty (`v5/schema.rs:612`). | `RoleSeat`, `EventKind::SeatUpdated`, `InboxMessage.target_seat`, `ClaimRecordV5`, and `slices[]` are already string-generic beneath the allowlists. |
| **`orbit-actions`** | `infer_role_from_next` hardcodes 4 roles (`lib.rs:163-174`); `wake_role` keys `task.seats` by bare `s.role` (`lib.rs:461`); no `--seat` / `--to` targeting; no non-owning `notify` action. | Pre-injection race guard already supersedes pending tickets matching `(task_id, role, target_seat)` in `effects.jsonl`. |
| **`orbitd`** | `pub const ROLE_LANES: [&str; 4] = ["planner", "executor", "reviewer", "solo"]` (`lanes.rs:28`); `infer_role_token` (`lanes.rs:212-222`). | `DaemonRuntime::active_lanes` **already keys workers by `(task_id, role, seat_key)`** (`lanes.rs:164`), coalesces older tickets per `(task_id, role, seat_key)`, and matches `session_id == target_seat` (`lanes.rs:656-672`). `WakeTransport` is role-agnostic. |
| **`orbit-cli`** | Interactive bind role picker hardcodes 4 options (`commands/interactive.rs:607-656`); `orbit watch` picks first seat matching `role` (`commands/watch.rs:27`); `unbind` takes `--role` instead of seat key. | Clap `--role` flags already accept `String`. |
| **`orbit-tui`** | `displayed_roster_roles()` (`app/mod.rs:222`), `layout.rs:565` (`.clamp(1, 4)`), Wake modal (`app/daemon.rs:278`), `adapter/live.rs` 4-role loops, Board roster (`views/board.rs:259`), role colors (`views/live.rs:1991`). | `Live` tab (`views/live.rs:124-138, 821-838`) **already models `Task → Role (xN) → Vec<LiveRoleEntry>`**; Unbind modal already iterates `Vec<SessionRecord>`. |
| **Python Layer-0 & Assets** | `SESSION` regex & `ROLES` tuple (`orbit/tools/coord_lib/errors.py:31-39`); `ORBIT.template.md` 68-word 4-role prose; `skills/{create-task,bind-task}/SKILL.md` 4-role lists. | `coord_lib` board/claim mechanics only need relaxed slug validation. |

---

## 4. Architecture: Separation of Concerns

To keep roles reusable across tasks, prevent prompt duplication, and make multi-executor workflows survive `/compact` and restarts, Orbit enforces a strict 3-way separation:

| Concept | Canonical Location | Responsibility | Loaded By |
|---|---|---|---|
| **Role Definition** | `ROLE.md` (`built-in` / global / repo / task-local) | **How** a role works (`id`, `description`, `status`, working guidelines). Never stores task goals. | Only seats bound to that role (on demand). |
| **Task Goal & Plan** | `.orbit/tasks/<task_id>/state.json` → `state.md` (`- Goal:`) + `stages/NN_*.md` | **What** the task achieves: goal, scope, stages, acceptance criteria, decisions, handoffs. | Every seat on the task at entry & wake. |
| **Seat Assignment** | `slices[]` (`slice_id`, `owner`, `write_scope`, `blocks`) + `handoff --msg` / `notify --msg` | **Which module/slice** a specific seat (`executor:backend`, `reviewer:security`) owns and acts on right now. | Planner (full table) and the targeted seat. |

### Sticky Vertical-Split Workflow Example

1. Planner registers vertical modules via existing `orbit slice upsert`:
   ```bash
   orbit slice upsert --task T --slice backend --owner executor:backend --write-scope "crates/orbit-core/**"
   orbit slice upsert --task T --slice ui      --owner executor:ui      --write-scope "crates/orbit-tui/**"
   ```
2. Planner dispatches parallel work using `orbit notify` (keeping `Next` ownership) or sequential work using `orbit handoff` (transferring `Next`).
3. `state.md` and `orbit slice list` retain the `slice_id → owner (<seat_key>) + write_scope` mapping (including completed slices in the current stage). When a reviewer later reports an issue in `crates/orbit-core/`, Planner looks up `state.md`, sees `backend` was built by `executor:backend` (`[live]`), and routes the fix directly back to that warm session via `orbit notify --to executor:backend` or `orbit handoff --to executor:backend`.

---

## 5. Role Registry & `ROLE.md` Specification

### 5.1 Single-File Format (`ROLE.md`)

Modeled on Orbit's `skills/<name>/SKILL.md`, Claude Code sub-agents, OpenCode agents, and Alma's `fileSubagents.ts`, each custom or overridden role is a single Markdown file with strictly validated YAML frontmatter:

```markdown
---
id: reviewer
description: Audit diffs and raw test outputs; return PASS/WARN/BLOCK
status: active
---
Inspect actual diffs and raw command outputs against acceptance criteria.
Do not edit source code. Report PASS | WARN | BLOCK with file:line evidence.
```

#### Frontmatter Rules (v1)

| Field | Required | Format / Constraints | Default |
|---|---|---|---|
| `id` | **Yes** | Lowercase slug `^[a-z][a-z0-9_]{0,31}$`; MUST match parent directory name `<id>/ROLE.md`. Reserved IDs rejected: `human`, `user`, `all`, `system`. | — |
| `description` | **Yes** | Single-line non-empty string, ≤ 120 chars. Displayed in pickers and `orbit role list`. | — |
| `status` | No | `"active"` or `"retired"`. | `"active"` |

- **Strict validation (`deny_unknown_fields`):** Any unrecognized frontmatter key (e.g., typo `desc:` or unsupported v2 key) MUST fail validation loudly with a clear diagnostic rather than silently ignoring the field.
- **Body:** Arbitrary Markdown concise role brief (recommended ≤ 150 words; `orbit doctor` warns on oversized briefs). Read **only** when a seat of that role binds or requests its brief — catalog scans parse frontmatter only.

### 5.2 Four-Layer Precedence

Mirrors `crates/orbit-core/src/v5/acp_catalog.rs` (`harnesses.json` layering). Highest layer wins on matching `id`:

1. **Task-local (optional, single task only):** `<root>/.orbit/tasks/<task_id>/roles/<id>/ROLE.md`
2. **Repo (all tasks in repo, git-trackable):** `<root>/.orbit/roles/<id>/ROLE.md`
3. **Global (user-wide across repos):** `~/.config/orbit/roles/<id>/ROLE.md`
4. **Built-in defaults (embedded in `orbit-core`):** `planner`, `executor`, `reviewer`, `tracker`, `solo`

> **Unification with RFC 0005 `.orbit/reviewer.md`:** Repo-specific reviewer rules live canonically in `.orbit/roles/reviewer/ROLE.md` (overriding built-in `reviewer`). If a legacy `.orbit/reviewer.md` exists without `.orbit/roles/reviewer/ROLE.md`, the loader may optionally emit a migration hint or read it as a fallback brief so repos have one role-extension mechanism.

### 5.3 Built-in Standard Roles

| `id` | Default `description` | Default Brief Summary |
|---|---|---|
| `planner` | Own scope, plans, core code, and acceptance verification | Split parallel work into slices with explicit owners; independently verify diffs and raw test outputs before accepting. |
| `executor` | Execute bounded delegated slices, checks, and raw evidence | Work within assigned slice/write scope; do not weaken acceptance checks; report raw outputs back to planner. |
| `reviewer` | Independent read-only audit of diffs and evidence | Do not edit source code; inspect actual diffs, tests, and negative cases; output `PASS \| WARN \| BLOCK` with `file:line` evidence. |
| `tracker` | Monitor issues, PRs, CI checks, stale claims, and run logs | Do not edit source code; post concise status updates or Decision Cards when external state changes. |
| `solo` | Single-session end-to-end task ownership | Own planning, implementation, verification, and board updates end-to-end; escalate human gates explicitly. |

### 5.4 CLI Entrypoints

Users may drop `ROLE.md` files directly on disk **or** manage them via CLI (which reads/writes valid `ROLE.md` files):

```bash
orbit role list [--task <id>] [--all] [--format text|json|compact]
orbit role show <role_id> [--task <id>] [--format text|json]
orbit role register <role_id> --desc "<1-line>" [--brief "<text>" | --brief-file <path>] [--scope global|repo|task] [--task <id>]
orbit role retire <role_id> [--scope global|repo|task] [--task <id>]
orbit role restore <role_id> [--scope global|repo|task] [--task <id>]
```

- **Trust boundary:** `ROLE.md` files in repo or task-local directories are strictly passive Markdown data (zero shell hooks, zero transport binary paths). `always_on` wakes remain governed by `~/.config/orbit/trust.json` and `max_hops`.

---

## 6. Multi-Seat Addressing (`SeatKey`) & Storage Compatibility

### 6.1 `SeatKey` and Session ID Grammar

A seat is uniquely addressed within a task by its **`SeatKey`**:

- **Default slot (singleton / primary):** `<role>` (e.g. `planner`, `executor`, `tracker`)
- **Named slot (multi-seat):** `<role>:<slot>` (e.g. `executor:backend`, `executor:ui`, `reviewer:security`), where `<slot>` matches `^[a-z0-9][a-z0-9_-]{0,23}$`.

Session IDs generalize from the hardcoded 4-role regex to:

```text
^(?:[a-z][a-z0-9_]{0,31}(?::[a-z0-9][a-z0-9_-]{0,23})?/)?[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}$
```

Examples: `planner/agy-rex`, `executor:backend/pi-rex`, `reviewer:security/claude`, `tracker/codex`.

### 6.2 Anti-Hijack Without `max_seats`

- `orbit bind --task T --role planner` binds default `seat_key = "planner"`. If `"planner"` is already bound, Orbit preserves its existing anti-hijack guard (exit `3`, `seat_already_bound`, requiring `--replace` or explicit `--slot <name>`).
- `orbit bind --task T --role executor --slot backend` binds `seat_key = "executor:backend"` without disturbing `executor` or `executor:ui`.
- In `solo` mode, binding a second `solo` slot is rejected (`exit 2`) to preserve single-owner semantics.

### 6.3 Backward-Compatible Storage (`v5.1` Additive)

- **`.orbit/sessions.json` (`SessionRecord`):**
  - Add optional `seat_key: String` (defaulting on deserialize to `role` when absent in legacy v5 files).
  - Uniqueness & sort key change from `(task_id, role)` to `(task_id, seat_key)`.
- **`TaskStateV5::seats` (`BTreeMap<String, RoleSeat>`):**
  - Map keys become `seat_key` (legacy entries keyed by bare `"planner"` / `"executor"` are already valid default-slot `seat_key`s — zero migration required).
  - `RoleSeat` keeps `role: String` (base role ID) and adds optional `slot: Option<String>` / `seat_key: String` (serde default derived from key).
  - Legacy header fields (`planner`, `owner`, `executors`, `reviewer`) continue to be mirrored for built-in roles during the transition window so older v5 readers do not break.
- **Role Inboxes (`.orbit/inbox/<role>.jsonl`):**
  - Keep one append-only JSONL file per base `role` slug (validated by `^[a-z][a-z0-9_]{0,31}$` instead of 4-role allowlist).
  - `InboxMessage.target_seat` stores the exact `seat_key` (or `session_id`), preserving `orbitd`'s existing `(task_id, role, seat_key)` lane isolation.
- **`orbitd/src/lanes.rs`:**
  - Delete `pub const ROLE_LANES: [&str; 4]`.
  - Dynamically enumerate `.orbit/inbox/*.jsonl` matching valid role slugs on each tick (skipping malformed filenames).
- **Sticky `slices[]` projection:**
  - `state.md` projects the task's `slices[]` table (`Slice | Owner | State | Write Scope`) retaining completed slices of the active stage so Planner always sees which `<seat_key>` built which module.

---

## 7. Explicit `handoff` vs. `notify` Protocol

Inspired by Orca's separation of messaging from ownership transfer, Orbit formalizes two distinct explicit primitives:

| Property | `orbit handoff` | `orbit notify` |
|---|---|---|
| **Intent** | Transfer task turn / ownership | Ping a seat for parallel work, audit, or tracking |
| **Target flag** | `--to <seat_key\|role>` *(or inferred from `--next`)* | `--to <seat_key\|role>` *(required)* |
| **Mutates `Next` / `State`?** | **Yes** | **No** (`Next`, `State`, `Stage` untouched) |
| **Event recorded** | `EventKind::Handoff` | `EventKind::Notify` *(additive variant)* |
| **Inbox message kind** | `kind: "wake"` | `kind: "notify"` |
| **Policy & trust gates** | `always_on`, `trust.json`, `hop_count < max_hops`, seat `Live`, `!confirm_wake` | Same (`always_on`, `trust.json`, `hop_count < max_hops`, seat `Live`, `!confirm_wake`) |
| **Target resolution** | Exact `seat_key`, or base `role` if unambiguous (1 live seat bound for that role); ambiguous base `role` with ≥2 live seats fails closed with a `HumanGateCard` (`role_ambiguous`) listing available `<role>:<slot>` keys (`orbit wake`/`watch` CLI return exit `2`). | Same unambiguous resolution rule (`HumanGateCard` `role_ambiguous` when ≥2 live seats). |

### 7.1 Coalescing Busy `notify` Pings (Preventing Orca #67209)

When a target seat is busy (`Deferred` / mid-turn) and receives multiple `notify` messages before going idle:

- `orbitd`'s existing per-seat `(task_id, role, seat_key)` lane supersedes older pending `notify` tickets while preserving the latest message reference (and count, e.g., `3 pending notices`) in one single coalesced wake delivery.
- The wake prompt remains **1 line** (`≤ 240` chars), telling the seat to read `.orbit/tasks/<task_id>/state.md` (and `orbit status --task <task_id>` / recent notices).
- A single `notify` to an unbound target opens a Decision Card (`seat_unbound`), matching `handoff` behavior.

---

## 8. Safe Retirement Lifecycle

### 8.1 Seat Retirement (`orbit unbind` / `orbit seat retire`)

```bash
orbit unbind --task <task_id> --seat <seat_key> [--next "<new next>"] [--release-claims] [--force]
# Alias: orbit seat retire --task <task_id> --seat <seat_key> ...
```

Atomic retirement sequence under dual locks (`.orbit/sessions.json` + task `state.json`):

1. **Stale-`Next` guard (never auto-reassign):** Parse the leading actor/seat token of `state.next`. If `state.next` still points to the retiring `seat_key` (or its `session_id`, or its base `role` when it is the last live seat of that role):
   - If `--next "<new next>"` is provided: update `state.next` atomically.
   - Else if `--force` is provided: reset `state.next` to `"human — reassign after <seat_key> retired"`.
   - Else: **refuse with exit `3` (`seat_owns_next`)**, instructing the caller to change `Next` first.
2. **Active-claim guard:** If the retiring seat's `session_id` holds active claims in `claims.json`:
   - Release them if `--release-claims` or `--force` is passed; otherwise **refuse with exit `3` (`seat_holds_claims`)**.
3. **Cancel queued wakes:** Mark all pending non-terminal wake/notify tickets for `(task_id, role, seat_key)` in `.orbit/daemon/effects.jsonl` as `superseded` with reason `"seat_retired"`.
4. **Remove active binding & log intent:** Remove `(task_id, seat_key)` from `sessions.json` and `TaskStateV5::seats`, and append `EventKind::SeatUpdated { action: "retired", role, seat_key, session_id, transport }` to `events.jsonl`.
5. **No phantom crash alerts:** Because the seat is cleanly removed with `action: "retired"`, `orbitd` does **not** treat its subsequent process exit as a crash (`exited`) and does not open a spurious dead-seat Decision Card.

### 8.2 Role-Definition Retirement (`orbit role retire <id>`)

- Writes/updates `status: retired` in the target layer's `ROLE.md` (for a built-in role, writes a minimal override `ROLE.md` in the chosen scope with `status: retired`).
- **Effects:**
  - Hidden from interactive pickers and default `orbit role list` (shown in `orbit role list --all`).
  - Rejected by `orbit bind` (`exit 2`, `role_retired`).
  - **100% non-breaking for history:** existing bound seats can still be unbound/retired, and historical `state.json`, `events.jsonl`, `records.md`, and closed tasks remain valid and readable.
  - Reversible at any time via `orbit role restore <id>`.

---

## 9. Context-Footprint & Prompt-Cache Stability Contract

All CI word-count and prefix-stability checks (`tests/test_assets.py`, RFC 0005 Pillar 2) remain strictly enforced:

| Surface | Policy | Net Token Impact |
|---|---|---|
| **Always-on router (`AGENTS.md`, `.claude/rules/orbit.md`)** | Unchanged — zero role lists, zero `ROLE.md` excerpts, zero dynamic state. | **+0 words** (byte-identical prompt-cache prefix) |
| **Project entry index (`ORBIT.md` / `ORBIT.template.md`)** | Replace 68-word 4-role prose with a 2-line static pointer (`orbit role list`; built-in defaults `planner`, `executor`, `reviewer`, `tracker`, `solo`). | **~-40 words** (net reduction) |
| **Hot `state.md` (read on entry/wake)** | Keeps `- Goal:` + projects active bound seats/roles compactly (e.g., `- Roles: planner (planner/agy-rex), executor:backend (executor:backend/pi-rex), reviewer:security (reviewer:security/claude)`). Never dumps `ROLE.md` bodies or inactive registry entries. | **≈0 net tokens** vs. today |
| **Role self-brief (Progressive disclosure)** | Loaded **only** for the bound seat's own role: printed once on `orbit bind`, populated in `orbit status --task <id> --role <r>` (`TaskStatus.role_guidance`), and fetchable after `/compact` via `orbit role show <id>`. Zero cross-role leakage. | **0 cross-role tokens** |
| **Wake / Notify prompt (`wake_prompt.txt`)** | Stays **1 single line** (`≤ 240` chars): `[Orbit wake|notify task=<id> seat=<seat_key> from=<actor>] Read .orbit/tasks/<id>/state.md; run orbit role show <role> if needed.` | **0 extra tokens** on repeat wakes |

---

## 10. Phased Implementation Plan

Aligned with [RFC 0006](0006-crate-layout-refactor.md)'s crate boundaries (zero new crates):

| Phase / PR | Crate(s) | Key Changes |
|---|---|---|
| **PR 1: Core Role Registry & Multi-Seat Schema** | `orbit-core` | Add `v5/roles.rs` (`RoleSpec`, `RoleStatus`, `SeatKey`, 5 built-ins, strict YAML frontmatter parser, 4-layer loader). Replace `VALID_ROLES` / `check_bindable_role` / `check_role_name` / `is_valid_session`. Key `sessions.json` and `TaskStateV5::seats` by `seat_key` (additive backward-compatible serde). Wire `TaskStatus.role_guidance`. Compact dynamic `Roles:` + sticky `Slices` projection in `projector.rs`. |
| **PR 2: `notify`, Safe Retirement & Dynamic Daemon Lanes** | `orbit-actions`, `orbitd` | Add `register_role`, `retire_role`, `restore_role`, `notify_seat` (`EventKind::Notify`, `kind: "notify"`). Add `--slot` / `--seat` / `--to` targeting and unambiguous role resolution. Implement seat retirement guards (`seat_owns_next`, `seat_holds_claims`, cancel queued wakes in `effects.jsonl`, `action: "retired"`). In `orbitd/src/lanes.rs`, delete `ROLE_LANES`, scan `.orbit/inbox/*.jsonl` dynamically, and coalesce stacked `notify` tickets per `(task_id, role, seat_key)`. |
| **PR 3: CLI, TUI, Skills & Context Hygiene** | `orbit-cli`, `orbit-tui`, `orbit/templates`, `skills/`, `tests/` | Add `orbit role {list,show,register,retire,restore}`, `orbit notify`, `orbit seat retire` (alias), `--slot` / `--seat` / `--to` flags. Update `orbit-tui` Board roster, Wake modal, `adapter/live.rs`, and `layout.rs` (remove `.clamp(1, 4)`). Slim `ORBIT.template.md`; update `/create-task` and `/bind-task` skills. Add CI context-budget & prefix-stability assertions. |
| **PR 4: Python Layer-0 Parity** | `orbit/tools/coord_lib/` | Relax `SESSION` regex and `ROLES` allowlist to accept dynamic role slugs and `<role>:<slot>` seat keys; update Python unit tests. |

---

## 11. Acceptance & Negative Test Matrix

Every PR must pass:
- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tests`
- `orbit doctor`

Required behavioral & negative test cases:

1. **Frontmatter strictness:** Unknown frontmatter key in `ROLE.md` fails with actionable error; directory name mismatching `id` fails; reserved IDs (`human`, `user`, `all`, `system`) rejected.
2. **4-layer precedence:** Task-local overrides repo overrides global overrides built-in; repo `.orbit/roles/reviewer/ROLE.md` customizes built-in `reviewer` without code changes.
3. **Legacy compatibility:** Existing v5 `state.json` and `sessions.json` (without `seat_key`) deserialize cleanly and interoperate with newly bound `<role>:<slot>` seats.
4. **Multi-seat & anti-hijack:** Binding `executor:backend` and `executor:ui` succeeds concurrently; bare `orbit bind --role planner` still rejects hijack without `--replace` or `--slot`; binding a 2nd `solo` slot fails.
5. **Ambiguous targeting:** `handoff --to executor` / `notify --to executor` when 2 live executor seats are bound fails cleanly (exit `2`) listing available seats; targeting `executor:backend` succeeds and isolates its inbox lane.
6. **`notify` invariants:** `notify` never mutates `state.next` or `state.state`; stacked `notify` pings to a busy seat coalesce into one wake when idle; `notify` still respects `trust.json` and `hop_count`.
7. **Retirement safety:** Retiring a seat pointed to by `Next` fails (`seat_owns_next`) unless `--next` or `--force` is given; retiring a seat holding claims fails (`seat_holds_claims`) unless released/`--force`; queued wakes for the retired seat are marked `superseded`; retiring a role definition blocks new bindings while keeping old tasks readable.
8. **Context budgets:** `AGENTS.md` word count unchanged (`+0`); `ORBIT.md` within budget; `state.md` excludes `ROLE.md` bodies; `orbit status --task T --role reviewer` returns only `reviewer`'s brief in `role_guidance`.

---

## 12. Deferred v2 Extension Seams

All cut features remain cleanly additive without breaking v1 `ROLE.md` files or v5.1 storage:

- **Optional `ROLE.md` frontmatter keys (v2):** `kind`, `max_seats`, `can_handoff_to`, `source_access`, and opt-in `wake_on` rules (once empirical usage demonstrates need and per-event fan-out budgets are designed).
- **Human-approved spawn (`orbit seat request`):** Planner emits a HITL Decision Card → human approves with one keypress in `orbit tui` → `orbitd` spawns a headless ACP session (using `settings.json` `acp_profiles`) or `termd` pane (RFC 0004) and atomically binds its `seat_key`.
- **Opt-in harness hooks:** Trust-gated PreToolUse read-only guardrails (Alma `lead-gate.sh` pattern) for harnesses supporting tool hooks.
