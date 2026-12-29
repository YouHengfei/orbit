# RFC 0005: Orbit v0.4+ Optimization Roadmap (`TUI → ADE → Mobile`)

- **Status:** Proposed — Living Master Optimization Roadmap (extends [RFC 0002](0002-orbit-v03-architecture-and-roadmap.md) for post-`v0.3.4` evolution)
- **Tracking Umbrella Issue:** [#17](https://github.com/orbit-harness/orbit/issues/17) (`[Roadmap] [W0 · Umbrella] Orbit Optimization Roadmap: TUI → ADE → Mobile (RFC 0005)`)
- **Base Release:** `v0.3.4` (`4bff102`, CI & Docs green)
- **Created:** `2026-12-27`
- **Related:** [RFC 0002](0002-orbit-v03-architecture-and-roadmap.md) (v0.3 Unified Architecture) · [RFC 0003](0003-orbit-app-gpui-document-review.md) (`Orbit-ADE` & Multi-Client Architecture, [#19](https://github.com/orbit-harness/orbit/issues/19)) · [RFC 0004](0004-native-transport-protocol.md) (Native Transport & `termd`, [#20](https://github.com/orbit-harness/orbit/issues/20)) · [Public Roadmap](../roadmap.md) · [RFC 0006](0006-crate-layout-refactor.md) (Crate Layout and Code Structure Refactor, [#37](https://github.com/orbit-harness/orbit/issues/37)) · [RFC 0007](0007-pluggable-role-registry-and-multi-seat.md) (Pluggable Role Registry, Multi-Seat Roster, `notify`, and Safe Retirement, [#28](https://github.com/orbit-harness/orbit/issues/28), landed in [PR #42](https://github.com/orbit-harness/orbit/pull/42)). RFC 0006 updates file locations (`terminal_common.rs`, catalog-driven harness IDs); RFC 0007 replaces the hardcoded 4-role / 1-seat ceiling and `.orbit/settings.json` role sketch below with the 4-layer `ROLE.md` registry, `<role>:<slot>` multi-seat roster, built-in `Tracker`, `.orbit/reviewer.md` fallback, `## Team`/`roster-seen/`, and safe retirement.

> [!IMPORTANT]
> **Locked Strategic Priority: `TUI (+ TUI-Related Ecosystem) → Orbit-ADE → Orbit-Mobile`**
>
> Orbit `v0.3.4` proved the local-first shared board, `always-on` wake daemon (`orbitd`), live terminal transports (`rex_block`, `herdr_pane`, `tmux_pane`), pure-Rust `orbit-protocol` + `orbit-actions`, and 4-tab `orbit tui`.
>
> Rather than jumping straight to heavy desktop or mobile UI, this roadmap prioritizes **making `orbit-tui` and its live multi-agent/terminal ecosystem extraordinary first** (Waves 1–2), then building **`Orbit-ADE`** on top of battle-tested `termd` + `orbitd` + `orbit-actions` (Wave 3), and **`orbit-mobile`** last (Wave 4).

---

## 1. Empirical `v0.3.4` Baseline Audit (Why These Priorities)

A full static and empirical audit of `main@4bff102` identified six concrete structural bottlenecks that govern our next milestones:

| Area | Verified `v0.3.4` Measurement | Concrete Bottleneck |
|---|---|---|
| **Agent Registry & Testing** | `14` agents in `orbit/adapters/harnesses.json` (`4` installable + `10` ACP-only); `196` Rust + `145` Python tests | Adding a 5th installable harness requires editing **6 hardcoded Rust/test spots** (`bundle.rs:49`, `install.rs`, `tmux.rs:77-96`, `v5_adapter.rs`, `wizard.rs`, `test_assets.py`). **Updated by [RFC 0006](0006-crate-layout-refactor.md):** those `v0.3.4` paths are historical; runtime harness IDs now come from `orbit/adapters/harnesses.json`. `cold_resume_cmd`, `preferred_tier`, `supports_pi_rpc`, and `router_fallback` have **0 runtime consumers**; `7/10` ACP-only agents have **0 test mentions**. |
| **Role System & Reviewer** | Fixed 4-role set (`planner`, `executor`, `reviewer`, `solo`); `ROLE_LANES: [&str; 4]` (`lanes.rs:27`); `seats: BTreeMap<String, RoleSeat>` (`schema.rs:411`) | At most **1 seat per `(task, role)`** — binding a second Executor evicts the first even though `state.executors` is comma-joined. No `Tracker` role, no project-specific `.orbit/reviewer.md` rule loader, and zero link between `reviewer` seats and `/pre-pr-review`. **Updated by [RFC 0007](0007-pluggable-role-registry-and-multi-seat.md) ([PR #42](https://github.com/orbit-harness/orbit/pull/42)):** replaced by the 4-layer `ROLE.md` registry, `<role>:<slot>` multi-seat roster, built-in `Tracker`, `.orbit/reviewer.md` fallback, `notify`, `## Team`/`roster-seen/`, and safe seat retirement. |
| **Prompt & Token Footprint** | Router template: **`109` words (`930 B`)**; 8 skills always-on descriptions: **`201` words (`1,511 B`, `≈377` tok)**; Hot `state.md`: **`1.4 KB` fresh → `14.1 KB` (`1,858` words, `≈3,529` tok)** on mature task (`orbit_opt`) | No explicit budget on always-on skill catalog descriptions; **10× Hot `state.md` growth** uncapped by bytes/lines; **0 occurrences** of prompt-cache / prefix-stability tests repo-wide; Tier A benchmark is still Pi-only word counts. |
| **TUI Plugins & Transports** | `crates/orbit-tui/src/` has **0 references to `WatchTarget`**; `--popup` is tmux-only; `tmux.rs` (713 LOC), `herdr/mod.rs` (1,249 LOC), `rex/mod.rs` (1,506 LOC) | Watching a bound seat cannot hop focus from `orbit-tui`; no narrow `--embed` plugin mode (`<50 cols`) or live theme sync; no Herdr/Rex/Zellij plugin packaging; new terminal transports duplicate readiness boilerplate. |
| **Native Terminal Runtime** | `crates/orbit-protocol` & `crates/orbit-actions` landed & green in CI; `native_termd.rs` is a placeholder | `termd` + `orbit-pty-holder` + `orbitd.sock` do not exist yet, blocking native live panes in `orbit-tui` (`Observer`), `orbit-ade` (`Interactive`), and `orbit-mobile`. |
| **Parallel Worktrees & Protocol Docs** | Shared-checkout warnings trigger whenever parallel tasks run in one repo; `orbit/PROTOCOL.md` describes Layer-0 `coord.py` only | Worktree isolation needs first-class CLI/TUI UX; `PROTOCOL.md` needs v2 formalizing Tier-A (external plugins) vs. Tier-B (first-party Rust clients). |

---

## 2. Roadmap Pillars & Strategic Supplements

### Pillar 1 — `orbit-tui` Terminal Plugins & Cross-Terminal Wake Transports *(Wave 1 · P0)*
1. **`orbit-tui` Embeddability & Focus-Hop:**
   - Wire `WatchTarget` directly into `orbit-tui` (clicking or pressing `w` on any bound seat jumps focus into Rex / Herdr / tmux / WezTerm / Kitty, or attaches via `termd` in Wave 2).
   - Add `--embed <herdr|rex|zellij|tmux>`, `--compact`, and `--borderless` flags plus an ultra-narrow sidebar breakpoint (`30–55 cols`: stacked Rail + compact Card/Status view).
   - Add optional OSC 11 background detection and live settings-file theme hot-reload.
2. **Official Terminal Plugins (`plugins/`):**
   - **Herdr (`plugins/herdr/herdr-plugin.toml`):** Native manifest invoking `orbit tui --embed herdr --compact` with `HERDR_BIN_PATH` focus integration and attention badges.
   - **Rex (`plugins/rex/orbit.lua`):** Lua layout/hotkey module opening a docked `orbit tui --embed rex` block + `session.select` focus-hop, paired with a Phase-2 event-driven `orbitd` Rex listener (`rex do --all` subscribing to `terminal.program_status_changed` / `terminal.process_changed` / `block_closed`) to eliminate polling latency.
   - **tmux (`plugins/tmux/orbit.tmux`):** TPM-compatible plugin for popup/side-pane toggle + status-right `NEEDS YOU` counter.
   - **Zellij (`plugins/zellij/`):** Official `.kdl` cowork layout + lightweight `zellij-tile` WASM status/launcher bridge.
3. **Shared Terminal Readiness Harness & New Wake Transports:**
   - Extract duplicated safety gates from `tmux.rs`, `herdr/mod.rs`, and `rex/mod.rs` into `crates/orbitd/src/transport/terminal_common.rs` enforcing Orbit's **5-layer safety contract**: *(1) liveness + catalog-driven bare-shell guard → (2) copy-mode/scrollback/no-echo guard → (3) native agent status / OSC 7501 rev 0.4 → (4) `draft_wait` + TUI busy heuristics → (5) 2-sample screen stability + flag-safe single-line send + verify-once Enter*.
   - Prioritized backends (each shipping an empirical API boundary `README.md` + mock E2E suite):
     - **P1:** **`wezterm_pane`** (`wezterm cli` + built-in SSH/TLS remote mux domains) and **`kitty_window`** (`kitten @` over `$KITTY_LISTEN_ON` with rich `foreground_processes[]` JSON).
     - **P2:** **`zellij_pane`** *(empirical spike first — fail-closed if non-focused pane targeting/capture cannot be guaranteed)* and **`iterm2_session`** *(macOS evaluation)*.
     - **P3:** **`ghostty_native`** *(track upstream Ghostty IPC & converge with `termd`)*.
     - **Explicit Non-Goals:** Terminals lacking programmatic cross-pane read+write+liveness IPC (`Alacritty`, `Warp`, bare `Windows Terminal`).

---

### Pillar 2 — Low-Invasion Prompt Optimization, Token Caps & `Orbit-Bench` *(Waves 1–2 · P0/P1)*
1. **Always-On Skill Catalog Diet & Budget Gate:**
   - Tighten all skill `description:` strings (`≤15` words each, cutting always-on catalog tax from `≈377` tok to `≤200` tok) and add a hard **total catalog-description budget** in `tests/test_assets.py`.
   - Evaluate thin CLI-delegated skill stubs (leveraging `orbit guide <topic>`) where interactive picker UX is unnecessary.
2. **Bounded Hot `state.md` Projection & Inbox Caps:**
   - Add configurable Hot-board bounds (e.g. `max_hot_handoffs: 8`, `max_hot_decisions: 8`, per-entry display summary truncation, automatic compaction trigger hint) preventing `1.4 KB → 14.1 KB` board bloat while preserving 100% lossless history in `events.jsonl` and `history.md`.
   - Bound `InboxMessage.summary` and add end-to-end ACP wake prompt size assertions matching `build_wake_prompt`'s `≤240`-char cap.
3. **Prompt-Cache Prefix Stability Contract & Tests:**
   - Guarantee byte-identical system-injected prefixes (`AGENTS.md`, `.claude/rules/orbit.md`, skill catalog) across consecutive turns and cross-task switches—zero dynamic timestamps, revisions, or active task lists in system prompts.
   - Add automated prefix-diff and cache-stability regression tests.
4. **Multi-Harness `Orbit-Bench` & Operational Telemetry *(Supplement S4)*:**
   - Upgrade `experiments/context-footprint/` from Pi-only word counts to multi-harness real request capture (`pi`, `agy`, `claude-code`, `codex`, `gemini`, `opencode`) tracking **real provider tokens (`input`, `cache_read`, `cache_write`, `output`)**, latency, and estimated USD cost.
   - Publish reproducible scorecards comparing *Baseline (No Orbit)* vs. *Orbit Solo* vs. *Orbit Model-Tiered Cowork* vs. *Native Subagents*, and surface lightweight per-task/role token & hop counters in `orbit tui` and `orbit-ade`.

---

### Pillar 3 — Data-Driven Mainstream Agent Support & Cross-Harness Certification *(Wave 1 · P0)*
1. **Single Executable Source of Truth (`harnesses.json` v2):**
   - Eliminate all 6 hardcoded harness lists across `bundle.rs`, `install.rs`, `tmux.rs`, `v5_adapter.rs`, `wizard.rs`, and `acp.rs`/`live.rs` resume hints. **Updated by [RFC 0006](0006-crate-layout-refactor.md):** those `v0.3.4` paths are historical. After the crate-layout refactor, settings live in `orbit-core/src/settings.rs`, installation lives in `orbit-cli/src/setup/`, TUI adapter code lives in `orbit-tui/src/adapter/`, and runtime harness IDs are read from `orbit/adapters/harnesses.json`.
   - Wire currently unused metadata fields into live execution: `router_fallback`, `cold_resume_cmd`, `preferred_tier`, and declarative transcript-probe patterns for TUI live turn status.
   - Replace per-skill hardcoded 4-harness arrays in `skills/manifest.json` with capability-driven targeting.
2. **3-Tier Harness Certification Matrix:**
   - **Tier 1 (Full Install + Router + Skills + Terminal Wake + ACP + Resume + TUI Live Probe):** `antigravity`, `pi`, `claude-code`, `codex` + **promote `gemini` (Gemini CLI) and `opencode` (OpenCode)**.
   - **Tier 2 (Verified ACP + Interactive Terminal Wake):** `cursor`, `copilot`, `goose`, `cline`, `qwen-code`, `kimi-code`.
   - **Tier 3 (Non-ACP CLI / Hook Adapter Seam):** Declarative CLI/hook adapter contract for non-ACP tools (`aider`, `kiro`, `windsurf`) + optional native harness lifecycle hooks (Claude Code / Codex / Gemini hooks, Pi extension).
3. **Automated CI Conformance + Live Smoke Tool:**
   - Parameterized zero-cost CI conformance suite covering every catalog entry (router install/preserve/uninstall, skills parity, mock-ACP protocol replay, per-harness TUI capture fixtures for `draft_wait` + busy + bare-shell exit).
   - Opt-in `orbit harness-smoke` / manual workflow generating a dated real-binary compatibility matrix for [Supported Harnesses](../reference/harnesses.md).

---

### Pillar 4 — Extensible Roles (`Tracker`), Multi-Seat Roster, Project `Reviewer` Rules & Parallel Worktrees *(Wave 2 · P1 — Parts 1–2 & `.orbit/reviewer.md` fallback landed via [RFC 0007](0007-pluggable-role-registry-and-multi-seat.md) / [PR #42](https://github.com/orbit-harness/orbit/pull/42); Reviewer verdict-card/adversarial E2E & Part 4 worktrees remain open in [#28](https://github.com/orbit-harness/orbit/issues/28))*
1. **Extensible Role Registry & `<role>:<slot>` Multi-Seat Cardinality (Additive `v5.1`):**
   - Replace hardcoded 4-role validators and `ROLE_LANES: [&str; 4]` with a data-driven Role Registry (`planner`, `executor`, `reviewer`, `tracker`, `solo`, plus optional repo-defined roles in `.orbit/settings.json`).
   - Support backward-compatible multi-seat keys: `<role>` (default single seat) OR `<role>:<slot>` (e.g., `executor:backend`, `executor:ui`, `reviewer:security`, `reviewer:docs`) keyed cleanly in `sessions.json` and `TaskStateV5.seats` so parallel executors/reviewers never evict each other.
   - Add `target_seat` (`seat_key` / `session_id`) to `InboxMessage`, dynamically spawn per-seat `EffectWorker` lanes in `orbitd`, and render grouped multi-seat rosters in `orbit-tui`.
2. **Built-In `Tracker` Role:**
   - Long-lived, read-only-code tracking role coworking inside a task (or across tasks): monitors GitHub Issues/PRs/CI checks, dependency DAGs, stale claims, and `runs/` jobs; posts concise board updates or opens Decision Cards on CI failures/new comments without editing source files.
3. **First-Class `Reviewer` Testing & Project-Specific Reviewer Rules (`.orbit/reviewer.md`):**
   - Introduce optional, update-preserved **`.orbit/reviewer.md`** (fallback `docs/REVIEWER.md` → `orbit guide reviewer`) defining Project Red Lines, Required Automated Gates, Security/Compatibility Checkpoints, Domain Rubrics, and mandatory `PASS | WARN | BLOCK` (`file:line` + evidence) verdict output.
   - **Zero-Invasion & Trust Boundary:** Loaded **only** by `reviewer` seats and `/pre-pr-review` (`0` tokens for Planner/Executor/Tracker/general chat); any executable commands inside `.orbit/reviewer.md` remain strictly governed by `trust.json` and human gates.
   - **Dedicated Reviewer Test Suite:** End-to-end `executor → reviewer → planner` always-on wake loops, read-only scope guardrails, negative adversarial fixtures (weakened tests, secret leaks, DCO errors), multi-reviewer slots, and TUI Reviewer Verdict cards.
4. **First-Class Parallel Git Worktree Orchestration *(Supplement S3)*:**
   - Seamless `--worktree` creation/selection in `/create-task`, `orbit worktree`, multi-executor `slices[]`, and `orbit-tui` (branch/dirty indicators in Rail, safe worktree cleanup on `close-task`).

---

### Pillar 5 — `termd` Runtime (`RFC 0004 Stage 04`), `Orbit-ADE` (`RFC 0003`) & `orbit-mobile` *(Waves 2–4 · P1 → P3)*
- **Wave 2 (`P1` — `termd` → `orbit-tui` First, [RFC 0004](0004-native-transport-protocol.md) / [#20](https://github.com/orbit-harness/orbit/issues/20)):**
  - Ship minimal `termd` + `orbit-pty-holder` (pure-Rust VT default + feature-gated `libghostty-vt 1.x`), live `NativeTermdTransport` (`ClientRole::Orchestrator`), lost-ACK reconnect dedup gate, peer-UID-checked `orbitd.sock` *(Supplement S2)*, and `orbit/PROTOCOL.md` v2 (Tier A external plugins vs. Tier B native Rust clients).
  - Immediately wire `orbit-tui` `Live` tab as `ClientRole::Observer` over `termd` before starting desktop UI work.
- **Wave 3 (`P2` — `Orbit-ADE` Desktop Workbench, [RFC 0003](0003-orbit-app-gpui-document-review.md) / [#19](https://github.com/orbit-harness/orbit/issues/19)):**
  - Isolated `ui/orbit-app` Cargo workspace (`GPUI` + `libghostty-vt`): Slice 0 read-only doc/asset reader → Slice 1 `orbit-actions` write parity → Slice 2 embedded live agent splits → Slice 3 multi-repo/worktree/SSH ADE.
- **Wave 4 (`P3` — `orbit-mobile` Companion):**
  - Tailscale/WireGuard/SSH zero-cloud direct tunnel default → optional E2EE push-notification relay (APNs/FCM/ntfy/Bark) with scoped capability tokens *(Supplement S2)*, `ClientRole::Observer`, `event.facts_changed`, and `CREDIT` flow control for away-from-desk Decision-Card/`[PERM]` triage and diff reading.

---

## 3. Master Release Wave Plan & Unified Issue Registry

All roadmap workstreams follow one unified GitHub issue hierarchy: **1 `[Roadmap]` master umbrella (`#17`)** + **7 `[RFC] [W1..W4 · Domain]` child proposals**.

| Wave | Priority | Target | Issue Title Pattern | Tracking | Core Exit Gate |
|---|---|---|---|---|---|
| **W0** | Umbrella | Living | `[Roadmap] [W0 · Umbrella] Orbit Optimization Roadmap: TUI → ADE → Mobile (RFC 0005)` | [#17](https://github.com/orbit-harness/orbit/issues/17) | Master tracker & release wave index |
| **W1** | **P0** | `v0.3.5` / `v0.4.0-alpha` | `[RFC] [W1 · TUI] orbit-tui Plugins (Herdr/Rex/tmux/Zellij) & Cross-Terminal Wake Transports` | [#25](https://github.com/orbit-harness/orbit/issues/25) | `WatchTarget` in TUI, `--embed`, Herdr/Rex plugins, `terminal_common.rs`, `wezterm_pane` & `kitty_window` E2E green |
| **W1** | **P0** | `v0.3.5` / `v0.4.0-alpha` | `[RFC] [W1 · Prompt] Low-Invasion Prompt Optimization, Token Caps & Multi-Harness Orbit-Bench` | [#26](https://github.com/orbit-harness/orbit/issues/26) | Skill catalog cap, bounded Hot `state.md`, prefix-stability tests green, multi-harness `Orbit-Bench` v1 |
| **W1** | **P0** | `v0.3.5` / `v0.4.0-alpha` | `[RFC] [W1 · Agents] Data-Driven Mainstream Agent Support & Cross-Harness Certification` | [#27](https://github.com/orbit-harness/orbit/issues/27) | Zero hardcoded harness allow-lists, `gemini` & `opencode` Tier 1, CI conformance matrix green |
| **W2** | **P1** | `v0.4.0` | `[RFC] [W2 · Transport] Native Transport Protocol, termd Runtime & orbit-tui Live Observer (RFC 0004)` | [#20](https://github.com/orbit-harness/orbit/issues/20) | `termd` + `orbit-pty-holder` + lost-ACK dedup + `orbitd.sock` + `PROTOCOL.md` v2 + `orbit-tui` `Observer` live |
| **W2** | **P1** | `v0.4.0` | `[RFC] [W2 · Roles] Extensible Roles (Tracker), Multi-Seat Roster, Reviewer Rules & Worktrees` | [#28](https://github.com/orbit-harness/orbit/issues/28) | `<role>:<slot>` multi-seat, `Tracker`, trust-gated `.orbit/reviewer.md` + Reviewer E2E, worktree UX |
| **W3** | **P2** | `v0.5.0` | `[RFC] [W3 · ADE] Orbit App (Orbit-ADE) Desktop Workbench & Multi-Client Architecture (RFC 0003)` | [#19](https://github.com/orbit-harness/orbit/issues/19) | Isolated `ui/orbit-app` Slices 0–3 (reader → write parity → embedded `libghostty-vt` → multi-repo/SSH) |
| **W4** | **P3** | `v0.6.0+` | `[RFC] [W4 · Mobile] orbit-mobile Remote Triage, Decision-Card Approval & Observer Companion` | [#29](https://github.com/orbit-harness/orbit/issues/29) | Tailscale/SSH direct Observer + Decision-Card triage, scoped tokens, opt-in E2EE push relay |

---

## 4. Non-Negotiable Cross-Wave Invariants

1. **Zero-daemon Layer 0 stays intact:** `orbit/` Markdown SSOT, `manual` mode, and zero-GPU pure-Rust `orbit` CLI/TUI never depend on `termd`, `orbitd`, GPUI, or Zig.
2. **Human owns the roster:** Humans launch and bind seats; agents NEVER autonomously spawn new agent processes.
3. **Fail-closed trust & remote boundaries:** Repo-local executable hooks, `.orbit/reviewer.md` commands, and `always-on` wakes require explicit `trust.json` authorization; remote SSH/Tailscale sessions never silently downgrade to local execution (`fallback_allowed: false`).
4. **Zero silent token regression:** Every new role, skill, or projection field must pass automated always-on word/token budgets and prefix-stability checks in CI.
