# Agent hook / extension adapters (`orbit/adapters/hooks/`)

Embedded, non-destructive seat runtime status adapters installed by `orbit install --global`
(respecting `enable_agent_hooks`, default `true`, opt out with `--no-hooks`) and removed cleanly
by `orbit uninstall`. Every adapter reports into the single Rust SSOT subcommand
`orbit hook report --harness <id> --pid <pid>` (stdin JSON payload).

- [pi/orbit-seat-status.ts](pi/orbit-seat-status.ts): managed Pi extension file at
  `~/.pi/agent/extensions/orbit-seat-status.ts`.
- [opencode/orbit-seat-status.js](opencode/orbit-seat-status.js): managed OpenCode plugin file at
  `~/.config/opencode/plugins/orbit-seat-status.js`.
- Antigravity (`agy`): keyed upsert of the `"orbit-seat-status"` top-level key in
  `~/.gemini/config/hooks.json` (always prints `{}` on fallback).
- Codex CLI: marker-scoped hook array merge in `~/.codex/hooks.json`; `~/.codex/config.toml` is
  inspected read-only and never rewritten.
- Claude Code: marker-scoped `hooks.<Event>` array merge in `~/.claude/settings.json`; all other
  top-level keys and Herdr/Orca/user hooks are left untouched.

Shared JSON files use corrupt-JSON fail-safe skipping, skip-if-unchanged detection and atomic
temp+`sync_all`+rename writes. See `docs/reference/harnesses.md` for the full behaviour matrix.
