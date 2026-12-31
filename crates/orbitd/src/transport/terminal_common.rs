//! Shared terminal readiness & verified-delivery helpers for interactive terminal wake
//! transports (`tmux_pane`, `herdr_pane`, `rex_block`) (RFC 0006 PR 5).
//!
//! Each backend keeps its own IPC/CLI metadata probes and payload keys; this module unifies
//! the identical 5-layer screen-signal evaluation, 2-sample stability comparison, and
//! send/verify-Enter flow while preserving every wake delay, payload key, and rejection detail.

use std::future::Future;
use std::time::Duration;

use orbit_core::v5::acp_catalog::is_known_harness_id;
use serde_json::Value;

use crate::transport::osc::{
    OscPromptState, has_interactive_modal_prompt, has_tui_busy_indicator,
    has_unsent_draft_for_harness, normalize_screen_for_stability, parse_osc_prompt_state,
    prompt_contains_unsent_text,
};
use crate::transport::{
    DeliveryReceipt, DeliveryStatus, ReadinessReport, ReadinessState, TransportKind,
    truncate_single_line,
};

/// Returns true when the seat's declared harness resolves to Codex CLI.
pub fn is_codex_harness(harness: Option<&str>) -> bool {
    harness
        .and_then(orbit_core::v5::acp_catalog::canonicalize_harness_id)
        .as_deref()
        == Some("codex")
}

/// Returns true when the seat's declared harness is a known interactive agent CLI
/// (meaning dropping back to a bare shell like `zsh` or `bash` indicates the agent exited).
pub fn is_known_agent_harness(harness: Option<&str>) -> bool {
    let Some(h) = harness.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    is_known_harness_id(h)
}

/// Returns true when `pane_current_command` is a bare interactive shell rather than an agent.
pub fn is_bare_shell_command(cmd: &str) -> bool {
    let base = cmd
        .trim()
        .trim_start_matches('-')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        base.strip_suffix(".exe").unwrap_or(&base),
        "sh" | "bash"
            | "zsh"
            | "fish"
            | "dash"
            | "ksh"
            | "csh"
            | "tcsh"
            | "nu"
            | "pwsh"
            | "powershell"
    )
}

/// Inspect only argv[0] (and script target for runtime wrappers like node/bun/env).
/// Tool arguments under bare shells or `orbit` are never matched as harness processes.
#[cfg(any(unix, test))]
fn parse_ps_table(table: &str, root: u32, harness: Option<&str>) -> Option<u32> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let mut children = HashMap::<u32, Vec<_>>::new();
    for row in table.lines() {
        let mut cols = row.split_whitespace();
        let (Some(pid), Some(parent), Some(argv0)) = (
            cols.next().and_then(|s| s.parse::<u32>().ok()),
            cols.next().and_then(|s| s.parse::<u32>().ok()),
            cols.next(),
        ) else {
            continue;
        };
        let arg1 = cols.next().unwrap_or("");
        let arg2 = cols.next().unwrap_or("");
        children
            .entry(parent)
            .or_default()
            .push((pid, argv0, arg1, arg2));
    }
    let mut queue = VecDeque::from([root]);
    let mut seen = HashSet::from([root]);
    while let Some(parent) = queue.pop_front() {
        for (pid, argv0, arg1, arg2) in children.remove(&parent).unwrap_or_default() {
            if pid == 0 || !seen.insert(pid) {
                continue;
            }
            queue.push_back(pid);
            let base = argv0
                .trim_start_matches('-')
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let base = base.strip_suffix(".exe").unwrap_or(&base);
            if is_bare_shell_command(argv0) || matches!(base, "orbit" | "orbitd") {
                continue;
            }
            let mut candidates = vec![argv0];
            if matches!(base, "node" | "bun" | "deno" | "python" | "python3") && !arg1.is_empty() {
                candidates.push(arg1);
            } else if base == "env" {
                if !arg1.is_empty() {
                    candidates.push(arg1);
                }
                if !arg2.is_empty() {
                    candidates.push(arg2);
                }
            }
            if foreground_matches_harness(&candidates, harness) {
                return Some(pid);
            }
        }
    }
    None
}

#[cfg(unix)]
pub fn find_descendant_agent_pid(root_pid: u32, harness: Option<&str>) -> Option<u32> {
    if root_pid == 0 {
        return None;
    }
    let out = std::process::Command::new("ps")
        .args(["-ww", "-eo", "pid=,ppid=,args="])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_ps_table(&String::from_utf8_lossy(&out.stdout), root_pid, harness)
}
#[cfg(not(unix))]
pub fn find_descendant_agent_pid(_: u32, _: Option<&str>) -> Option<u32> {
    None
}

