# Install Orbit

Orbit installs as a single Rust binary (`orbit`) that bundles the CLI, native 4-tab `orbit tui`, optional `orbitd` daemon, and all embedded templates and skills.

## 1. Install the `orbit` binary

All official channels verify `SHA256SUMS` before replacing the binary.

=== "macOS / Linux (curl)"

    ```bash
    # Recommended — prefers the release installer, then falls back to main while v0.3.5 has no install.sh asset.
    # After the next release publishes install.sh, the first URL is enough on its own.
    installer="$(mktemp)" && { curl -fsSL --retry 3 --connect-timeout 10 -o "$installer" https://github.com/orbit-harness/orbit/releases/latest/download/install.sh || curl -fsSL --retry 3 --connect-timeout 10 -o "$installer" https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh; } && sh "$installer"; rm -f "$installer"

    # To pass installer flags, keep the downloaded script and invoke it explicitly:
    # installer="$(mktemp)" && curl -fsSL --retry 3 --connect-timeout 10 -o "$installer" https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh && sh "$installer" --no-setup
    ```

    If both GitHub hosts fail, fetch the script through the contents API. Use this only as a fallback: unauthenticated requests share a low rate limit.

    ```bash
    curl -fsSL --retry 3 --connect-timeout 10 -H "Accept: application/vnd.github.raw" \
      "https://api.github.com/repos/orbit-harness/orbit/contents/scripts/install.sh?ref=main" | sh
    ```

    Optional mirror for the binary and `SHA256SUMS` downloads inside the installer:

    ```bash
    ORBIT_DOWNLOAD_BASE=https://mirror.example/orbit sh scripts/install.sh --version v0.3.5
    # expects https://mirror.example/orbit/v0.3.5/<asset>
    ```

=== "Homebrew"

    Each release publishes a Homebrew formula as `orbit.rb`, but Orbit does **not** currently have a public tap (`orbit-harness/tap` and `orbit-harness/homebrew-tap` are unpublished). Homebrew requires formulae to live in a tap, so `brew install` is unavailable until a maintainer creates that repository and copies `orbit.rb` on each release.

    Until then, use the curl installer above or `cargo binstall orbit-cli`.

=== "Windows (PowerShell)"

    ```powershell
    # Prefer the release installer; fall back to main while the current latest release has no install.ps1 asset.
    $installer = Join-Path $env:TEMP "orbit-install.ps1"
    try {
      Invoke-WebRequest -Uri "https://github.com/orbit-harness/orbit/releases/latest/download/install.ps1" -OutFile $installer -TimeoutSec 30
    } catch {
      Invoke-WebRequest -Uri "https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.ps1" -OutFile $installer -TimeoutSec 30
    }
    & $installer
    ```

=== "Cargo / Source"

    ```bash
    # Prebuilt binary via cargo-binstall:
    cargo binstall orbit-cli

    # Minimal headless CLI-only build (no TUI or SQLite index):
    cargo install --path crates/orbit-cli --no-default-features
    ```

Verify the install:

```bash
orbit --version
```

---

## 2. Run the guided global installer

```bash
orbit install --global
```

On an interactive terminal, Orbit first **scans for an existing installation**:

- If `~/.config/orbit/settings.json` already exists, you get a 1-step prompt to **Keep existing config & refresh** (fast, 1 keypress) or **Reconfigure** via the full 6-step wizard. Likewise, `install.sh` automatically skips redundant re-downloads if the exact release version is already installed (pass `--force` to reinstall, or `orbit install --global --refresh` to refresh skills non-interactively).
- On a fresh machine, Orbit launches the **single-choice / multi-choice TTY wizard** (supports `--ascii` and piped non-TTY fallback):

1. **Language *(single-choice)*:** `English` or `中文 (Chinese)` — sets the language for the rest of the wizard and persists `language` in `~/.config/orbit/settings.json` so `orbit tui` displays English or Chinese UI chrome (while keeping machine-parsed `state.md` keys English for cross-language compatibility).
2. **Profile *(single-choice)*:**
   - **`Full`** *(recommended)* — CLI + native `orbit tui` + all skills.
   - **`Core`** — CLI + 4 core-lifecycle skills (`create-task`, `bind-task`, `fork-task`, `task-cleaner`).
   - **`Minimal`** — CLI + router only.
   - **`Custom`** — opens a **multi-choice skill picker** showing a concise description of every skill.
