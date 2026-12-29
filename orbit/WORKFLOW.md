# Task-local workflow

Read on demand for create/close, stage changes, claims, compaction, publish. Paths are workspace-relative unless `ORBIT.md` sets another root.

## 1. Tasks and selective loading

- **Select:** Explicit task wins; else keep current. If unclear, offer matches, `snake_case` ID (≤64 chars), or discussion-only; never infer by recency.
- **Load selectively:** Read `tasks/<id>/state.md` and active `stages/NN_*.md` on entry; `runs/`, prior stages, `README.md`, `history.md`, `shared/` on demand—never bulk-scan.
- **Create / fork:** After approval, run `init-task` or `fork-task`/`/fork-task` (origin untouched). Bind task/role/session; reconfirm and re-read `WORKFLOW.md` after `/compact` or layout updates.

## 2. Roles, plans and acceptance

- **Modes & roles:** `cowork` (default: `orbit role list` — built-ins + 4-layer `ROLE.md`, multi-seat `<role>:<slot>` via `--slot`) or `solo` (end-to-end single session; uses claims). States: `ready`, `running`, `blocked`, `review`, `done`, `cancelled`; single `Next` owner; harness-agnostic.
- **Planner:** Assume Executor is a weaker/faster model with narrower comprehension: Planner owns scope, design, core/complex implementation, and plans (revision, prerequisites, steps, scope, checks, evidence, stop/cleanup). Small/solo tasks skip stages.
- **Acceptance gate:** Before marking a coding task `ready`, Planner supplies an existing test command or new tests for critical/negative cases (prerequisites + expected) and confirms they fail for the intended reason on broken baseline where practical (else note limit). Exploration uses a bounded experiment+evidence.
- **Executor / Review:** Executor owns delegated slices (`--write-scope`), tests, regressions, `runs/`; must not weaken checks without Planner approval. Stop/replan on invalidating findings. Planner treats Executor conclusions with reservation and independently verifies actual code diffs, assertions, raw outputs—Passing tests alone do not establish acceptance. Reviewer/custom roles optional.
- **Handoff, notify & retire:** `handoff --to <seat>` transfers `Next` (sole completion barrier—never infer done from files/commits; stale `rev` wakes are no-ops). `notify --to <seat>` wakes without changing `Next`; `seat retire` safely retires seats.

## 3. Writing, deliverables and records

- **Layout:** `ORBIT.md`, `.orbit/shared/{README.md,scripts/,baselines/}`, `.orbit/tasks/README.md`, `.orbit/tasks/<id>/{README.md,state.md,history.md,stages/NN_*.md,assets/,runs/<run_id>/}`, `.orbit/.locks/` (ignored via `/.orbit/`). Never rename IDs or copy plans to `state.md`. Put task-local durable drafts/reports in `assets/` (protected from `/task-cleaner`); put tracked project deliverables in the repo.
- **Path parity:** Multi-stage tasks (past `single_stage`) write `stages/NN_*.md` and reconcile `tasks/<id>/README.md` at stage boundaries (even if Planner executes); mirror cited `runs/` paths there.
- **History & transitions:** Bottom is latest (`YYYY-MM-DD HH:MM`); never re-sort/invent times. Set `State: running` (`handoff --state running`) at start, transitioning on finish. Log approved choices via `decide` (`--kind correction` on overrides) or `handoff --decision`—never skip `decide`. Run `handoff` after verified edits, stage changes or commits (incl. `solo`/plans); skip pure Q&A.

## 4. Parallel work and claims

- **Stay in the current checkout by default** for one task; isolate concurrent tasks via one worktree + branch (`--worktree`/`worktree add --task`, shared by seats; confirm path; editable `.venv` unisolated; remove at closure) and `--write-scope`.
- Scope ≠ ownership: map `shared/README.md`, claim via `orbit` (`--pid`/`--ttl`), release on stop. Promote assets to `shared/` and register. Never kill jobs or steal claims.

## 5. Git, closure and gates

- **Local-first Git:** Checkpoint locally; commit before runs or save patch+env. Never commit secrets, `.orbit/`, or Stage/Slice/1A labels in commit/PR msgs. Before push: freeze writers, backup refs, review, validate, ask user.
- **Closure & cleanup:** Reconcile `tasks/<id>/README.md`, release claims/jobs, run `close-task`. Explicit cleanup (`/task-cleaner`; project-wide needs approval); `compact-task` archives >15 handoffs / >20 decisions.
- **Human gates:** Ask on ambiguity, scope/acceptance/ownership conflicts, cleanup, acceptance, push. Rule edits: proposal → approval → merge → check.
