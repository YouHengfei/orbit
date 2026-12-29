# ORBIT — project entry point

An index, not a global current task.
- Root: <canonical-root>
- Workflow: `.orbit/WORKFLOW.md` (read on create/close/claim/publish)
- Helper: `orbit` CLI when installed (vendored fallback: `python3 .orbit/tools/coord.py`; usage: `.orbit/tools/README.md`)
- Shared claims, scripts & baselines: `.orbit/shared/README.md`
- Task workspaces & closed archive: `.orbit/tasks/README.md`

## Project context

- Authoritative docs: (verified paths; rules stay in owning docs)
- Checks: (verified commands; listing does not mean passing)
- Shared harnesses & namespaces: (see `.orbit/shared/README.md`)
- Local constraints: (exceptions or pointers; no secrets)

## Roles

- Registry: `orbit role list` (built-ins: `planner`/`executor`/`reviewer`/`tracker`/`solo`; 4-layer `ROLE.md`, harness-agnostic).
- Planner owns scope, plans, core code & acceptance checks before handoff (assume Executor may be a weaker/faster model; treat conclusions with reservation, independently verify actual diffs).

Each task lives under `.orbit/tasks/<task_id>/{README.md,state.md,stages/,assets/,runs/}`.

## Active task index

| Added | Task ID | Purpose | State board |
|---|---|---|---|

Append on creation; `close-task` archives to `.orbit/tasks/README.md`.
Live status and participants belong only in `state.md`.

## Setup provenance

- Source revision, harness(es), installed asset paths: <setup-provenance>
- Existing installs: preserve first; migration needs a paused-writer window.
