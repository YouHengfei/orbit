//! Shared output and small CLI value parsers.

use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};

use orbit_core::v5::schema::{CardStatus, DepEdge, DepKind, SliceOutcome};
use orbit_core::{OrbitError, resolve_root};

use crate::cli::OutputFormat;

/// Resolve effective output format: explicit `--format` always wins (critical for agents
/// running inside a PTY); otherwise defaults to human-readable `Text` on an interactive TTY
/// and machine-readable `Json` when stdout is piped.
pub(crate) fn resolve_output_format(explicit: Option<OutputFormat>) -> OutputFormat {
    explicit.unwrap_or_else(|| {
        if io::stdout().is_terminal() {
            OutputFormat::Text
        } else {
            OutputFormat::Json
        }
    })
}

/// Returns `true` if raw CLI arguments explicitly requested `--format json` / `--format=json`.
pub(crate) fn cli_requested_json(args: &[String]) -> bool {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            break;
        }
        if arg.eq_ignore_ascii_case("--format=json") {
            return true;
        }
        if arg == "--format"
            && let Some(val) = iter.next()
            && val.eq_ignore_ascii_case("json")
        {
            return true;
        }
    }
    false
}

/// Format an `OrbitError` for stderr: concise human text on interactive TTY stderr unless
/// `--format json` was explicitly requested; structured JSON when piped or `--format json`.
pub(crate) fn format_cli_error(err: &OrbitError, explicit_json: bool) -> String {
    if explicit_json || !io::stderr().is_terminal() {
        err.to_json_payload().to_string()
    } else {
        format!("error: {}", err.message)
    }
}

pub(crate) fn read_text_flag(
    msg: Option<String>,
    msg_file: Option<String>,
    label: &str,
) -> Result<String, OrbitError> {
    match (msg, msg_file) {
        (Some(_), Some(_)) => Err(OrbitError::invalid(format!(
            "pass either {label} or {label}-file, not both"
        ))),
        (None, None) => Err(OrbitError::invalid(format!(
            "{label} or {label}-file is required"
        ))),
        (Some(m), None) => Ok(m),
        (None, Some(path)) => {
            let mut raw = String::new();
            if path == "-" {
                io::stdin().read_to_string(&mut raw)?;
            } else {
                let meta = fs::symlink_metadata(&path)?;
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(OrbitError::invalid(format!(
                        "{label}-file must be an existing regular non-symlink file"
                    )));
                }
                raw = fs::read_to_string(&path)?;
            }
            if let Some(stripped) = raw.strip_suffix("\r\n") {
                Ok(stripped.to_string())
            } else if let Some(stripped) = raw.strip_suffix('\n') {
                Ok(stripped.to_string())
            } else {
                Ok(raw)
            }
        }
    }
}

pub(crate) fn parse_dep_edge(raw: &str) -> Result<DepEdge, OrbitError> {
    let (target, kind_str) = match raw.split_once(':') {
        Some((t, k)) => (t.trim(), k.trim()),
        None => (raw.trim(), "blocks"),
    };
    let kind = match kind_str {
        "blocks" => DepKind::Blocks,
        "discovered-from" | "discovered_from" => DepKind::DiscoveredFrom,
        "parent-child" | "parent_child" => DepKind::ParentChild,
        other => {
            return Err(OrbitError::invalid(format!(
                "invalid dependency kind '{other}'; expected blocks, discovered-from, or parent-child"
            )));
        }
    };
    Ok(DepEdge {
        target_id: target.to_string(),
        kind,
    })
}

pub(crate) fn parse_outcome(raw: &str) -> Result<SliceOutcome, OrbitError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "succeeded" => Ok(SliceOutcome::Succeeded),
        "failed" => Ok(SliceOutcome::Failed),
        "blocked" => Ok(SliceOutcome::Blocked),
        other => Err(OrbitError::invalid(format!(
            "invalid slice outcome '{other}'; expected succeeded, failed, or blocked"
        ))),
    }
}

pub(crate) fn parse_card_status(raw: &str) -> Result<CardStatus, OrbitError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "answered" => Ok(CardStatus::Answered),
        "dismissed" => Ok(CardStatus::Dismissed),
        "expired" => Ok(CardStatus::Expired),
        other => Err(OrbitError::invalid(format!(
            "invalid card status '{other}'; expected answered, dismissed, or expired"
        ))),
    }
}

pub(crate) fn print_json<T: serde::Serialize>(val: &T) -> Result<(), OrbitError> {
    println!(
        "{}",
        serde_json::to_string(val).map_err(|e| OrbitError::invalid(e.to_string()))?
    );
    Ok(())
}

pub(crate) fn find_initialized_orbit_root(explicit_root: Option<&Path>) -> Option<PathBuf> {
    let candidate = resolve_root(explicit_root, None).ok()?;
    if candidate.join("ORBIT.md").is_file() || candidate.join(".orbit").is_dir() {
        Some(candidate)
    } else {
        None
    }
}