/// Returns true when at least one foreground command candidate represents a live agent process
/// matching `harness` (or any non-shell process when `harness` is unspecified).
pub fn foreground_matches_harness(cmds: &[&str], harness: Option<&str>) -> bool {
    let bases: Vec<String> = cmds
        .iter()
        .filter_map(|raw| {
            let trimmed = raw.trim().trim_start_matches('-');
            let base = trimmed.rsplit('/').next().unwrap_or("").trim();
            (!base.is_empty()).then(|| base.to_ascii_lowercase())
        })
        .collect();
    if bases.is_empty()
        || bases
            .iter()
            .all(|b| is_bare_shell_command(b) || b == "login")
    {
        return false;
    }
    let Some(raw_harness) = harness.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let canonical = orbit_core::v5::acp_catalog::canonicalize_harness_id(raw_harness)
        .unwrap_or_else(|| raw_harness.to_ascii_lowercase());
    let matches_token = |base: &str, tok: &str| -> bool {
        base == tok || base.starts_with(&format!("{tok}.")) || base.starts_with(&format!("{tok}-"))
    };
    bases.iter().any(|base| {
        if is_bare_shell_command(base) || base == "login" {
            return false;
        }
        match canonical.as_str() {
            "pi" => matches_token(base, "pi") || matches_token(base, "node"),
            "antigravity" => matches_token(base, "agy") || matches_token(base, "antigravity"),
            "codex" => matches_token(base, "codex") || matches_token(base, "node"),
            "claude-code" => {
                matches_token(base, "claude")
                    || matches_token(base, "claude-code")
                    || matches_token(base, "node")
            }
            "opencode" => {
                matches_token(base, "opencode")
                    || matches_token(base, "bun")
                    || matches_token(base, "node")
            }
            other => matches_token(base, other),
        }
    })
}

/// Read a bounded millisecond delay/duration override from an environment variable.
pub fn env_ms(var: &str, default_ms: u64, max_ms: u64) -> u64 {
    std::env::var(var)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default_ms)
        .min(max_ms)
}

/// Five-layer screen-text readiness signals (OSC 7501/7577 + interactive modal + draft + TUI busy).
#[derive(Debug, Clone)]
pub struct ScreenSignals {
    pub osc: OscPromptState,
    pub modal: bool,
    pub draft: bool,
    pub busy: bool,
}

impl ScreenSignals {
    pub fn any_blocking(&self) -> bool {
        self.modal || self.draft || self.busy
    }
}

/// Evaluate Layer 1/2 screen signals from a captured pane/screen text using the seat harness.
pub fn evaluate_screen_signals(text: &str, harness: Option<&str>) -> ScreenSignals {
    let osc = parse_osc_prompt_state(text);
    let modal = has_interactive_modal_prompt(text);
    let draft = osc.draft_non_empty
        || (!osc.has_explicit_empty_draft() && has_unsent_draft_for_harness(text, harness));
    let busy = osc.is_busy_or_blocked() || has_tui_busy_indicator(text);
    ScreenSignals {
        osc,
        modal,
        draft,
        busy,
    }
}

/// Result of the 2-sample screen-stability comparison when a wake must stay deferred.
#[derive(Debug, Clone)]
pub struct StabilityDeferral {
    pub streaming: bool,
    pub signals: ScreenSignals,
}

/// Layer 3/4/5: 2-sample screen stability check. Sleeps `stability_ms`, re-captures via
/// `recapture`, and returns `Some(StabilityDeferral)` when the second sample still shows
/// blocking signals or its normalized screen differs from the first sample.
pub async fn check_screen_stability<F, Fut>(
    first_text: &str,
    harness: Option<&str>,
    stability_ms: u64,
    recapture: F,
) -> Option<StabilityDeferral>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let first_norm = normalize_screen_for_stability(first_text);
    tokio::time::sleep(Duration::from_millis(stability_ms)).await;
    let second_text = recapture().await?;
    let signals = evaluate_screen_signals(&second_text, harness);
    let second_norm = normalize_screen_for_stability(&second_text);
    let streaming = second_norm != first_norm;
    if signals.any_blocking() || streaming {
        Some(StabilityDeferral { streaming, signals })
    } else {
        None
    }
}

/// Format the standard Layer 1/2 deferral detail string (unchanged per-backend wording).
pub fn deferred_detail(backend: &str, label: &str, signals: &ScreenSignals) -> String {
    format!(
        "draft_wait deferred {backend} injection on {label} (modal_prompt={}, draft_non_empty={}, busy={})",
        signals.modal, signals.draft, signals.busy
    )
}

