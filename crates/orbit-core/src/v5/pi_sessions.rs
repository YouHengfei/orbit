//! Local Pi harness session transcript discovery, timestamp parsing, and bind-time
//! auto-pinning helpers shared between `orbit-cli` and `orbit-tui`.
//!
//! Pure synchronous Rust with zero external process-inspection crates.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use serde_json::Value;

/// Maximum clock skew before process start when correlating a newly created Pi session file
/// with its OS process start time (`5s`).
const PID_START_BEFORE_SLACK_MS: i64 = 5_000;
/// Maximum startup delay after process start for Pi to flush its session header (`30s`).
const PID_START_AFTER_SLACK_MS: i64 = 30_000;
/// Minimum mtime slack relative to process start for resumed sessions (`pi -c` / `--resume`).
const RESUMED_MTIME_SLACK_MS: i64 = 2_000;
/// Freshness window for single-session fallback when OS process start time is unavailable (`5m`).
const UNIQUE_RECENT_WINDOW_MS: i64 = 300_000;

/// Metadata extracted from a local Pi session `.jsonl` file (first line + filesystem stat).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiSessionMeta {
    pub path: PathBuf,
    pub session_id: String,
    pub created_at_epoch_ms: Option<i64>,
    pub cwd: Option<String>,
    pub mtime: SystemTime,
    pub mtime_epoch_ms: i64,
}

/// Resolve the effective home directory for harness session transcripts (`ORBIT_HOME`, then
/// `HOME`, then `USERPROFILE` on Windows).
pub fn resolve_harness_home() -> Option<PathBuf> {
    std::env::var_os("ORBIT_HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()))
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// Compute Pi's per-cwd session directory slug (`--<trimmed-cwd-with-hyphens>--`).
pub fn pi_cwd_slug(cwd: &str) -> String {
    let trimmed = cwd.trim().trim_matches(['/', '\\']);
    let slug = trimmed.replace(['/', '\\', ':'], "-");
    format!("--{slug}--")
}

/// Path to Pi's session directory for `cwd` under `home`.
pub fn pi_sessions_dir_for_cwd(home: &Path, cwd: &str) -> PathBuf {
    home.join(".pi")
        .join("agent")
        .join("sessions")
        .join(pi_cwd_slug(cwd))
}

/// Locate a Pi session `.jsonl` file by exact `session_id`, checking `cwd`'s slug directory
/// first and falling back to scanning all cwd subdirectories under `~/.pi/agent/sessions/`.
pub fn find_pi_session_file(home: &Path, cwd: Option<&str>, sid: &str) -> Option<PathBuf> {
    let base = home.join(".pi").join("agent").join("sessions");
    let suffix_under = format!("_{sid}.jsonl");
    let exact = format!("{sid}.jsonl");
    let scan_dir = |dir: &Path| -> Option<PathBuf> {
        let entries = fs::read_dir(dir).ok()?;
        for ent in entries.flatten() {
            let p = ent.path();
            if let Some(name) = p.file_name().and_then(|n| n.to_str())
                && (name.ends_with(&suffix_under) || name == exact)
            {
                return Some(p);
            }
        }
        None
    };
    if let Some(c) = cwd
        && let Some(found) = scan_dir(&base.join(pi_cwd_slug(c)))
    {
        return Some(found);
    }
    let dirs = fs::read_dir(&base).ok()?;
    for ent in dirs.flatten() {
        let p = ent.path();
        if p.is_dir()
            && let Some(found) = scan_dir(&p)
        {
            return Some(found);
        }
    }
    None
}

/// Convert `SystemTime` to UTC epoch milliseconds.
pub fn system_time_to_epoch_ms(ts: SystemTime) -> i64 {
    ts.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Parse an Orbit board timestamp (`YYYY-MM-DD HH:MM` in local time, or RFC3339) into UTC
/// epoch milliseconds.
pub fn parse_board_timestamp_epoch_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }
    let naive = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S"))
        .ok()?;
    let local_dt = Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive).latest())?;
    Some(local_dt.with_timezone(&Utc).timestamp_millis())
}

