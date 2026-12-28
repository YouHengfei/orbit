//! Durable write-ahead effect journal (`.orbit/daemon/effects.jsonl`) and PID file
//! (`.orbit/daemon/pid.json`) for crash-safe wake delivery and stranded-effect recovery.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use orbit_core::OrbitError;
use orbit_core::lock::AdvisoryLock;
use orbit_core::root::safe_relative_path;
use orbit_core::v4::reader::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const V5_DAEMON_DIR: &str = ".orbit/daemon";
pub const V5_EFFECTS_REL: &str = ".orbit/daemon/effects.jsonl";
pub const V5_PID_REL: &str = ".orbit/daemon/pid.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EffectStatus {
    Queued,
    InFlight,
    Delivered,
    Deferred,
    Superseded,
    Failed,
    Unverifiable,
}

impl EffectStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::InFlight => "in_flight",
            Self::Delivered => "delivered",
            Self::Deferred => "deferred",
            Self::Superseded => "superseded",
            Self::Failed => "failed",
            Self::Unverifiable => "unverifiable",
        }
    }

    /// Returns `true` when this ticket should NOT be automatically re-dispatched.
    ///
    /// Note: `Deferred` (e.g., `draft_wait` while human is typing) is intentionally
    /// non-terminal so a subsequent tick can re-check once the draft clears!
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Delivered | Self::Superseded | Self::Failed | Self::Unverifiable
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EffectRecord {
    pub effect_id: String,
    pub ticket_id: String,
    pub task_id: String,
    pub target_role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub transport: String,
    pub status: EffectStatus,
    pub attempt: u32,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_id: Option<String>,
    pub ts: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defer_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_since_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_retry_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consecutive_defers: Option<u32>,
}

impl EffectRecord {
    pub fn make_id(ticket_id: &str, status: EffectStatus, attempt: u32, salt: &str) -> String {
        let seed = format!("{ticket_id}:{}:{attempt}:{salt}", status.as_str());
        format!("eff_{}", &sha256_hex(seed.as_bytes())[..12])
    }

