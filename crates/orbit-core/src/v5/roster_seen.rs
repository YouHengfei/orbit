//! Per-seat team roster snapshot (`roster-seen/<seat_file>.json`) and delta computation.
//!
//! Tracks what peer seats and `ROLE.md` descriptions each bound seat last observed on a task
//! without mutating `TaskStateV5` or `board_revision`.
//!
//! Strictly separates pure read-only delta computation (`compute_roster_delta`, safe for
//! `orbit status` / `OpenMode::ReadOnly`) from write-path persistence (`commit_roster_seen`,
//! `remove_roster_seen`, and locked `refresh_hot_state_md_locked`).

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

use serde::{Deserialize, Serialize};

use crate::OrbitError;
use crate::common::{check_task, sanitize_line, sha256_hex};
use crate::lock::AdvisoryLock;
use crate::root::{safe_relative_path, validate_canonical_root};
use crate::storage::{EventQuery, JsonlDirStorage, OpenMode, Storage};
use crate::v5::now_board_timestamp;
use crate::v5::projector::render_hot_state_md_with_root;
use crate::v5::roles::{RoleRegistry, SeatKey};
use crate::v5::schema::{RoleSeat, V5_STATE_FILE};
use crate::v5::sessions::list_sessions;

pub const ROSTER_SEEN_SCHEMA_VERSION: u32 = 1;
pub const ROSTER_SEEN_DIR: &str = "roster-seen";

/// Persisted snapshot of what peers a specific seat last saw on a task.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RosterSeenSnapshot {
    pub schema_version: u32,
    pub roster_hash: String,
    pub session_id: String,
    pub updated_at: String,
    #[serde(default)]
    pub seats: BTreeMap<String, String>,
}

/// Pure read-only result of comparing the current live team against `roster-seen/<seat>.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RosterDelta {
    pub changed: bool,
    pub cold_start: bool,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub modified: Vec<String>,
    pub all_peers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip)]
    pub pending_snapshot: Option<RosterSeenSnapshot>,
}

impl RosterDelta {
    pub fn unchanged() -> Self {
        Self {
            changed: false,
            cold_start: false,
            added: Vec::new(),
            removed: Vec::new(),
            modified: Vec::new(),
            all_peers: Vec::new(),
            summary: None,
            pending_snapshot: None,
        }
    }

    /// Compact suffix (`<= 65` chars) suitable for appending to a 240-char `orbitd` wake prompt.
    pub fn prompt_suffix(&self) -> Option<String> {
        if !self.changed {
            return None;
        }
        let tokens = self.compact_change_tokens();
        if tokens.is_empty() {
            return None;
        }
        let joined = tokens.join(", ");
        let tail = " (see ## Team)";
        let prefix = " | Team: ";
        let max_total = 65usize;
        let max_body = max_total.saturating_sub(prefix.len() + tail.len());
        let body = if joined.chars().count() <= max_body {
            joined
        } else {
            let mut out = String::new();
            for ch in joined.chars().take(max_body.saturating_sub(1)) {
                out.push(ch);
            }
            out.push('…');
            out
        };
        Some(format!("{prefix}{body}{tail}"))
    }

    /// Human- and agent-readable single-line CLI reminder for Planner / peers.
    pub fn cli_notice(&self) -> Option<String> {
        if !self.changed {
            return None;
        }
        let tokens = self.compact_change_tokens();
        if tokens.is_empty() {
            return None;
        }
        if self.cold_start && self.removed.is_empty() && self.modified.is_empty() {
            Some(format!(
                "Team roster ({}): read ## Team in state.md before assigning work.",
                self.all_peers.join(", ")
            ))
        } else {
            Some(format!(
                "Team changed: {}. Read ## Team before assigning work.",
                tokens.join(", ")
            ))
        }
    }

    fn compact_change_tokens(&self) -> Vec<String> {
        let mut tokens = Vec::new();
        for s in &self.added {
            tokens.push(format!("+{s}"));
        }
        for s in &self.removed {
            tokens.push(format!("-{s}"));
        }
        for s in &self.modified {
            tokens.push(format!("~{s}"));
        }
        tokens
    }
}

/// Safe canonical snapshot path `.orbit/tasks/<task_id>/roster-seen/<seat_file>.json`.
///
/// Uses `.` as the slot separator (neither role slugs `[a-z0-9_]` nor slot names `[a-z0-9_-]`
/// permit `.`), guaranteeing a collision-free bijection between `SeatKey` and filename.
pub fn roster_seen_path(
    root: &Path,
    task_id: &str,
    observer_seat: &str,
) -> Result<PathBuf, OrbitError> {
    let canonical = validate_canonical_root(root)?;
    check_task(task_id)?;
    let seat_key = SeatKey::parse(observer_seat)?;
    let seat_file = seat_key.as_key().replace(':', ".");
    safe_relative_path(
        &canonical,
        &format!(".orbit/tasks/{task_id}/{ROSTER_SEEN_DIR}/{seat_file}.json"),
        true,
    )
}