/// Format the standard stability-check deferral detail string (unchanged wording).
pub fn stability_deferred_detail(
    backend: &str,
    label: &str,
    deferral: &StabilityDeferral,
) -> String {
    format!(
        "draft_wait deferred {backend} injection on {label} (pane_streaming={}, modal_prompt={}, draft_non_empty={}, busy={})",
        deferral.streaming, deferral.signals.modal, deferral.signals.draft, deferral.signals.busy
    )
}

/// Convert a non-Ready readiness report into the backend's `DeliveryReceipt`.
pub fn unready_receipt(transport: TransportKind, readiness: ReadinessReport) -> DeliveryReceipt {
    match readiness.state {
        ReadinessState::Ready => DeliveryReceipt {
            transport,
            status: DeliveryStatus::Delivered,
            detail: readiness.detail,
            response_payload: readiness.payload,
        },
        ReadinessState::Deferred => DeliveryReceipt {
            transport,
            status: DeliveryStatus::DraftWaitDeferred,
            detail: readiness.detail,
            response_payload: readiness.payload,
        },
        ReadinessState::FailedClosed { reason } => DeliveryReceipt {
            transport,
            status: DeliveryStatus::FailedClosed {
                reason,
                detail: readiness.detail.clone(),
            },
            detail: readiness.detail,
            response_payload: readiness.payload,
        },
    }
}

/// Outcome of a backend send/write invocation.
pub enum SendOutcome {
    Ok,
    NonZero(String),
    SpawnErr(String),
}

impl SendOutcome {
    pub fn from_result(result: Result<std::process::Output, String>) -> Self {
        match result {
            Ok(out) if out.status.success() => Self::Ok,
            Ok(out) => Self::NonZero(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(e) => Self::SpawnErr(e),
        }
    }
}

/// Backend-specific labels/error text for [`deliver_with_verify`].
pub struct VerifiedDeliverySpec<'a> {
    pub transport: TransportKind,
    pub label: String,
    pub literal_fail_prefix: &'a str,
    pub literal_fail_detail: &'a str,
    pub enter_fail_prefix: &'a str,
    pub enter_fail_detail: &'a str,
    pub submit_delay_ms: u64,
    pub codex: bool,
    pub verify_delay_ms: u64,
    pub default_payload: Value,
}