/// Parse Pi's filename ISO timestamp prefix (`YYYY-MM-DDTHH-MM-SS-mmmZ`) into UTC epoch ms.
fn parse_pi_filename_timestamp_ms(prefix: &str) -> Option<i64> {
    // Expected: `2026-12-29T08-43-45-875Z` (24 chars) or `2026-12-29T08-43-45Z` (20 chars)
    let (date_part, time_raw) = prefix.split_once('T')?;
    let time_no_z = time_raw.strip_suffix('Z')?;
    let parts: Vec<&str> = time_no_z.split('-').collect();
    let iso = match parts.as_slice() {
        [hh, mm, ss, ms] => format!("{date_part}T{hh}:{mm}:{ss}.{ms}Z"),
        [hh, mm, ss] => format!("{date_part}T{hh}:{mm}:{ss}Z"),
        _ => return None,
    };
    DateTime::parse_from_rfc3339(&iso)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

/// Extract `(filename_timestamp_ms, fallback_session_id)` from a Pi `.jsonl` file name.
fn parse_pi_filename(name: &str) -> Option<(Option<i64>, String)> {
    let stem = name.strip_suffix(".jsonl")?;
    if stem.is_empty() {
        return None;
    }
    if let Some((prefix, sid)) = stem.split_once('_')
        && !sid.is_empty()
    {
        return Some((parse_pi_filename_timestamp_ms(prefix), sid.to_string()));
    }
    Some((None, stem.to_string()))
}

/// Read metadata from a Pi session `.jsonl` file (only inspects the first line + `stat`).
pub fn read_pi_session_meta(path: &Path) -> Option<PiSessionMeta> {
    let name = path.file_name()?.to_str()?;
    let (filename_ts_ms, fallback_sid) = parse_pi_filename(name)?;
    let meta = fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?;
    let mtime_epoch_ms = system_time_to_epoch_ms(mtime);

    let mut session_id = fallback_sid;
    let mut created_at_epoch_ms = filename_ts_ms;
    let mut cwd: Option<String> = None;

    if let Ok(file) = File::open(path) {
        let mut reader = BufReader::new(file);
        let mut first_line = String::new();
        if reader.read_line(&mut first_line).is_ok() {
            let trimmed = first_line.trim();
            if trimmed.starts_with('{')
                && let Ok(val) = serde_json::from_str::<Value>(trimmed)
                && val.get("type").and_then(Value::as_str) == Some("session")
            {
                if let Some(id) = val
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    session_id = id.to_string();
                }
                if let Some(ts) = val.get("timestamp").and_then(Value::as_str)
                    && let Ok(dt) = DateTime::parse_from_rfc3339(ts.trim())
                {
                    created_at_epoch_ms = Some(dt.timestamp_millis());
                }
                if let Some(c) = val
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    cwd = Some(c.to_string());
                }
            }
        }
    }

    Some(PiSessionMeta {
        path: path.to_path_buf(),
        session_id,
        created_at_epoch_ms,
        cwd,
        mtime,
        mtime_epoch_ms,
    })
}

/// Parse POSIX `ps -o etime=` output (`[[dd-]hh:]mm:ss`) into elapsed seconds.
pub fn parse_ps_etime_secs(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (days, rest) = if let Some((d, r)) = trimmed.split_once('-') {
        (d.trim().parse::<u64>().ok()?, r.trim())
    } else {
        (0u64, trimmed)
    };
    let parts: Vec<u64> = rest
        .split(':')
        .map(|p| p.trim().parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let hms_secs = match parts.as_slice() {
        [mm, ss] => mm.checked_mul(60)?.checked_add(*ss)?,
        [hh, mm, ss] => hh
            .checked_mul(3600)?
            .checked_add(mm.checked_mul(60)?)?
            .checked_add(*ss)?,
        _ => return None,
    };
    days.checked_mul(86_400)?.checked_add(hms_secs)
}

/// Best-effort local OS process start time in UTC epoch milliseconds (used once at bind time).
pub fn process_start_time_epoch_ms(pid: u32) -> Option<i64> {
    if pid == 0 {
        return None;
    }
    #[cfg(unix)]
    {
        let out = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "etime="])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let etime_str = String::from_utf8_lossy(&out.stdout);
        let elapsed_secs = parse_ps_etime_secs(&etime_str)?;
        let now_ms = Utc::now().timestamp_millis();
        let elapsed_ms = i64::try_from(elapsed_secs.checked_mul(1000)?).ok()?;
        Some(now_ms.saturating_sub(elapsed_ms))
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        None
    }
}

