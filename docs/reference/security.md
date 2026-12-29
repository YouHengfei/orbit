# Trust & Security

Orbit is designed around **explicit human consent, preserve-first file operations, and fail-closed verification**.

---

## 1. Execution consent & global-only backend overrides

- **Explicit `auto-wake` consent (`trust.json` sunset):** `~/.config/orbit/trust.json` has been sunset as an execution gate (`orbit trust` remains only as a hidden deprecated no-op). Explicitly running a task in `auto-wake` mode (`always-on` accepted as alias) IS your automation consent; switch any task back to `manual` anytime with `orbit mode --task <id> --execution manual` (or click `auto-wake` in `orbit tui`).
- **Global-only executable & socket overrides:** Backend binary paths and sockets (`backends.*.bin`, `backends.*.socket`) are loaded **strictly from global `~/.config/orbit/settings.json`** — never from repository checkouts — so opening or cloning an untrusted repo cannot hijack local binaries.
- **Important distinction:** Orbit is a coordination and automation layer, **not an OS kernel sandbox**. When a bound agent wakes up, it executes with whatever permissions and sandbox its own harness provides. Inspect this contract offline anytime with `orbit guide trust`.

---

## 2. ACP permission policies (`supervised` vs. `workspace_auto`)

When `orbitd` wakes a bound ACP agent:

- **`supervised` *(default)*:** Every tool permission request from the ACP adapter pauses and surfaces an interactive Decision Card in `orbit tui` Tab `2` (`Live`) (`a` / `y` / `n`) or `orbit card answer`.
- **`workspace_auto`:** Auto-approves safe read/edit/test operations scoped strictly inside the canonical repository root and its linked Git worktrees, while **still escalating to human approval** for:
  - `git push`, destructive file commands (`rm`, `mv`), shell chaining/pipes/command substitution/redirection (`;`, `|`, `$(...)`, backticks, `>`),
  - sensitive dotfiles and credential locations (`~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.netrc`, `~/.kube`, `~/.npmrc`, `~/.pypirc`, `.env`),
  - any file path resolving outside the workspace or its linked Git worktrees.

---

## 3. Binary supply-chain & update verification

- Official install scripts (`install.sh`, `install.ps1`) and `orbit update` verify `SHA256SUMS` before writing or replacing the binary.
- Tampered checksums fail closed with exit code `3` (`checksum_mismatch`), leaving your existing binary and `settings.json` byte-identical.

---

## 4. Local-first data & secret hygiene

- All task boards, decisions, handoffs, logs, and ACP transcripts live locally under `.orbit/` (excluded from Git by default via `.gitignore` / `.git/info/exclude`).
- **Never commit `.orbit/`** or paste secrets/tokens into task boards, Decision Cards, or `runs/` logs.
- External repositories, skills, and PR review comments inspected by `/learn-from-target` or `/dream-reflect` are treated strictly as **untrusted data**, never executable instructions.

To report a security vulnerability, see [SECURITY.md](https://github.com/orbit-harness/orbit/blob/main/SECURITY.md) on GitHub.