fn seat_entry_hash(seat_key: &str, role: &str, description: &str) -> String {
    let clean_desc = sanitize_line(description, 120);
    let seed = format!("{seat_key}\0{role}\0{clean_desc}");
    sha256_hex(seed.as_bytes())[..16].to_string()
}

fn aggregate_roster_hash(seats: &BTreeMap<String, String>) -> String {
    let mut seed = String::new();
    for (k, h) in seats {
        seed.push_str(k);
        seed.push('=');
        seed.push_str(h);
        seed.push('\n');
    }
    sha256_hex(seed.as_bytes())[..16].to_string()
}

/// Pure read-only comparison of the current bound peers & `ROLE.md` descriptions against the
/// observer's last persisted `roster-seen/<seat_file>.json`.
///
/// Never mutates `state.md`, `state.json`, or `roster-seen/` and acquires zero write locks.
pub fn compute_roster_delta(
    root: &Path,
    task_id: &str,
    observer_seat: &str,
    observer_session_id: &str,
) -> Result<RosterDelta, OrbitError> {
    let canonical = validate_canonical_root(root)?;
    check_task(task_id)?;
    let observer_key = SeatKey::parse(observer_seat)?.as_key();

    let ro = JsonlDirStorage::open(&canonical, OpenMode::ReadOnly)?;
    let task = ro.get_task(task_id)?;
    if task.state.is_terminal() {
        return Ok(RosterDelta::unchanged());
    }

    // Merge freshest sessions.json with task.seats (both exclude runtime fields from hashing).
    let mut merged_seats: BTreeMap<String, RoleSeat> = task.seats.clone();
    if let Ok(live_sessions) = list_sessions(&canonical, Some(task_id)) {
        for s in live_sessions {
            merged_seats.insert(s.seat_key(), s.to_role_seat());
        }
    }

    let registry = RoleRegistry::load(&canonical, Some(task_id))
        .unwrap_or_else(|_| RoleRegistry::builtins_only());

    let mut current_seats: BTreeMap<String, String> = BTreeMap::new();
    for (sk, seat) in &merged_seats {
        if sk == &observer_key {
            continue;
        }
        let desc = registry
            .get(&seat.role)
            .map(|r| r.description.as_str())
            .unwrap_or("");
        current_seats.insert(sk.clone(), seat_entry_hash(sk, &seat.role, desc));
    }

    let roster_hash = aggregate_roster_hash(&current_seats);
    let all_peers: Vec<String> = current_seats.keys().cloned().collect();
    let pending = RosterSeenSnapshot {
        schema_version: ROSTER_SEEN_SCHEMA_VERSION,
        roster_hash: roster_hash.clone(),
        session_id: observer_session_id.trim().to_string(),
        updated_at: now_board_timestamp(),
        seats: current_seats.clone(),
    };

    let snap_path = roster_seen_path(&canonical, task_id, &observer_key)?;
    let existing: Option<RosterSeenSnapshot> = fs::read_to_string(&snap_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok());

    let Some(prev) = existing else {
        // Cold start (first time this seat observes the task).
        if all_peers.is_empty() {
            return Ok(RosterDelta {
                changed: false,
                cold_start: true,
                added: Vec::new(),
                removed: Vec::new(),
                modified: Vec::new(),
                all_peers,
                summary: None,
                pending_snapshot: Some(pending),
            });
        }
        let mut delta = RosterDelta {
            changed: true,
            cold_start: true,
            added: all_peers.clone(),
            removed: Vec::new(),
            modified: Vec::new(),
            all_peers,
            summary: None,
            pending_snapshot: Some(pending),
        };
        delta.summary = delta.cli_notice();
        return Ok(delta);
    };

    // Observer switched session_id -> cold start for the new session.
    let session_changed = !observer_session_id.trim().is_empty()
        && prev.session_id.trim() != observer_session_id.trim();
    if session_changed {
        if all_peers.is_empty() {
            return Ok(RosterDelta {
                changed: false,
                cold_start: true,
                added: Vec::new(),
                removed: Vec::new(),
                modified: Vec::new(),
                all_peers,
                summary: None,
                pending_snapshot: Some(pending),
            });
        }
        let mut delta = RosterDelta {
            changed: true,
            cold_start: true,
            added: all_peers.clone(),
            removed: Vec::new(),
            modified: Vec::new(),
            all_peers,
            summary: None,
            pending_snapshot: Some(pending),
        };
        delta.summary = delta.cli_notice();
        return Ok(delta);
    }

    if prev.roster_hash == roster_hash {
        return Ok(RosterDelta {
            changed: false,
            cold_start: false,
            added: Vec::new(),
            removed: Vec::new(),
            modified: Vec::new(),
            all_peers,
            summary: None,
            pending_snapshot: None,
        });
    }

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();

    for (sk, cur_hash) in &current_seats {
        match prev.seats.get(sk) {
            None => added.push(sk.clone()),
            Some(prev_hash) if prev_hash != cur_hash => modified.push(sk.clone()),
            Some(_) => {}
        }
    }
    for sk in prev.seats.keys() {
        if !current_seats.contains_key(sk) {
            removed.push(sk.clone());
        }
    }

    let mut delta = RosterDelta {
        changed: !added.is_empty() || !removed.is_empty() || !modified.is_empty(),
        cold_start: false,
        added,
        removed,
        modified,
        all_peers,
        summary: None,
        pending_snapshot: Some(pending),
    };
    delta.summary = delta.cli_notice();
    Ok(delta)
}