    pub fn now_epoch_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

/// Derive a compact, user-facing defer reason tag (`copy_mode`, `scroll`, `modal`,
/// `draft`, `busy`, `streaming`, or `deferred`) from readiness payload & detail text.
pub fn infer_defer_reason(detail: &str, payload: Option<&Value>) -> String {
    if let Some(p) = payload {
        if p.get("tmux_copy_mode").and_then(Value::as_bool) == Some(true) {
            return "copy_mode".to_string();
        }
        if p.get("herdr_scrolled_back").and_then(Value::as_bool) == Some(true) {
            return "scroll".to_string();
        }
        if p.get("modal_prompt").and_then(Value::as_bool) == Some(true) {
            return "modal".to_string();
        }
        if p.get("draft_non_empty").and_then(Value::as_bool) == Some(true) {
            return "draft".to_string();
        }
        if p.get("rex_program_status_busy").and_then(Value::as_bool) == Some(true)
            || p.get("herdr_agent_status_busy").and_then(Value::as_bool) == Some(true)
            || p.get("busy").and_then(Value::as_bool) == Some(true)
        {
            return "busy".to_string();
        }
        if p.get("pane_streaming").and_then(Value::as_bool) == Some(true) {
            return "streaming".to_string();
        }
    }
    let lower = detail.to_ascii_lowercase();
    if lower.contains("copy_mode") {
        "copy_mode".to_string()
    } else if lower.contains("scrolled_back") {
        "scroll".to_string()
    } else if lower.contains("modal_prompt=true") {
        "modal".to_string()
    } else if lower.contains("draft_non_empty=true") {
        "draft".to_string()
    } else if lower.contains("busy=true")
        || lower.contains("program_status_busy")
        || lower.contains("agent_status_busy")
    {
        "busy".to_string()
    } else if lower.contains("pane_streaming=true") {
        "streaming".to_string()
    } else {
        "deferred".to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DaemonPidInfo {
    pub pid: u32,
    pub host: String,
    pub started_at: String,
    pub poll_ms: u64,
    pub version: String,
}

pub struct EffectJournal;

impl EffectJournal {
    /// Strictly read-only scan of `.orbit/daemon/effects.jsonl`.
    /// Silently ignores a truncated trailing line so read-only viewers never fail.
    pub fn read_all(root: &Path) -> Result<Vec<EffectRecord>, OrbitError> {
        let path = safe_relative_path(root, V5_EFFECTS_REL, false)?;
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path)?;
        let lines: Vec<&str> = raw.lines().collect();
        let mut out = Vec::with_capacity(lines.len());
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<EffectRecord>(trimmed) {
                Ok(rec) => out.push(rec),
                Err(_) if idx + 1 == lines.len() => {
                    // Tolerate torn tail on crash.
                    break;
                }
                Err(e) => {
                    return Err(OrbitError::invalid(format!(
                        "corrupt effect journal line {}: {e}",
                        idx + 1
                    )));
                }
            }
        }
        Ok(out)
    }

    /// Scan raw `effects.jsonl` bytes into valid records + byte offset of last complete valid line.
    fn scan_bytes_with_offset(bytes: &[u8]) -> (Vec<EffectRecord>, usize, bool) {
        let mut records = Vec::new();
        let mut offset = 0usize;
        let mut valid_end = 0usize;
        let mut had_torn = false;
        while offset < bytes.len() {
            let line_end = bytes[offset..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|p| offset + p + 1)
                .unwrap_or(bytes.len());
            let slice = &bytes[offset..line_end];
            let trimmed = std::str::from_utf8(slice).map(str::trim).unwrap_or("");
            if trimmed.is_empty() {
                valid_end = line_end;
                offset = line_end;
                continue;
            }
            if let Ok(rec) = serde_json::from_str::<EffectRecord>(trimmed) {
                records.push(rec);
                valid_end = line_end;
                offset = line_end;
            } else {
                had_torn = true;
                break;
            }
        }
        (records, valid_end, had_torn)
    }

    fn append_under_lock(path: &Path, record: &EffectRecord) -> Result<(), OrbitError> {
        if path.exists() {
            let bytes = fs::read(path)?;
            let (_recs, valid_end, had_torn) = Self::scan_bytes_with_offset(&bytes);
            if had_torn {
                let f = OpenOptions::new().write(true).open(path)?;
                f.set_len(valid_end as u64)?;
                f.sync_all()?;
            }
        }
        let mut line = serde_json::to_string(record)
            .map_err(|e| OrbitError::invalid(format!("serialize effect record: {e}")))?;
        line.push('\n');
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(line.as_bytes())?;
        file.sync_all()?;
        Ok(())
    }

    /// Append a durable effect transition under advisory lock + torn-tail repair + `sync_all`.
    pub fn append(root: &Path, record: &EffectRecord, timeout_secs: f64) -> Result<(), OrbitError> {
        let _lock = AdvisoryLock::acquire(root, V5_EFFECTS_REL, timeout_secs)?;
        let path = safe_relative_path(root, V5_EFFECTS_REL, true)?;
        Self::append_under_lock(&path, record)
    }

    /// Atomically check under `AdvisoryLock` that `record.ticket_id` has NOT already transitioned
    /// to a terminal status (`delivered` / `superseded` / `failed` / `unverifiable`) or `in_flight`,
    /// then append the `InFlight` WAL record. Returns `Ok(None)` when successfully claimed, or
    /// `Ok(Some(existing))` if another writer (e.g., `handoff` retiring as `superseded`) won the race!
    pub fn try_transition_to_in_flight(
        root: &Path,
        record: &EffectRecord,
        timeout_secs: f64,
    ) -> Result<Option<EffectRecord>, OrbitError> {
        let _lock = AdvisoryLock::acquire(root, V5_EFFECTS_REL, timeout_secs)?;
        let path = safe_relative_path(root, V5_EFFECTS_REL, true)?;
        if path.exists() {
            let bytes = fs::read(&path)?;
            let (recs, _valid_end, _had_torn) = Self::scan_bytes_with_offset(&bytes);
            let latest = Self::latest_by_ticket(&recs);
            if let Some(existing) = latest.get(&record.ticket_id)
                && (existing.status.is_terminal() || existing.status == EffectStatus::InFlight)
            {
                return Ok(Some(existing.clone()));
            }
        }
        Self::append_under_lock(&path, record)?;
        Ok(None)
    }

    pub fn latest_by_ticket(records: &[EffectRecord]) -> BTreeMap<String, EffectRecord> {
        let mut map = BTreeMap::new();
        for rec in records {
            map.insert(rec.ticket_id.clone(), rec.clone());
        }
        map
    }

    pub fn is_ticket_terminal(latest: &BTreeMap<String, EffectRecord>, ticket_id: &str) -> bool {
        latest
            .get(ticket_id)
            .is_some_and(|r| r.status.is_terminal())
    }

    pub fn in_flight_records(records: &[EffectRecord]) -> Vec<EffectRecord> {
        Self::latest_by_ticket(records)
            .into_values()
            .filter(|r| r.status == EffectStatus::InFlight)
            .collect()
    }

    pub fn attempt_count_for_ticket(records: &[EffectRecord], ticket_id: &str) -> u32 {
        records
            .iter()
            .filter(|r| r.ticket_id == ticket_id && r.status == EffectStatus::InFlight)
            .count() as u32
    }

    pub fn cold_resume_attempts(records: &[EffectRecord], task_id: &str, role: &str) -> u32 {
        records
            .iter()
            .filter(|r| {
                r.task_id == task_id
                    && r.target_role == role
                    && r.transport == "cold_resume"
                    && matches!(r.status, EffectStatus::Delivered | EffectStatus::Failed)
            })
            .count() as u32
    }

    pub fn read_pid_file(root: &Path) -> Result<Option<DaemonPidInfo>, OrbitError> {
        let path = safe_relative_path(root, V5_PID_REL, false)?;
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read(&path)?;
        let info = serde_json::from_slice::<DaemonPidInfo>(&raw)
            .map_err(|e| OrbitError::invalid(format!("corrupt daemon pid.json: {e}")))?;
        Ok(Some(info))
    }

    pub fn write_pid_file(root: &Path, info: &DaemonPidInfo) -> Result<(), OrbitError> {
        let path = safe_relative_path(root, V5_PID_REL, true)?;
        let bytes = serde_json::to_vec_pretty(info)
            .map_err(|e| OrbitError::invalid(format!("serialize pid.json: {e}")))?;
        let parent = path
            .parent()
            .ok_or_else(|| OrbitError::invalid("missing parent dir for pid.json"))?;
        let tmp = parent.join(format!(".pid.json.tmp.{}", std::process::id()));
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn remove_pid_file(root: &Path) -> Result<(), OrbitError> {
        let path = safe_relative_path(root, V5_PID_REL, false)?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }
}