/// Discover the exact local Pi session ID to pin onto a newly bound terminal seat.
///
/// Checks `candidate_cwds` in priority order (e.g. detected terminal cwd before worktree
/// override, then effective seat cwd). Uses three confidence-ordered strategies:
///
/// 1. **Exact process-start correlation**: unclaimed session whose creation timestamp falls
///    within `[-5s, +30s]` of `pid_start_ms` (picks the closest delta).
/// 2. **Resumed-session correlation** (`pi -c` / `--resume`): strictly unique unclaimed session
///    modified after `pid_start_ms - 2s` whose creation timestamp is `<= pid_start_ms + 30s`.
/// 3. **Unambiguous single recent session**: only when `other_unclaimed_pi_cwds` does not
///    already contain this directory's slug and there is strictly 1 unclaimed session modified
///    within the last 5 minutes.
pub fn discover_pi_session_for_bind_with_times(
    home: &Path,
    candidate_cwds: &[String],
    pid_start_ms: Option<i64>,
    claimed_sids: &HashSet<String>,
    other_unclaimed_pi_slugs: &HashSet<String>,
    now_ms: i64,
) -> Option<String> {
    let mut visited_slugs: HashSet<String> = HashSet::new();
    for raw_cwd in candidate_cwds {
        let trimmed = raw_cwd.trim();
        if trimmed.is_empty() {
            continue;
        }
        let slug = pi_cwd_slug(trimmed);
        if !visited_slugs.insert(slug.clone()) {
            continue;
        }
        let dir = home.join(".pi").join("agent").join("sessions").join(&slug);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut unclaimed: Vec<PiSessionMeta> = Vec::new();
        for ent in entries.flatten() {
            let path = ent.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.ends_with(".jsonl") {
                continue;
            }
            if claimed_sids.iter().any(|sid| name.contains(sid.as_str())) {
                continue;
            }
            let Some(meta) = read_pi_session_meta(&path) else {
                continue;
            };
            if claimed_sids.contains(&meta.session_id) {
                continue;
            }
            unclaimed.push(meta);
        }
        if unclaimed.is_empty() {
            continue;
        }

        // Strategy 1: Exact process-start correlation (handles N simultaneous Pi sessions in 1 cwd).
        if let Some(pstart) = pid_start_ms {
            let mut best_match: Option<(i64, &PiSessionMeta)> = None;
            for meta in &unclaimed {
                let Some(created) = meta.created_at_epoch_ms else {
                    continue;
                };
                if created >= pstart - PID_START_BEFORE_SLACK_MS
                    && created <= pstart + PID_START_AFTER_SLACK_MS
                {
                    let delta = (created - pstart).abs();
                    if best_match.is_none_or(|(best_d, _)| delta < best_d) {
                        best_match = Some((delta, meta));
                    }
                }
            }
            if let Some((_, meta)) = best_match {
                return Some(meta.session_id.clone());
            }

            // Strategy 2: Resumed session (`pi -c` / `--resume`) written after process start,
            // created no later than this process's startup window (never steals a newer Pi's file).
            let resumed: Vec<&PiSessionMeta> = unclaimed
                .iter()
                .filter(|m| {
                    m.mtime_epoch_ms >= pstart - RESUMED_MTIME_SLACK_MS
                        && m.created_at_epoch_ms
                            .is_none_or(|c| c <= pstart + PID_START_AFTER_SLACK_MS)
                })
                .collect();
            if resumed.len() == 1 {
                return Some(resumed[0].session_id.clone());
            }
        }

        // Strategy 3: Unambiguous single recently-active session (e.g. tmux pane whose pid is the
        // parent shell, or Windows where process start time isn't probed). Never guesses when
        // another unbound live Pi seat already shares this slug or 2+ recent sessions exist.
        if !other_unclaimed_pi_slugs.contains(&slug) {
            let recent: Vec<&PiSessionMeta> = unclaimed
                .iter()
                .filter(|m| now_ms.saturating_sub(m.mtime_epoch_ms) <= UNIQUE_RECENT_WINDOW_MS)
                .collect();
            if recent.len() == 1 {
                return Some(recent[0].session_id.clone());
            }
        }
    }
    None
}

