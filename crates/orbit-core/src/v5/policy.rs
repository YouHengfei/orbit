//! Execution policy (`manual` vs. `always-on`) and `max_hops` / `restart_limit`
//! loop breakers.
//!
//! Security note:
//! `~/.config/orbit/trust.json` has been sunset as an `always-on` execution gate:
//! explicitly selecting `always-on` mode on a local task IS the user's consent, while
//! executable/socket path overrides (`backends.*.bin` / `backends.*.socket`) are restricted
//! strictly to global `~/.config/orbit/settings.json` (never read from repo checkouts).
//! Orbit is NOT an OS kernel sandbox for agent shell execution.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::OrbitError;
use crate::root::{strip_windows_verbatim_prefix, validate_canonical_root};
use crate::v5::schema::{ExecutionMode, LivenessState, RoleSeat, TaskStateV5, WorkState};
use crate::v5::{evaluate_pid_liveness, now_rfc3339};

pub const TRUST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustEntry {
    pub root: String,
    pub trusted_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustRegistry {
    pub schema_version: u32,
    pub trusted_roots: Vec<TrustEntry>,
}

impl Default for TrustRegistry {
    fn default() -> Self {
        Self {
            schema_version: TRUST_SCHEMA_VERSION,
            trusted_roots: Vec::new(),
        }
    }
}

/// Resolve `~/.config/orbit/trust.json` consistently with `OrbitGlobalPaths`:
/// `ORBIT_TRUST_FILE` > `ORBIT_CONFIG_DIR` > `XDG_CONFIG_HOME` > `ORBIT_HOME` > `HOME` > `USERPROFILE` > temp fallback.
pub fn resolve_trust_file_path() -> PathBuf {
    resolve_trust_file_path_from(|key| std::env::var(key).ok())
}

fn resolve_trust_file_path_from<F>(get_env: F) -> PathBuf
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(explicit) = get_env("ORBIT_TRUST_FILE") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Some(cfg_dir) = get_env("ORBIT_CONFIG_DIR") {
        let trimmed = cfg_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("trust.json");
        }
    }
    if let Some(xdg) = get_env("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("orbit").join("trust.json");
        }
    }
    for home_var in ["ORBIT_HOME", "HOME", "USERPROFILE"] {
        if let Some(home) = get_env(home_var) {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join(".config")
                    .join("orbit")
                    .join("trust.json");
            }
        }
    }
    std::env::temp_dir().join("orbit-config").join("trust.json")
}

/// Strictly read-only load of the trust registry (returns empty registry if absent).
pub fn load_trust_registry(explicit_path: Option<&Path>) -> Result<TrustRegistry, OrbitError> {
    let path = match explicit_path {
        Some(p) => p.to_path_buf(),
        None => resolve_trust_file_path(),
    };
    if !path.exists() {
        return Ok(TrustRegistry::default());
    }
    let meta = fs::symlink_metadata(&path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(OrbitError::invalid(
            "trust.json must be a regular non-symlink file",
        ));
    }
    let bytes = fs::read(&path)?;
    serde_json::from_slice(&bytes)
        .map_err(|e| OrbitError::invalid(format!("corrupt trust.json: {e}")))
}