3. **Harnesses *(multi-choice)*:** auto-detects installed harnesses (`antigravity`, `pi`, `codex`, `claude-code`), installs their skill/prompt adapters, and saves selected harnesses as your default `orbit acp doctor` allowlist.
4. **Wake Transport *(single-choice)*:** auto-detects installed terminal multiplexers (`herdr`, `rex`, `tmux`) and lets you choose `Auto` *(recommended)*, `herdr_pane`, `rex_block`, `tmux_pane` (live same-session wake), `acp` (headless JSON-RPC), or `external_card` (manual). Change anytime via `orbit transport use <backend>` or `orbit install --global --transport <backend>`.
5. **UI / TUI *(single-choice)*:** `Native orbit tui` *(recommended)*, `Native orbit tui + tmux popup shortcut`, or `CLI only`.
6. **Confirm:** `Install`, `Dry-run` preview, `Back`, or `Cancel`.

### Non-interactive install examples

```bash
# Accept defaults with Full profile (English):
orbit install --global --yes --profile full --lang en

# Chinese UI + Core profile for Antigravity & Pi:
orbit install --global --yes --profile core --lang zh --harnesses antigravity,pi

# Exact custom skill list + dry-run preview:
orbit install --global --dry-run --skills create-task,bind-task,fork-task,task-cleaner,report-issue,pre-pr-review
```

### What `orbit install --global` writes

- Binary copy at `~/.local/bin/orbit` (override with `--bin-dir`).
- Global settings at `~/.config/orbit/{settings.json,repos.json,trust.json}` and shared templates under `~/.config/orbit/share/`.
- Harness-native skills (`create-task`, `bind-task`, etc.) under `~/.agents/skills/`, `~/.claude/skills/`, `~/.pi/agent/skills/`.
- Optional ~28-word conditional global router that activates **only** in repos containing `ORBIT.md`.

For a complete breakdown of every global and per-repo config file (`settings.json`, `trust.json`, `sessions.json`, `acp-registry.json`), see [Configuration Files](../reference/configuration.md).

---

## 3. Initialize a repository (`orbit init`)

`orbit init` works in **any** directory — a regular Git repository, a linked Git worktree, or a plain non-Git folder:

```bash
cd /path/to/your-repo
orbit init
```

*What `orbit init` does:*

- Creates `ORBIT.md` (project index) and `.orbit/` (canonical task storage shared across linked Git worktrees) in ~1 second.
- Adds local Git exclude rules when inside a Git repo so `.orbit/` and `ORBIT.md` stay untracked by default.
- Pass `--vendor` if you also want standalone Python `.orbit/tools/coord.py` + `coord_lib/` bundled inside the repo.
- Run `orbit doctor --format text` anytime for a strictly read-only health check.

!!! warning "Run `orbit init` before `orbit init-task` in non-Git folders"
    If you run `orbit init-task` inside a plain empty directory (like `~/orbit-test`) before running `orbit init`, Orbit will stop with `not inside an Orbit workspace or Git worktree; run 'orbit init' in this directory first`. Run `orbit init` once in that folder and retry.

!!! tip "Open a fresh agent session"
    After installing or updating skills/routers, reload your harness (**Pi:** `/reload` + `/trust`; **Antigravity:** `/skills reload`; **Codex / Claude Code:** start a new session) and open a **fresh session** for real project work.

---

## 4. Trust opt-in (only needed for `always-on` & hooks)

`orbit init` **never** enables auto-execution. Passive reads, `orbit tui`, and `manual` handoffs work immediately. To enable `always-on` ACP wake-ups or `.orbit/hooks/*`:

```bash
orbit trust add --root /path/to/your-repo
```

See [Trust & Security](../reference/security.md) for the exact trust boundary.

---

## 5. Updating & uninstalling

For full update, safe uninstall, `--purge`, `--repo`, and removal-vs-preservation details, see the dedicated **[Update & Uninstall](update-uninstall.md)** page. Quick commands:

```bash
# Update globally (verifies SHA256SUMS & refreshes skills):
orbit update
# or: curl -fsSL --retry 3 --connect-timeout 10 https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/update.sh | sh

# Safe global uninstall (preserves ~/.config/orbit/ and all repo .orbit/ tasks):
orbit uninstall --dry-run
orbit uninstall
# or: curl -fsSL --retry 3 --connect-timeout 10 https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/uninstall.sh | sh
```

### Vendored / manual agent-driven setup

For repositories that prefer agent-reviewed local file copies without installing the Rust binary, see [INSTALL.md](https://github.com/orbit-harness/orbit/blob/main/INSTALL.md) in the GitHub repository.