/// Shared verified delivery flow:
/// send literal prompt → optional submit settle delay → send Enter → optional verify delay →
/// retry Enter only while a fresh capture proves the prompt is still unsent.
pub async fn deliver_with_verify<FS, FSFut, FE, FEFut, FC, FCFut>(
    spec: VerifiedDeliverySpec<'_>,
    prompt_text: &str,
    task_id: &str,
    readiness: ReadinessReport,
    send_literal: FS,
    mut send_enter: FE,
    mut verify_capture: FC,
) -> DeliveryReceipt
where
    FS: FnOnce(String) -> FSFut,
    FSFut: Future<Output = SendOutcome>,
    FE: FnMut() -> FEFut,
    FEFut: Future<Output = SendOutcome>,
    FC: FnMut() -> FCFut,
    FCFut: Future<Output = Option<String>>,
{
    let safe_prompt = truncate_single_line(prompt_text, 280);
    match send_literal(safe_prompt).await {
        SendOutcome::Ok => {}
        SendOutcome::NonZero(stderr) => {
            return DeliveryReceipt {
                transport: spec.transport,
                status: DeliveryStatus::TransportError(format!(
                    "{}: {stderr}",
                    spec.literal_fail_prefix
                )),
                detail: spec.literal_fail_detail.to_string(),
                response_payload: None,
            };
        }
        SendOutcome::SpawnErr(e) => {
            return DeliveryReceipt {
                transport: spec.transport,
                status: DeliveryStatus::TransportError(e.clone()),
                detail: e,
                response_payload: None,
            };
        }
    }

    if spec.submit_delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(spec.submit_delay_ms)).await;
    }

    match send_enter().await {
        SendOutcome::Ok => {}
        SendOutcome::NonZero(stderr) => {
            return DeliveryReceipt {
                transport: spec.transport,
                status: DeliveryStatus::TransportError(format!(
                    "{}: {stderr}",
                    spec.enter_fail_prefix
                )),
                detail: spec.enter_fail_detail.to_string(),
                response_payload: None,
            };
        }
        SendOutcome::SpawnErr(e) => {
            return DeliveryReceipt {
                transport: spec.transport,
                status: DeliveryStatus::TransportError(e.clone()),
                detail: e,
                response_payload: None,
            };
        }
    }

    // Codex can absorb the first Enter into a paste burst. Never resend literal text.
    let mut retries = 0;
    if spec.verify_delay_ms > 0 {
        let wake_prefix = if prompt_text.trim_start().starts_with("[Orbit notify") {
            format!("[Orbit notify task={task_id}")
        } else {
            format!("[Orbit wake task={task_id}")
        };
        for _ in 0..if spec.codex { 2 } else { 1 } {
            tokio::time::sleep(Duration::from_millis(spec.verify_delay_ms)).await;
            if !verify_capture()
                .await
                .is_some_and(|text| prompt_contains_unsent_text(&text, &wake_prefix))
            {
                break;
            }
            retries += 1;
            if !matches!(send_enter().await, SendOutcome::Ok) {
                break;
            }
        }
    }
    let enter_retried = retries > 0;
    let mut payload = readiness.payload.unwrap_or(spec.default_payload);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "enter_retried".to_string(),
            serde_json::json!(enter_retried),
        );
    }
    DeliveryReceipt {
        transport: spec.transport,
        status: DeliveryStatus::Delivered,
        detail: if enter_retried {
            format!(
                "{} verified clean draft_wait and injected wake prompt (retried Enter {})",
                spec.label,
                if retries == 1 { "once" } else { "twice" }
            )
        } else {
            format!(
                "{} verified clean draft_wait and injected wake prompt",
                spec.label
            )
        },
        response_payload: Some(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn shell_tools_and_descendant_search() {
        for cmd in [
            "powershell",
            "powershell.exe",
            "pwsh",
            "pwsh.exe",
            r"C:\Windows\PowerShell.EXE",
        ] {
            assert!(is_bare_shell_command(cmd));
        }
        let table = "1 0 -zsh\n2 1 /opt/homebrew/bin/node /Users/dev/.pi/agent/bin/pi\n3 2 bash -c pi\n4 0 zsh\n5 4 orbit hook report --harness pi\n6 4 bash -c node\n7 4 zsh\n8 7 sh\n9 0 zsh\n10 9 orbit run --task demo -- pi\n11 10 pi\n12 0 zsh\n13 12 /usr/bin/env node /opt/bin/claude";
        assert_eq!(parse_ps_table(table, 1, Some("pi")), Some(2));
        assert_eq!(parse_ps_table(table, 4, Some("pi")), None);
        assert_eq!(parse_ps_table(table, 4, None), None);
        assert_eq!(parse_ps_table(table, 9, Some("pi")), Some(11));
        assert_eq!(parse_ps_table(table, 12, Some("claude-code")), Some(13));
        assert_eq!(
            parse_ps_table("1 2 zsh\n2 1 sh\n3 2 node /bin/pi", 1, Some("pi")),
            Some(3)
        );
        assert_eq!(find_descendant_agent_pid(0, None), None);
    }
    #[tokio::test]
    async fn codex_rechecks_each_enter_and_never_retypes() {
        for stuck in 0..=3 {
            let literals = Cell::new(0);
            let enters = Cell::new(0);
            let captures = Cell::new(0);
            let spec = VerifiedDeliverySpec {
                transport: TransportKind::TmuxPane,
                label: "test".into(),
                literal_fail_prefix: "",
                literal_fail_detail: "",
                enter_fail_prefix: "",
                enter_fail_detail: "",
                submit_delay_ms: 0,
                verify_delay_ms: 1,
                codex: true,
                default_payload: Value::Null,
            };
            let ready = ReadinessReport {
                state: ReadinessState::Ready,
                detail: String::new(),
                payload: None,
            };
            let receipt=deliver_with_verify(spec,"[Orbit wake task=test role=executor]","test",ready,
            |_|async{literals.set(literals.get()+1);SendOutcome::Ok},
            ||async{enters.set(enters.get()+1);SendOutcome::Ok},
            ||async{
                captures.set(captures.get()+1);
                Some(if captures.get()<=stuck {"› [Orbit wake task=test role=executor]\n  wrapped text\n← for agents · ? for shortcuts"}else{"› Ask Codex to do anything"}.into())
            }).await;
            assert_eq!(receipt.status, DeliveryStatus::Delivered);
            assert_eq!(literals.get(), 1);
            assert_eq!(enters.get(), 1 + stuck.min(2));
            assert_eq!(captures.get(), (stuck + 1).min(2));
        }
    }
}