pub fn save_trust_registry(
    registry: &TrustRegistry,
    explicit_path: Option<&Path>,
) -> Result<PathBuf, OrbitError> {
    let path = match explicit_path {
        Some(p) => p.to_path_buf(),
        None => resolve_trust_file_path(),
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = path
        .parent()
        .ok_or_else(|| OrbitError::invalid("invalid trust.json path"))?;
    let tmp = parent.join(format!(".trust.json.tmp.{}", std::process::id()));
    let bytes = serde_json::to_vec_pretty(registry)
        .map_err(|e| OrbitError::invalid(format!("serialize trust.json: {e}")))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn is_root_trusted(root: &Path, explicit_path: Option<&Path>) -> Result<bool, OrbitError> {
    let canonical = validate_canonical_root(root)?;
    let canon_key = strip_windows_verbatim_prefix(&canonical.to_string_lossy());
    let reg = load_trust_registry(explicit_path)?;
    Ok(reg
        .trusted_roots
        .iter()
        .any(|e| strip_windows_verbatim_prefix(&e.root) == canon_key))
}

pub fn trust_root(
    root: &Path,
    note: Option<String>,
    explicit_path: Option<&Path>,
) -> Result<TrustRegistry, OrbitError> {
    let canonical = validate_canonical_root(root)?;
    let canon_str = strip_windows_verbatim_prefix(&canonical.to_string_lossy());
    let mut reg = load_trust_registry(explicit_path)?;
    if let Some(existing) = reg
        .trusted_roots
        .iter_mut()
        .find(|e| strip_windows_verbatim_prefix(&e.root) == canon_str)
    {
        existing.root = canon_str;
        existing.trusted_at = now_rfc3339();
        if note.is_some() {
            existing.note = note;
        }
    } else {
        reg.trusted_roots.push(TrustEntry {
            root: canon_str,
            trusted_at: now_rfc3339(),
            note,
        });
        reg.trusted_roots.sort_by(|a, b| a.root.cmp(&b.root));
    }
    save_trust_registry(&reg, explicit_path)?;
    Ok(reg)
}

pub fn untrust_root(
    root: &Path,
    explicit_path: Option<&Path>,
) -> Result<TrustRegistry, OrbitError> {
    let canonical = validate_canonical_root(root)?;
    let canon_key = strip_windows_verbatim_prefix(&canonical.to_string_lossy());
    let mut reg = load_trust_registry(explicit_path)?;
    reg.trusted_roots
        .retain(|e| strip_windows_verbatim_prefix(&e.root) != canon_key);
    save_trust_registry(&reg, explicit_path)?;
    Ok(reg)
}

/// Deprecated compatibility helper: `trust.json` gating has been sunset in favor of
/// explicit `always-on` mode selection and global-only executable path configuration.
pub fn require_trusted_for_automation(
    root: &Path,
    _explicit_path: Option<&Path>,
) -> Result<(), OrbitError> {
    let _ = validate_canonical_root(root)?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum WakeDecision {
    SkipManual,
    Enqueue {
        target_role: String,
        seat: RoleSeat,
    },
    HumanGateCard {
        reason_code: &'static str,
        title: String,
        prompt: String,
        block_task: bool,
    },
}

/// Evaluate whether `orbit handoff --wake` may enqueue a wake for `target_role`.
///
/// Strict fail-closed invariants:
/// - NEVER authorizes spawning a new agent.
/// - Unbound, `exited`, or `unverifiable` seats route cleanly to a Human Attention Decision Card.
/// - Exceeding `max_hops` routes cleanly to `blocked` + Human Gate Decision Card.
pub fn evaluate_wake_policy(
    state: &TaskStateV5,
    target_role: &str,
    _trusted: bool,
) -> WakeDecision {
    if state.execution_mode == ExecutionMode::Manual {
        return WakeDecision::SkipManual;
    }
    if state.state == WorkState::Blocked || state.state.is_terminal() {
        return WakeDecision::HumanGateCard {
            reason_code: "human_gate_state",
            title: format!("Task in {} state — wake paused", state.state.as_str()),
            prompt: "Resolve the human gate or unblock the task before waking the next role."
                .to_string(),
            block_task: false,
        };
    }
    if state.hop_count >= state.max_hops {
        return WakeDecision::HumanGateCard {
            reason_code: "max_hops_exceeded",
            title: format!("Max hops reached ({}/{})", state.hop_count, state.max_hops),
            prompt: format!(
                "Automatic handoff loop paused before waking '{target_role}'. Review progress and approve continuing."
            ),
            block_task: true,
        };
    }

    // Resolve exact `seat_key` first (e.g. `executor:backend`), then unambiguous base `role`
    // across bound seats (preferring a sole live seat when stale/exited seats also exist).
    // Ambiguous base role with >=2 live seats fails closed with a HumanGateCard (`role_ambiguous`).
    let effective_liveness = |s: &RoleSeat| {
        if s.pid.is_some() {
            evaluate_pid_liveness(s.pid, s.host.as_deref())
        } else {
            s.liveness
        }
    };
    let seat: &RoleSeat = if let Some(exact) = state.seats.get(target_role) {
        exact
    } else if !target_role.contains(':') {
        let matches: Vec<(&String, &RoleSeat)> = state
            .seats
            .iter()
            .filter(|(_, s)| s.role == target_role)
            .collect();
        match matches.as_slice() {
            [] => {
                return WakeDecision::HumanGateCard {
                    reason_code: "role_unbound",
                    title: format!("Role '{target_role}' is unbound"),
                    prompt: format!(
                        "Bind a human session with `/bind-task {} {target_role}` or `orbit bind` (Orbit never auto-spawns agents).",
                        state.task_id
                    ),
                    block_task: false,
                };
            }
            [(_, only)] => only,
            many => {
                let live_matches: Vec<(&String, &RoleSeat)> = many
                    .iter()
                    .copied()
                    .filter(|(_, s)| effective_liveness(s) == LivenessState::Live)
                    .collect();
                match live_matches.as_slice() {
                    [(_, only_live)] => only_live,
                    [] => {
                        let seat_keys: Vec<&str> = many.iter().map(|(k, _)| k.as_str()).collect();
                        return WakeDecision::HumanGateCard {
                            reason_code: "role_ambiguous",
                            title: format!("Role '{target_role}' has multiple non-live seats"),
                            prompt: format!(
                                "No single live seat found for '{target_role}'; target an explicit seat key or rebind: {}",
                                seat_keys.join(", ")
                            ),
                            block_task: false,
                        };
                    }
                    live_many => {
                        let seat_keys: Vec<&str> =
                            live_many.iter().map(|(k, _)| k.as_str()).collect();
                        return WakeDecision::HumanGateCard {
                            reason_code: "role_ambiguous",
                            title: format!("Role '{target_role}' has multiple live seats"),
                            prompt: format!(
                                "Target an explicit seat key instead of bare '{target_role}': {}",
                                seat_keys.join(", ")
                            ),
                            block_task: false,
                        };
                    }
                }
            }
        }
    } else {
        return WakeDecision::HumanGateCard {
            reason_code: "role_unbound",
            title: format!("Seat '{target_role}' is unbound"),
            prompt: format!(
                "Bind a human session with `orbit bind --task {} --role {}` (Orbit never auto-spawns agents).",
                state.task_id, target_role
            ),
            block_task: false,
        };
    };

    let live_state = if seat.pid.is_some() {
        evaluate_pid_liveness(seat.pid, seat.host.as_deref())
    } else {
        seat.liveness
    };

    match live_state {
        LivenessState::Live => {
            if state.confirm_wake {
                WakeDecision::HumanGateCard {
                    reason_code: "confirm_wake",
                    title: format!("Confirm wake for {} ({})", seat.seat_key(), seat.session_id),
                    prompt: format!(
                        "Task '{}' has confirm_wake enabled. Approve waking '{}'?",
                        state.task_id, seat.session_id
                    ),
                    block_task: false,
                }
            } else {
                let mut refreshed = seat.clone();
                refreshed.liveness = LivenessState::Live;
                WakeDecision::Enqueue {
                    target_role: refreshed.role.clone(),
                    seat: refreshed,
                }
            }
        }
        LivenessState::Exited => WakeDecision::HumanGateCard {
            reason_code: "seat_offline",
            title: format!("Bound seat '{}' is offline", seat.seat_key()),
            prompt: format!(
                "Session '{}' exited; restart or rebind with `orbit bind --replace` (Orbit never auto-spawns agents).",
                seat.session_id
            ),
            block_task: false,
        },
        LivenessState::Unverifiable => WakeDecision::HumanGateCard {
            reason_code: "seat_unverifiable",
            title: format!("Bound seat '{}' liveness is unverifiable", seat.seat_key()),
            prompt: format!(
                "Session '{}' liveness cannot be verified locally; confirm seat health or rebind with `orbit bind --replace`.",
                seat.session_id
            ),
            block_task: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn trust_path_resolution_honors_config_dir_and_windows_userprofile() {
        let env_from = |pairs: &[(&str, &str)]| {
            let map: BTreeMap<String, String> = pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            move |k: &str| map.get(k).cloned()
        };

        assert_eq!(
            resolve_trust_file_path_from(env_from(&[
                ("ORBIT_TRUST_FILE", "/custom/trust.json"),
                ("ORBIT_CONFIG_DIR", "/cfg"),
                ("USERPROFILE", r"C:\Users\alice"),
            ])),
            PathBuf::from("/custom/trust.json")
        );
        assert_eq!(
            resolve_trust_file_path_from(env_from(&[
                ("ORBIT_CONFIG_DIR", "/cfg"),
                ("HOME", "/home/alice"),
            ])),
            PathBuf::from("/cfg").join("trust.json")
        );
        assert_eq!(
            resolve_trust_file_path_from(env_from(&[("USERPROFILE", r"C:\Users\alice")])),
            PathBuf::from(r"C:\Users\alice")
                .join(".config")
                .join("orbit")
                .join("trust.json")
        );
    }

    #[test]
    fn trust_registry_matches_verbatim_and_plain_windows_entries() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("orbit-trust-test-{nanos}"));
        let repo = base.join("repo");
        fs::create_dir_all(&repo).unwrap();
        let canon = fs::canonicalize(&repo).unwrap();
        let trust_file = base.join("trust.json");

        // Pre-seed a legacy Windows verbatim entry when on Windows (or canonical on Unix)
        // and verify `is_root_trusted` + `trust_root` + `untrust_root` normalize cleanly.
        let seeded = TrustRegistry {
            schema_version: TRUST_SCHEMA_VERSION,
            trusted_roots: vec![TrustEntry {
                root: if cfg!(windows) {
                    format!(
                        r"\\?\{}",
                        strip_windows_verbatim_prefix(&canon.to_string_lossy())
                    )
                } else {
                    canon.to_string_lossy().into_owned()
                },
                trusted_at: now_rfc3339(),
                note: Some("legacy".to_string()),
            }],
        };
        save_trust_registry(&seeded, Some(&trust_file)).unwrap();
        assert!(is_root_trusted(&canon, Some(&trust_file)).unwrap());

        let updated = trust_root(&canon, Some("updated".to_string()), Some(&trust_file)).unwrap();
        assert_eq!(updated.trusted_roots.len(), 1);
        assert_eq!(
            updated.trusted_roots[0].root,
            strip_windows_verbatim_prefix(&canon.to_string_lossy())
        );

        let after_remove = untrust_root(&canon, Some(&trust_file)).unwrap();
        assert!(after_remove.trusted_roots.is_empty());
        assert!(!is_root_trusted(&canon, Some(&trust_file)).unwrap());

        let _ = fs::remove_dir_all(&base);
    }
}