/// Atomically persist `snapshot` to `.orbit/tasks/<task_id>/roster-seen/<seat_file>.json`.
///
/// Only call on write paths or after `orbitd` confirms `EffectStatus::Delivered`.
pub fn commit_roster_seen(
    root: &Path,
    task_id: &str,
    observer_seat: &str,
    snapshot: &RosterSeenSnapshot,
) -> Result<(), OrbitError> {
    let path = roster_seen_path(root, task_id, observer_seat)?;
    let parent = path
        .parent()
        .ok_or_else(|| OrbitError::invalid("missing parent directory for roster-seen snapshot"))?;
    fs::create_dir_all(parent)?;
    let serialized = serde_json::to_string_pretty(snapshot)
        .map_err(|e| OrbitError::invalid(format!("serialize roster-seen snapshot: {e}")))?;
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".{}.tmp.{}.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("roster"),
        std::process::id(),
        seq
    ));
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)?;
    f.write_all(serialized.as_bytes())?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Delete `.orbit/tasks/<task_id>/roster-seen/<seat_file>.json` when a seat unbinds or retires.
pub fn remove_roster_seen(root: &Path, task_id: &str, seat_key: &str) -> Result<(), OrbitError> {
    let path = roster_seen_path(root, task_id, seat_key)?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Re-render `.orbit/tasks/<task_id>/state.md` from the latest `state.json` + `events.jsonl`
/// while holding the task advisory lock so concurrent `orbit handoff` projections are never
/// clobbered. Does NOT touch `state.json` or `board_revision`.
///
/// Returns `Ok(false)` if the lock is currently busy (never blocks `orbitd` wake delivery).
pub fn refresh_hot_state_md_locked(
    root: &Path,
    task_id: &str,
    lock_timeout_secs: f64,
) -> Result<bool, OrbitError> {
    let canonical = validate_canonical_root(root)?;
    check_task(task_id)?;
    let task_state_rel = format!(".orbit/tasks/{task_id}/{V5_STATE_FILE}");
    let _guard = match AdvisoryLock::acquire(&canonical, &task_state_rel, lock_timeout_secs) {
        Ok(g) => g,
        Err(e) if e.code == 4 => return Ok(false),
        Err(e) => return Err(e),
    };
    let ro = JsonlDirStorage::open(&canonical, OpenMode::ReadOnly)?;
    let mut state = ro.get_task(task_id)?;
    if let Ok(live_sessions) = list_sessions(&canonical, Some(task_id)) {
        for s in live_sessions {
            state.seats.insert(s.seat_key(), s.to_role_seat());
        }
    }
    let events = ro.get_events(task_id, &EventQuery::default())?;
    let hot_md = render_hot_state_md_with_root(&canonical, &state, &events, 20, 15);
    let hot_path = safe_relative_path(
        &canonical,
        &format!(".orbit/tasks/{task_id}/state.md"),
        true,
    )?;
    let parent = hot_path
        .parent()
        .ok_or_else(|| OrbitError::invalid("missing parent directory for state.md"))?;
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".state.md.refresh.{}.{}", std::process::id(), seq));
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)?;
    f.write_all(hot_md.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, &hot_path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{CreateTaskRequest, JsonlDirStorage, OpenMode, Storage};
    use crate::v5::roles::{RoleScope, register_role_file};
    use crate::v5::schema::LivenessState;
    use crate::v5::sessions::{BindRoleRequest, TransportKind, bind_role};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_repo(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("orbit-roster-seen-{label}-{nanos}"));
        fs::create_dir_all(dir.join(".orbit")).unwrap();
        fs::canonicalize(&dir).unwrap()
    }

    fn bind(
        root: &Path,
        task: &str,
        role: &str,
        session: &str,
        liveness: LivenessState,
        model: Option<&str>,
    ) {
        bind_role(
            root,
            BindRoleRequest {
                task_id: task.to_string(),
                role: role.to_string(),
                session_id: session.to_string(),
                harness: Some("pi".to_string()),
                transport: TransportKind::ExternalCard,
                handle: None,
                acp_session_id: None,
                cwd: None,
                model: model.map(str::to_string),
                thinking: None,
                host: None,
                pid: None,
                replace: true,
                liveness_override: Some(liveness),
            },
            2.0,
        )
        .unwrap();
    }

    #[test]
    fn roster_hash_ignores_liveness_model_and_peer_replace_but_catches_add_remove_and_role_edit() {
        let root = tmp_repo("stability");
        let mut rw = JsonlDirStorage::open(&root, OpenMode::ReadWrite).unwrap();
        rw.create_task(CreateTaskRequest::simple(
            "demo",
            "Test roster",
            "planner/p1",
        ))
        .unwrap();
        bind(
            &root,
            "demo",
            "planner",
            "planner/p1",
            LivenessState::Live,
            None,
        );
        bind(
            &root,
            "demo",
            "executor:backend",
            "executor/b1",
            LivenessState::Live,
            Some("m1"),
        );

        // Cold start reports executor:backend, without writing snapshot yet.
        let d0 = compute_roster_delta(&root, "demo", "planner", "planner/p1").unwrap();
        assert!(d0.changed);
        assert!(d0.cold_start);
        assert_eq!(d0.added, vec!["executor:backend"]);
        assert!(
            !roster_seen_path(&root, "demo", "planner").unwrap().exists(),
            "compute_roster_delta must remain strictly read-only"
        );
        commit_roster_seen(
            &root,
            "demo",
            "planner",
            d0.pending_snapshot.as_ref().unwrap(),
        )
        .unwrap();

        // Noise test: changing peer liveness, model, and session_id (--replace) MUST NOT trigger delta.
        bind(
            &root,
            "demo",
            "executor:backend",
            "executor/b2-replaced",
            LivenessState::Exited,
            Some("m2"),
        );
        let d_noise = compute_roster_delta(&root, "demo", "planner", "planner/p1").unwrap();
        assert!(
            !d_noise.changed,
            "peer replace/liveness/model must be noise-free: {d_noise:?}"
        );

        // Adding reviewer:security triggers +reviewer:security.
        bind(
            &root,
            "demo",
            "reviewer:security",
            "reviewer/sec1",
            LivenessState::Live,
            None,
        );
        let d_add = compute_roster_delta(&root, "demo", "planner", "planner/p1").unwrap();
        assert!(d_add.changed);
        assert_eq!(d_add.added, vec!["reviewer:security"]);
        assert!(
            d_add
                .prompt_suffix()
                .unwrap()
                .contains("+reviewer:security")
        );
        assert!(d_add.prompt_suffix().unwrap().chars().count() <= 65);
        commit_roster_seen(
            &root,
            "demo",
            "planner",
            d_add.pending_snapshot.as_ref().unwrap(),
        )
        .unwrap();

        // Editing reviewer ROLE.md description triggers ~reviewer:security and refresh updates state.md.
        register_role_file(
            &root,
            RoleScope::Repo,
            None,
            None,
            "reviewer",
            "Auth, permissions, and token handling audits",
            "Check auth flows.",
        )
        .unwrap();
        let d_mod = compute_roster_delta(&root, "demo", "planner", "planner/p1").unwrap();
        assert!(d_mod.changed);
        assert_eq!(d_mod.modified, vec!["reviewer:security"]);
        let rev_before = JsonlDirStorage::open(&root, OpenMode::ReadOnly)
            .unwrap()
            .get_task("demo")
            .unwrap()
            .board_revision;
        assert!(refresh_hot_state_md_locked(&root, "demo", 2.0).unwrap());
        let rev_after = JsonlDirStorage::open(&root, OpenMode::ReadOnly)
            .unwrap()
            .get_task("demo")
            .unwrap()
            .board_revision;
        assert_eq!(
            rev_before, rev_after,
            "refresh_hot_state_md_locked must not bump board_revision"
        );
        let state_md = fs::read_to_string(root.join(".orbit/tasks/demo/state.md")).unwrap();
        assert!(state_md.contains("## Team"), "{state_md}");
        assert!(
            state_md
                .contains("| reviewer:security | Auth, permissions, and token handling audits |"),
            "{state_md}"
        );
        commit_roster_seen(
            &root,
            "demo",
            "planner",
            d_mod.pending_snapshot.as_ref().unwrap(),
        )
        .unwrap();

        // Observer changing its OWN session_id triggers cold-start full team summary.
        let d_cold = compute_roster_delta(&root, "demo", "planner", "planner/p2-new").unwrap();
        assert!(d_cold.changed);
        assert!(d_cold.cold_start);
        assert_eq!(
            d_cold.all_peers,
            vec!["executor:backend", "reviewer:security"]
        );

        let _ = fs::remove_dir_all(&root);
    }
}
