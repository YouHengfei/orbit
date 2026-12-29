# RFC 0003 — Orbit App (`Orbit-ADE`) & Multi-Client Architecture (`orbit-tui`, `orbit-ade`, `orbit-mobile`)

- **Status:** Proposed (Expanded Architecture — Preserves Read-Only GPUI Document Review as Slice 0)
- **Tracking Issue:** [#19](https://github.com/orbit-harness/orbit/issues/19) · **Roadmap Wave:** `W3 · ADE` (`orbit-mobile` in `W4 · Mobile`, [#29](https://github.com/orbit-harness/orbit/issues/29))
- **Baseline:** `v0.3.4` (`4bff102`) · **Originally Proposed:** `v0.3.3` (`c48bfb9`)
- **Related:** [RFC 0005 — v0.4+ Optimization Roadmap](0005-orbit-v04-optimization-roadmap.md) ([#17](https://github.com/orbit-harness/orbit/issues/17)) · [RFC 0004 — Native Transport Protocol](0004-native-transport-protocol.md) ([#20](https://github.com/orbit-harness/orbit/issues/20)) · [RFC 0002 — v0.3 Architecture](0002-orbit-v03-architecture-and-roadmap.md) · [orbit/PROTOCOL.md](../../orbit/PROTOCOL.md) · [RFC 0006](0006-crate-layout-refactor.md) (Crate Layout and Code Structure Refactor). RFC 0006 tightens this document's crate layout: `orbit-protocol` has zero Orbit crate dependencies, and `orbit-tui` data access lives in UI-agnostic `orbit-tui/src/adapter/`.

> [!NOTE]
> **Sequencing & Scope Discipline (`TUI → ADE → Mobile`)**
>
> Orbit prioritizes **optimizing `orbit-tui` and its live terminal ecosystem first** (Waves 1–2, including `termd` + `orbit-tui` `Observer` mode under [RFC 0004](0004-native-transport-protocol.md)), **then `Orbit-ADE` Desktop App** (Wave 3, this RFC Slices 0–3), and **`orbit-mobile`** last (Wave 4).
>
> **Slice 0** of this RFC remains a small, self-contained, **read-only GPUI document-review experiment** in an isolated workspace so rendering, CJK selection, and local-asset security boundaries can be validated cleanly without blocking or coupling to `termd`. Write actions, embedded terminals, and mobile clients each advance strictly behind explicit acceptance gates.

---

## 1. Decision Requested

1. **Architecture alignment:** Confirm the unified **Orbit-ADE** desktop workbench direction and the three-client (`orbit-tui`, `orbit-ade`, `orbit-mobile`) separation over Orbit's shared pure-Rust core (`orbit-core`, `orbit-actions`, `orbit-protocol`) and dual local/remote servers (`orbitd` + `termd`).
2. **Slice 0 validation gate:** Validate the document-review pane of `ui/orbit-app` as a small, read-only [GPUI](https://gpui.rs/) experiment where a reviewer can open a stage report, inspect a local figure at full size, compare it with the table below, and return to the same paragraph without leaving the task.

---

## 2. Unified Multi-Client Architecture (`orbit-tui`, `orbit-ade`, `orbit-mobile`)

Orbit is **not** building three separate orchestration stacks or another monolithic IDE. All three client surfaces share **one pure-Rust contract layer** and connect to **two cleanly separated local/remote daemons**:

![Orbit Future Terminal Architecture showing Orbit TUI, Orbit Desktop App, and Mobile Client over Native Transport (Orbit Protocol) connected to Orbit Server (orbitd) and Orbit Terminal Server (termd)](assets/0003-orbit-future-terminal-architecture.jpg)

*Orbit Future Terminal Architecture: multiple thin clients share `orbit-protocol` (binary mux + NDJSON control) over decoupled `orbitd` (task/seat scheduling, wake decisions, state persistence, Human Gates) and `termd` (PTY ownership, session management, real-time I/O). External transports (`rex_block`, `herdr_pane`, `tmux_pane`, `wezterm_pane`, `kitty_window`, `acp`) remain first-class fallbacks inside `orbitd`.*

### 2.1 Shared Foundations (Anti-Split-Brain Invariant)

| Layer | Crate / Runtime | Owns | Must NOT Own |
|---|---|---|---|
| **Storage & Domain** | `crates/orbit-core` (100% sync) | v5 `JsonlDir` SSOT (`state.json`, `events.jsonl`, `sessions.json`, `claims.json`, `inbox/`), `OpenMode::ReadOnly`, Hot-Cold Markdown projection, trust registry | GPU/Zig deps, async runtime lock-in, PTY syscalls |
| **Unified Mutations** | `crates/orbit-actions` (100% sync) | Canonical `handoff`, `decide`, `claim`, `release`, `answer_card`, `toggle_mode`, `wake_role`, `bind`/`unbind` + consistent always-on wake policy | UI state, terminal sockets, background loops |
| **Wire Contract** | `crates/orbit-protocol` (zero UI deps) | Phase 1 fail-closed NDJSON handshake, Phase 2 9-byte binary mux (`0x01`–`0x0A`), OSC 7501 rev 0.4 / 7577 facts, `ClientRole::{Interactive, Observer, Orchestrator}`, `SessionArbitrator` Size Leader & `CREDIT` flow control | PTY syscalls, VT rendering, storage writes |
| **Control Server** | `orbitd` (`orbitd.sock`) | Task/seat scheduling, per-seat `EffectWorker` lanes, `EffectJournal` crash recovery, Human Gate Decision Cards, external transports (`rex`, `herdr`, `tmux`, `wezterm`, `kitty`, `acp`, `pi_rpc`), `NativeTermdTransport` (`Orchestrator`) | VT screen buffers, UI layout |
| **Terminal Server** | `termd` + `orbit-pty-holder` (`termd.sock`) | Persistent PTY lifecycle surviving window closes & `termd` restarts, `libghostty-vt 1.x` VT screen & scrollback, OSC 7501/7577 tracking, atomic `draft_wait` on `AUTOMATIC_INPUT`, multi-client `SIZE_CONTROL` & `CREDIT` backpressure | `.orbit/` board writes, wake policy, `max_hops`, Decision Cards |

### 2.2 Three-Client Comparison (`TUI → ADE → Mobile`)

| Dimension | `orbit-tui` *(W1–W2, P0/P1)* | `orbit-ade` (`ui/orbit-app`, *W3, P2*) | `orbit-mobile` *(W4, P3)* |
|---|---|---|---|
| **Role & Ergonomics** | Zero-GPU, `<15ms` terminal cockpit **and** embeddable terminal plugin (`--embed` for Herdr, Rex, tmux, Zellij) | **Native Agentic Development Environment (ADE)** desktop workbench: live agent terminals + rich document/asset review + visual diff & annotations + multi-repo/worktree/SSH orchestration | Away-from-desk **triage, approval & observer** companion (iOS / Android / PWA): push alerts for `NEEDS YOU` / `[PERM]` / Decision Cards, diff & stage reading, quick voice/text handoffs |
| **UI Stack** | Pure Rust `Ratatui 0.30` + `crossterm` (SSH-native, zero GPU/Zig) | Isolated Cargo workspace (`ui/orbit-app`): Rust `GPUI` + `libghostty-vt 1.x` | Thin mobile client / PWA speaking `orbit-protocol` + `orbitd` scoped RPC |
| **Board Reads / Writes** | Local `orbit-core` (`OpenMode::ReadOnly`) + `orbit-actions` (or `orbitd.sock`) | Local `orbit-core` + `orbit-actions`; remote hosts via `orbitd.sock` over SSH | Strictly remote `orbitd` Control RPC (never raw filesystem writes) |
| **Terminal Transport Role** | `termd`: **`ClientRole::Observer`** (never steals Size Leader or sends `DATA_IN`); external terminals via **`WatchTarget::ExternalCommand`** | `termd`: **`ClientRole::Interactive`** (owns Size Leader when focused, supports side-by-side agent splits & Worker Peek); external backends via `WatchTarget` | `termd`: **`ClientRole::Observer`** by default (`event.facts_changed` badges + `CREDIT` backpressure protect cellular links); explicit opt-in elevation for interactive steering |
| **Explicit Non-Goals** | No GPU deps, no chat renderer, no direct multiplexer socket drivers inside TUI | No LSP autocomplete, language debuggers, or generic IDE extension marketplace — keep 1-click "Open in `$EDITOR`/IDE" | No heavy code editing, no unauthenticated public TCP ports, no ambient shell execution without explicit elevation |

---

## 3. `Orbit-ADE` Desktop Architecture (`ui/orbit-app`)

### 3.1 Why an ADE (Agentic Development Environment), Not a Monolithic IDE

Traditional IDEs center on one cursor editing one file. Multi-agent engineering centers on **tasks, roles, worktrees, diffs, empirical reports/figures, and human decision gates**. `Orbit-ADE` focuses strictly on that loop—combining embedded real agent CLIs (`agy`, `pi`, `claude`, `codex`, `gemini`, `opencode`, shells) with rich document/figure inspection, side-by-side diff review, and live Orbit boards in a single native window.

### 3.2 Workspace Isolation & Build Hygiene

Keep `ui/orbit-app` in an **isolated Cargo workspace** with its own `Cargo.lock` and path dependencies on `crates/orbit-core`, `crates/orbit-actions`, and `crates/orbit-protocol`. The root workspace and default `orbit` CLI/TUI/daemon builds MUST remain 100% pure Rust with **zero GPUI, Zig, or GPU/terminal-rendering dependencies**.

### 3.3 Three-Zone ADE Layout

```text
┌───────────────────────┬─────────────────────────────────────────────┬───────────────────────────────┐
│ SPACES, WORKTREES &   │ ADE MULTI-MODE CANVAS (Tabs / Splits)       │ CONTEXT, ROSTER & GATES       │
│ TASKS                 │ [🧠 agy (Planner)] [⚡ pi (Executor)*]      │ [Board] [Slices] [Events]     │
│                       │ [📄 02_bench.md]   [🔍 Diff (+142 -31)]     ├───────────────────────────────┤
│ ▾ local/orbit         ├─────────────────────────────────────────────┤ [!] DECISION CARD / [PERM]    │
│  ▼ [REV] roadmap      │                                             │  Approve `cargo test` in      │
│    ● agy   [idle]     │  • Embedded `libghostty-vt` live panes      │  worktree ../orbit-w1?        │
│    ● pi    [working]  │    (`termd` Interactive + OSC 7501 rings    │  [✓ Allow] [Once] [Deny]      │
│    ● rev   [idle]     │     + side-by-side splits / Worker Peek)    ├───────────────────────────────┤
│    $ shell            │  • OR Rich Document & Asset Review          │ Stage 02 Progress:            │
│                       │    (Markdown + PNG/JPEG/static SVG zoom +   │ [x] Baseline benchmarks       │
│ ▾ wt/orbit-w1-tui     │     wide tables + source-block sync)        │ [ ] Transport safety tests    │
│  ▶ [RUN] tui_plugins  │  • OR Side-by-Side Git Diff + inline        │ [ ] Docs parity check         │
│                       │    review annotations → editable handoff    ├───────────────────────────────┤
│ ▾ ssh/gpu-box-01      │  • 1-click "Open in $EDITOR / IDE"          │ Role Seats & Telemetry:       │
│  ▶ [RUN] train_eval   │                                             │ • Planner  [live·idle]  42k t │
│                       │                                             │ • Executor [live·work]  18k t │
│ [+ New Task/Worktree] │                                             │ • Reviewer [live·idle]   9k t │
└───────────────────────┴─────────────────────────────────────────────┴───────────────────────────────┘
```

### 3.4 What Breaks the Review Flow Today (Motivation for Slice 0)

Consider a stage plan that cites a latency plot in `../assets/startup.svg`. The reviewer wants to check the slowest sample before responding to a test request. The [terminal graphics detector](../../crates/orbit-tui/src/graphics.rs) disables inline graphics under tmux and in ASCII mode. The [file viewer](../../crates/orbit-tui/src/views/files.rs) directs binary files to an external editor. The [Markdown renderer](../../crates/orbit-tui/src/markdown.rs) lays out text for terminal cells. Opening the image separately loses the surrounding explanation and makes the pending request harder to follow.

![Desktop study with task navigation, a latency plot and a pending test command](assets/0003-document-review.png)

*Interaction study with synthetic data and Chinese labels (offline HTML mockup illustrating the intended layout, including later actions). GPUI rendering, performance, and agent integration remain untested until Slice 0–2 validation. The Orbit mark comes from the repository; icons use [Lucide and Feather](assets/0003-icon-licenses.txt).*

- Select a task, stage document, or attachment in the **left sidebar** while keeping the current task visible across file switches.
- In the **center pane**, switch between rendered Markdown and source at the same block. Fit or zoom local images, then press `Escape` to restore focus and scroll position. Live terminal splits, Files, and Diff share the same canvas in Slices 1–2.
- Keep the stage, next action, bound roles, and pending gates in the **right sidebar**. Hide or disable every mutation in Slice 0.

---

## 4. Phased Delivery Slices for `Orbit-ADE`

### Slice 0 — Isolated Read-Only GPUI Document & Asset Reader *(Unchanged Core Experiment)*

Validate GPUI layout, CJK selection, and local-asset security before introducing writes or PTYs:

1. **Read-only workspace discovery:** Resolve canonical project and task workspace via `orbit-core` (`OpenMode::ReadOnly`). Start with v5 fixtures; show an explicit unsupported view for v4 until wired. Opening a project MUST NEVER initialize, trust, or migrate it.
2. **Block-mapped Markdown:** Parse original Markdown into blocks with source ranges (reusing `pulldown-cmark` where practical). Retain headings, wide tables, fenced code, alt text, and relative links. Test CJK selection, keyboard focus, clipboard fidelity, and wide tables before committing to a widget library.
3. **Strict local-asset security boundary:** Resolve references relative to the document; allow files **only** inside the selected workspace or authorized task `assets/`. Validate resolved canonical paths at open time, including symlinks. **Never** fetch remote URLs, execute HTML, or follow external SVG references. Decode bounded local PNG/JPEG off the UI thread; rasterize static SVG only with scripts and external resources disabled. Fall back to alt text + reason for missing, oversized, invalid, or disallowed images.
4. **Window-local state & stale-read rejection:** Refresh on file changes, recheck the active task before applying background results, and discard stale reads (a delayed image from Task A MUST NEVER render in Task B).
5. **Benchmark gate on macOS first:** Record GPUI revision, platform, build cost, time to first readable document, and peak memory with sample file sizes at `1160×730` and `1440×930`. Revisit the renderer (e.g., WebView tradeoffs) before adding writes if text selection or layout fails acceptance checks.

### Slice 1 — Unified `orbit-actions` Write Parity & ADE Board Controls

With `crates/orbit-actions` now landed on `main` (RFC 0004 §5.2), both `orbit-tui` and `orbit-ade` share the exact same synchronous action layer—preventing divergent CLI/TUI/Desktop mutation behavior:

| User Intent | Invariant Enforced via `crates/orbit-actions` |
|---|---|
| **Save a handoff** | Calls `orbit_actions::handoff` with `WakeTriggerPolicy::NoWake`, preserving message normalization, actor rules, and CAS `expected_revision`; keeps draft on conflict. Saving alone produces zero wake tickets. |
| **Wake a role / seat** | Calls `orbit_actions::wake_role` (or `handoff` with `AutoAlwaysOn`/`ForceWake`), enforcing `trust.json`, execution mode, seat liveness, and `max_hops`. Clearly distinguishes gate card vs. enqueued ticket vs. observed run. |
| **Answer Decision Card / `[PERM]`** | Calls `orbit_actions::answer_card` with `task_id`, `card_id`, and typed option value; reconciles expired or already-answered cards across Board and Live. |
| **Inspect ACP / Live execution** | Reuses [incremental ACP event reads and merging](../../crates/orbit-core/src/v5/acp_events.rs) with task/run-scoped byte offsets. |
| **Quote a diff or doc block** | Inserts selected path, line range, and excerpt into an editable draft; requires explicit human save. |

Manual review works with zero daemon. When enabled, the single local `orbitd` consumes wake requests; `orbit-ade` MUST NEVER run a second scheduler or spawn ACP adapters on its own, and closing a window MUST leave existing sessions and daemons untouched.

### Slice 2 — Embedded `termd` + `libghostty-vt` Multi-Agent Terminal Canvas

- Connects to `termd.sock` (and remote `ssh <host> orbit-termd connect`) via `crates/orbit-protocol` with `ClientRole::Interactive`.
- Embeds real interactive agent CLIs (`agy`, `pi`, `claude`, `codex`, `gemini`, `opencode`, shells) in splittable panes with `libghostty-vt 1.x` GPU rendering, OSC 7501 status rings (`working` / `blocked` / `done` / `idle`), Worker Peek, and single Size Leader arbitration (`SIZE_CONTROL`).
- Strictly preserves Orbit's human-roster invariant: humans may launch/bind seats via explicit UI buttons (`session.create`); **agents NEVER spawn agents**.

### Slice 3 — Multi-Repo, Parallel Worktree & Remote SSH ADE Orchestration

- Left rail switches seamlessly across local repos, linked Git worktrees (one worktree + branch per parallel task/slice), and remote SSH/WSL hosts speaking fail-closed `orbit-protocol` + `orbitd.sock` (`fallback_allowed: false`).
- Adds inline Diff Review Annotations routed into editable handoff drafts or Reviewer verdict cards (`.orbit/reviewer.md`).

---

## 5. `orbit-mobile` Architecture Profile *(Wave 4 — Strictly Post-ADE, [#29](https://github.com/orbit-harness/orbit/issues/29))*

`orbit-mobile` is explicitly sequenced **after** `orbit-tui` (Waves 1–2) and `orbit-ade` (Wave 3), reusing the exact same protocol surfaces without redesign:

### 5.1 Connectivity & Trust Architecture
1. **Zero-Cloud Direct Tunnel (Default):** Connects directly to the user's workstation or dev server over **Tailscale / WireGuard / SSH** (`orbit-termd connect` + `orbitd` JSON-RPC over authenticated tunnel). Zero third-party cloud storage of code or transcripts.
2. **Optional E2EE Push-Notification Relay (Opt-In):** To solve *Permission Gate Paralysis* away from the desk, an opt-in stateless relay forwards end-to-end encrypted push alerts (APNs / FCM / ntfy / Bark) when a task enters `blocked`, `review`, or opens a `[PERM]` Decision Card.
3. **Scoped Capability Tokens (Least Privilege):** Mobile clients authenticate with explicit scoped capabilities:
   - **Default mobile scope:** `board:read`, `diff:read`, `decision_card:answer`, `handoff:create`, `termd:observe` (`ClientRole::Observer`).
   - **Excluded by default:** `session:create`, `trust:modify`, and raw interactive shell `DATA_IN` (requires explicit host-side opt-in elevation).

### 5.2 Mobile Bandwidth & UX Reuse of `orbit-protocol`
- Dashboard & lock-screen badges subscribe only to Channel-0 `event.facts_changed` notifications (no raw PTY byte streaming until a user taps into a specific pane).
- Live terminal peek uses `ClientRole::Observer` + `CREDIT` flow control (`256 KiB` window) so slow cellular links coalesce cleanly inside `termd` without slowing local desktop/TUI peers.

---

## 6. Acceptance Checks

| Slice / Scope | Fixture & Expected Result |
|---|---|
| **Slice 0 — Reader** | Open the same task in `orbit-tui` and `ui/orbit-app` with no daemon. Compare workspace paths and content hashes before and after: zero board, trust, session, or inbox mutations. |
| **Slice 0 — Layout** | At `1160×730` and `1440×930`, inspect a bilingual EN/ZH report, copy a paragraph across blocks, scroll a wide table, zoom a figure, and press `Escape` to return to the exact source block. |
| **Slice 0 — Resource boundaries** | Exercise a valid sibling asset, missing image, escaping symlink, remote URL, oversized bitmap, and SVG with external reference. Only the authorized local asset renders; zero outbound requests. |
| **Slice 0 — Refresh** | Modify the report while viewing it, then switch tasks mid-image-decode. Preserve reading position on active file and reject stale results from the prior task. |
| **Slice 0 — Build isolation** | Run `ui/orbit-app` tests in its isolated workspace; verify root `Cargo.lock`, default CLI dependency tree, and `cargo test --workspace` pass with desktop/GPUI/Zig tooling absent. |
| **Slice 1 — Write parity** | Replay identical `orbit-tui` and `orbit-ade` requests on separate fixture copies via `orbit-actions`. Compare revisions, `events.jsonl`, Decision Cards, and inbox tickets after normalizing timestamps/IDs, including stale revisions, concurrent approvals, repeated clicks, and stopped `orbitd`. |
| **Slice 2 — Embedded `termd`** | Attach `orbit-ade` (`Interactive`) and `orbit-tui` (`Observer`) to the same `termd` session simultaneously. Verify `orbit-ade` holds Size Leader, `orbit-tui` never alters PTY dimensions, `orbitd` `AUTOMATIC_INPUT` defers during active typing (`draft_wait`), and closing `orbit-ade` leaves the agent running in `termd`. |
| **Wave 4 — `orbit-mobile` security** | Verify default mobile capability token can answer a Decision Card and stream `Observer` output over SSH/Tailscale, while `session.create` and unauthorized `DATA_IN` fail closed (`ERR_CODE_ROLE_FORBIDDEN`). |

---

## 7. Resolved & Open Questions

- **Resolved (`RFC 0004`):** Shared mutations live in `crates/orbit-actions` (landed on `main`), keeping `orbit-core` focused on storage/domain and giving first-party native clients (`orbit-tui`, `orbit-ade`) a clean Tier-B boundary alongside `orbit/PROTOCOL.md` Tier-A external plugins.
- **Resolved (`RFC 0005`):** Client priority order is **`orbit-tui` & live terminal plugins (Waves 1–2) → `orbit-ade` (Wave 3) → `orbit-mobile` (Wave 4)**.
- **Open (for Slice 0 kick-off):** Should Slice 0 run in parallel with late Wave 2 (`termd` stabilization) as an isolated macOS GPUI spike, or wait strictly until Wave 2 ships `termd` + `orbit-tui` Observer?
- **Open (for Wave 4):** Should `orbit-mobile` start as a responsive PWA served over Tailscale/SSH (zero app-store friction) before evaluating native Swift/Kotlin wrappers for APNs/FCM?