/// Convenience wrapper for `orbit bind`: queries local process start time for `pid` and uses
/// current wall-clock time.
pub fn discover_pi_session_for_bind(
    home: &Path,
    candidate_cwds: &[String],
    pid: Option<u32>,
    claimed_sids: &HashSet<String>,
    other_unclaimed_pi_slugs: &HashSet<String>,
) -> Option<String> {
    let pid_start_ms = pid.and_then(process_start_time_epoch_ms);
    let now_ms = Utc::now().timestamp_millis();
    discover_pi_session_for_bind_with_times(
        home,
        candidate_cwds,
        pid_start_ms,
        claimed_sids,
        other_unclaimed_pi_slugs,
        now_ms,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "orbit_pi_sessions_test_{label}_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_ps_etime_handles_mm_ss_hh_mm_ss_and_dd_hh_mm_ss() {
        assert_eq!(parse_ps_etime_secs("00:00"), Some(0));
        assert_eq!(parse_ps_etime_secs("  05:42\n"), Some(342));
        assert_eq!(
            parse_ps_etime_secs("02:03:44"),
            Some(2 * 3600 + 3 * 60 + 44)
        );
        assert_eq!(
            parse_ps_etime_secs("01-19:53:31"),
            Some(86_400 + 19 * 3600 + 53 * 60 + 31)
        );
        assert_eq!(parse_ps_etime_secs(""), None);
        assert_eq!(parse_ps_etime_secs("bad"), None);
    }

    #[test]
    fn read_pi_session_meta_parses_header_and_filename_timestamps() {
        let dir = temp_dir("meta");
        let path = dir.join("2026-12-29T08-43-45-875Z_01a2c0f8-4553-765b-be36-8ffa4cce66dc.jsonl");
        fs::write(
            &path,
            "{\"type\":\"session\",\"version\":3,\"id\":\"01a2c0f8-4553-765b-be36-8ffa4cce66dc\",\"timestamp\":\"2026-12-29T08:43:45.875Z\",\"cwd\":\"/Users/me/repo\"}\n",
        )
        .unwrap();

        let meta = read_pi_session_meta(&path).expect("meta");
        assert_eq!(meta.session_id, "01a2c0f8-4553-765b-be36-8ffa4cce66dc");
        assert_eq!(meta.cwd.as_deref(), Some("/Users/me/repo"));
        let expected_ms = DateTime::parse_from_rfc3339("2026-12-29T08:43:45.875Z")
            .unwrap()
            .timestamp_millis();
        assert_eq!(meta.created_at_epoch_ms, Some(expected_ms));

        // Synthetic test file without header still returns fallback sid & None created_at.
        let synth = dir.join("2026-12-26_sid_tmux_unclaimed.jsonl");
        fs::write(
            &synth,
            "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"stopReason\":\"stop\"}}\n",
        )
        .unwrap();
        let smeta = read_pi_session_meta(&synth).expect("synthetic meta");
        assert_eq!(smeta.session_id, "sid_tmux_unclaimed");
        assert_eq!(smeta.created_at_epoch_ms, None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn discover_pi_session_prefers_detected_terminal_cwd_and_correlates_pid_start() {
        let home = temp_dir("discover");
        let main_cwd = "/tmp/orbit-main";
        let wt_cwd = "/tmp/orbit-worktree";
        let main_dir = pi_sessions_dir_for_cwd(&home, main_cwd);
        fs::create_dir_all(&main_dir).unwrap();

        // Older Pi session (orbit_refactor) and newer Pi session (role_registry_refactor) in same dir.
        let old_ts = "2026-12-27T14:53:58.685Z";
        let new_ts = "2026-12-29T08:43:45.875Z";
        fs::write(
            main_dir.join("2026-12-27T14-53-58-685Z_old-session-id.jsonl"),
            format!(
                "{{\"type\":\"session\",\"version\":3,\"id\":\"old-session-id\",\"timestamp\":\"{old_ts}\",\"cwd\":\"{main_cwd}\"}}\n"
            ),
        )
        .unwrap();
        fs::write(
            main_dir.join("2026-12-29T08-43-45-875Z_new-session-id.jsonl"),
            format!(
                "{{\"type\":\"session\",\"version\":3,\"id\":\"new-session-id\",\"timestamp\":\"{new_ts}\",\"cwd\":\"{main_cwd}\"}}\n"
            ),
        )
        .unwrap();

        let old_pid_start = DateTime::parse_from_rfc3339("2026-12-27T14:53:58Z")
            .unwrap()
            .timestamp_millis();
        let new_pid_start = DateTime::parse_from_rfc3339("2026-12-29T08:43:45Z")
            .unwrap()
            .timestamp_millis();
        let now_ms = Utc::now().timestamp_millis();

        // Worktree task launched Pi in main_cwd -> candidate_cwds has [main_cwd, wt_cwd].
        let picked_new = discover_pi_session_for_bind_with_times(
            &home,
            &[main_cwd.to_string(), wt_cwd.to_string()],
            Some(new_pid_start),
            &HashSet::new(),
            &HashSet::new(),
            now_ms,
        );
        assert_eq!(picked_new.as_deref(), Some("new-session-id"));

        // Older seat correlates cleanly to old-session-id even while new-session-id is unclaimed!
        let picked_old = discover_pi_session_for_bind_with_times(
            &home,
            &[main_cwd.to_string()],
            Some(old_pid_start),
            &HashSet::new(),
            &HashSet::new(),
            now_ms,
        );
        assert_eq!(picked_old.as_deref(), Some("old-session-id"));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn discover_pi_session_handles_resumed_session_and_refuses_ambiguous_fallback() {
        let home = temp_dir("resumed");
        let cwd = "/tmp/orbit-exec";
        let dir = pi_sessions_dir_for_cwd(&home, cwd);
        fs::create_dir_all(&dir).unwrap();

        // Resumed 5-day-old session, modified just now after pid_start.
        let resumed_path = dir.join("2026-12-24T17-08-37-995Z_resumed-sid.jsonl");
        fs::write(
            &resumed_path,
            "{\"type\":\"session\",\"version\":3,\"id\":\"resumed-sid\",\"timestamp\":\"2026-12-24T17:08:37.995Z\",\"cwd\":\"/tmp/orbit-exec\"}\n",
        )
        .unwrap();
        let now_ms = Utc::now().timestamp_millis();
        let pid_start_ms = now_ms - 60_000;

        let picked = discover_pi_session_for_bind_with_times(
            &home,
            &[cwd.to_string()],
            Some(pid_start_ms),
            &HashSet::new(),
            &HashSet::new(),
            now_ms,
        );
        assert_eq!(picked.as_deref(), Some("resumed-sid"));

        // Add a second recently-modified unclaimed session -> must NOT guess when pid_start is None.
        fs::write(
            dir.join("2026-12-29T09-00-00-000Z_other-sid.jsonl"),
            "{\"type\":\"session\",\"version\":3,\"id\":\"other-sid\",\"timestamp\":\"2026-12-29T09:00:00.000Z\",\"cwd\":\"/tmp/orbit-exec\"}\n",
        )
        .unwrap();
        let ambiguous = discover_pi_session_for_bind_with_times(
            &home,
            &[cwd.to_string()],
            None,
            &HashSet::new(),
            &HashSet::new(),
            now_ms,
        );
        assert_eq!(ambiguous, None);

        let _ = fs::remove_dir_all(&home);
    }
}
