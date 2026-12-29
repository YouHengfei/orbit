//! Role-seat commands: bind, unbind, seats.

use std::fs;
use std::path::{Path, PathBuf};

use orbit_core::storage::{JsonlDirStorage, OpenMode};
use orbit_core::v5::acp_catalog::find_acp_harness;
use orbit_core::v5::roles::{RoleRegistry, SeatKey};
use orbit_core::v5::schema::LivenessState;
use orbit_core::v5::sessions::{
    BindRoleRequest, SessionRecord, TransportKind, UnbindRoleRequest, list_sessions,
};
use orbit_core::{OrbitError, resolve_root};
use serde_json::json;

use orbit_core::storage::Storage;

use crate::cli::*;
#[cfg(feature = "daemon")]
use crate::commands::acp::acp_cwd_matches;
use crate::commands::acp::resolve_harness_command;
#[cfg(feature = "daemon")]
use crate::commands::daemon::build_tokio_runtime;
use crate::commands::interactive::resolve_bind_inputs;
use crate::format::{format_bind_text, format_unbind_text};
use crate::output::*;

pub(crate) fn canonical_path_string(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn resolve_bind_cwd(
    root: &std::path::Path,
    task: &str,
    explicit_cwd: Option<&std::path::Path>,
) -> Result<PathBuf, OrbitError> {
    let ro = JsonlDirStorage::open(root, OpenMode::ReadOnly)?;
    let state = ro.get_task(task)?;
    let task_ws = orbit_core::v4::resolve_workspace(root, &state.workspace);
    let task_ws_canon =
        fs::canonicalize(&task_ws.path).unwrap_or_else(|_| PathBuf::from(&task_ws.path));
    if let Some(p) = explicit_cwd {
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| root.to_path_buf())
                .join(p)
        };
        let resolved = fs::canonicalize(&abs).unwrap_or(abs);
        if task_ws.is_worktree && resolved != task_ws_canon {
            eprintln!(
                "WARN: explicit --cwd {} differs from task '{}' workspace {}; binding seat to --cwd",
                resolved.display(),
                task,
                task_ws.path
            );
        }
        return Ok(resolved);
    }
    if task_ws.is_worktree {
        if let Ok(cur) = std::env::current_dir() {
            let cur_canon = fs::canonicalize(&cur).unwrap_or(cur);
            if cur_canon != task_ws_canon {
                eprintln!(
                    "WARN: current directory {} does not match task '{}' workspace {}; binding seat to task Workspace: {}",
                    cur_canon.display(),
                    task,
                    task_ws.path,
                    task_ws.path
                );
            }
        }
        return Ok(task_ws_canon);
    }
    // If invoked from inside a linked Git worktree belonging to `root`, prefer that worktree cwd!
    if let Ok(cur) = std::env::current_dir() {
        let cur_canon = fs::canonicalize(&cur).unwrap_or(cur);
        if let Ok(resolved_from_cur) = resolve_root(None, Some(&cur_canon))
            && resolved_from_cur == root
        {
            return Ok(cur_canon);
        }
    }
    Ok(task_ws_canon)
}

pub(crate) fn resolve_bind_acp_session(
    root: &std::path::Path,
    cwd: &std::path::Path,
    harness: Option<&str>,
    latest: bool,
    new_session: bool,
    timeout_secs: f64,
) -> Result<(Option<String>, Option<String>), OrbitError> {
    let harness = harness
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or_else(|| {
            OrbitError::invalid(
                "--latest/--new-session with --transport acp requires --harness <h>",
            )
        })?;
    let (spec, argv) = resolve_harness_command(root, harness)?;
    #[cfg(feature = "daemon")]
    {
        let rt = build_tokio_runtime()?;
        if latest {
            let sessions = rt.block_on(orbitd::list_acp_sessions(&argv, cwd, timeout_secs))?;
            let chosen = sessions
                .iter()
                .find(|s| acp_cwd_matches(s.cwd.as_deref(), cwd))
                .or_else(|| sessions.first())
                .ok_or_else(|| {
                    OrbitError::invalid(format!(
                        "no ACP sessions found for harness '{}' and cwd {}",
                        spec.id,
                        cwd.display()
                    ))
                })?;
            let effective_cwd = chosen.cwd.clone().unwrap_or_else(|| {
                orbit_core::v5::acp_catalog::normalize_acp_cwd(cwd)
                    .display()
                    .to_string()
            });
            return Ok((Some(chosen.session_id.clone()), Some(effective_cwd)));
        }
        if new_session {
            let id = rt.block_on(orbitd::create_acp_session(&argv, cwd, timeout_secs))?;
            return Ok((
                Some(id),
                Some(
                    orbit_core::v5::acp_catalog::normalize_acp_cwd(cwd)
                        .display()
                        .to_string(),
                ),
            ));
        }
        Ok((
            None,
            Some(
                orbit_core::v5::acp_catalog::normalize_acp_cwd(cwd)
                    .display()
                    .to_string(),
            ),
        ))
    }
    #[cfg(not(feature = "daemon"))]
    {
        let _ = (argv, cwd, spec, latest, new_session, timeout_secs);
        Err(OrbitError::invalid(
            "orbit-cli was compiled without the `daemon` feature; rebuild with `--features daemon`",
        ))
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_bind_command(
    root: &std::path::Path,
    task: Option<String>,
    role: Option<String>,
    slot: Option<String>,
    session: Option<String>,
    harness: Option<String>,
    transport: Option<String>,
    handle: Option<String>,
    acp_session: Option<String>,
    latest: bool,
    new_session: bool,
    cwd: Option<PathBuf>,
    model: Option<String>,
    thinking: Option<String>,
    host: Option<String>,
    pid: Option<u32>,
    replace: bool,
    format: Option<OutputFormat>,
    acp_timeout: f64,
    lock_timeout: f64,
) -> Result<i32, OrbitError> {
    let resolved = resolve_bind_inputs(
        root,
        task,
        role,
        session,
        harness,
        transport,
        handle,
        acp_session.clone(),
        latest,
        new_session,
        cwd,
        pid,
    )?;
    let task = resolved.task;
    let role = resolved.role;
    let session = resolved.session;
    let harness = resolved.harness;
    let transport = resolved.transport;
    let handle = resolved.handle;
    let latest = resolved.latest;
    let new_session = resolved.new_session;
    let cwd = resolved.cwd;
    let pid = resolved.pid;
    let root = root.to_path_buf();

    let parsed_transport = TransportKind::parse_str(&transport)?;
    if (latest || new_session) && parsed_transport != TransportKind::Acp {
        return Err(OrbitError::invalid(
            "--latest and --new-session require --transport acp",
        ));
    }
    let ro = JsonlDirStorage::open(&root, OpenMode::ReadOnly)?;
    let task_state = ro.get_task(&task)?;
    let task_ws = orbit_core::v4::resolve_workspace(&root, &task_state.workspace);
    let task_ws_path =
        fs::canonicalize(&task_ws.path).unwrap_or_else(|_| PathBuf::from(&task_ws.path));
    let bind_cwd = resolve_bind_cwd(&root, &task, cwd.as_deref())?;
    #[cfg(feature = "daemon")]
    let bind_transport_cfg = orbitd::TransportConfig::for_root(Some(&root));
    let (resolved_handle, resolved_pid, detected_terminal_cwd) = if parsed_transport
        == TransportKind::TmuxPane
    {
        let eff_handle = handle
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .or_else(|| {
                std::env::var("TMUX_PANE")
                    .ok()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            });
        #[cfg(feature = "daemon")]
        let (eff_pid, detected_cwd) = {
            let mut eff_pid = pid;
            let mut detected_cwd: Option<String> = None;
            if let Some(ref pane) = eff_handle
                && (eff_pid.is_none() || cwd.is_none())
                && let Some(meta) =
                    orbitd::query_tmux_pane_meta_sync(pane, bind_transport_cfg.tmux_bin.as_deref())
            {
                if eff_pid.is_none() {
                    eff_pid = meta.pane_pid;
                }
                if cwd.is_none() {
                    detected_cwd = meta.current_path;
                }
            }
            (eff_pid, detected_cwd)
        };
        #[cfg(not(feature = "daemon"))]
        let (eff_pid, detected_cwd) = (pid, None);
        (eff_handle, eff_pid, detected_cwd)
    } else if parsed_transport == TransportKind::RexBlock {
        let raw_handle = handle
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .or_else(|| {
                std::env::var("REX_BLOCK")
                    .ok()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            });
        let eff_handle = raw_handle.map(|h| {
            if h.starts_with("rex://") {
                h
            } else {
                format!("rex://{h}")
            }
        });
        #[cfg(feature = "daemon")]
        let (eff_pid, detected_cwd) = {
            let mut eff_pid = pid;
            let mut detected_cwd: Option<String> = None;
            if let Some(ref rex_handle) = eff_handle
                && (eff_pid.is_none() || cwd.is_none())
                && let Some(meta) = orbitd::query_rex_block_meta_sync(
                    rex_handle,
                    bind_transport_cfg.rex_bin.as_deref(),
                )
            {
                if eff_pid.is_none() {
                    eff_pid = meta.pid;
                }
                if cwd.is_none() {
                    detected_cwd = meta.cwd;
                }
            }
            (eff_pid, detected_cwd)
        };
        #[cfg(not(feature = "daemon"))]
        let (eff_pid, detected_cwd) = (pid, None);
        (eff_handle, eff_pid, detected_cwd)
    } else if parsed_transport == TransportKind::HerdrPane {
        let raw_handle = handle
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .or_else(|| {
                std::env::var("HERDR_PANE_ID")
                    .ok()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            });
        let herdr_session = std::env::var("HERDR_SESSION")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("default"));
        let eff_handle = raw_handle.map(|h| {
            if h.starts_with("herdr://") || h.contains('/') {
                if h.starts_with("herdr://") {
                    h
                } else {
                    format!("herdr://{h}")
                }
            } else if let Some(ref sess) = herdr_session {
                format!("herdr://{sess}/{h}")
            } else {
                format!("herdr://{h}")
            }
        });
        #[cfg(feature = "daemon")]
        let (eff_pid, detected_cwd) = {
            let mut eff_pid = pid;
            let mut detected_cwd: Option<String> = None;
            if let Some(ref herdr_handle) = eff_handle
                && (eff_pid.is_none() || cwd.is_none())
                && let Some(meta) = orbitd::query_herdr_pane_meta_sync(
                    herdr_handle,
                    bind_transport_cfg.herdr_bin.as_deref(),
                )
            {
                if eff_pid.is_none() {
                    eff_pid = meta.pid;
                }
                if cwd.is_none() {
                    detected_cwd = meta.cwd;
                }
            }
            (eff_pid, detected_cwd)
        };
        #[cfg(not(feature = "daemon"))]
        let (eff_pid, detected_cwd) = (pid, None);
        (eff_handle, eff_pid, detected_cwd)
    } else {
        (handle, pid, None)
    };
    let (resolved_acp_session, effective_cwd) = if latest || new_session {
        resolve_bind_acp_session(
            &root,
            &bind_cwd,
            harness.as_deref(),
            latest,
            new_session,
            acp_timeout,
        )?
    } else if cwd.is_some() {
        (acp_session, Some(bind_cwd.display().to_string()))
    } else if task_ws.is_worktree {
        if let Some(ref dcwd) = detected_terminal_cwd {
            let dcanon = fs::canonicalize(dcwd).unwrap_or_else(|_| PathBuf::from(dcwd));
            if dcanon != task_ws_path {
                eprintln!(
                    "WARN: detected terminal cwd {} differs from task '{}' workspace {}; binding seat to task Workspace: {}",
                    dcanon.display(),
                    task,
                    task_ws.path,
                    task_ws.path
                );
            }
        }
        (acp_session, Some(task_ws_path.display().to_string()))
    } else if let Some(dcwd) = detected_terminal_cwd {
        (acp_session, Some(dcwd))
    } else if parsed_transport == TransportKind::Acp {
        (acp_session, Some(bind_cwd.display().to_string()))
    } else {
        (acp_session, None)
    };
    let effective_cwd = effective_cwd.map(|raw| {
        orbit_core::v5::acp_catalog::normalize_acp_cwd(Path::new(&raw))
            .display()
            .to_string()
    });
    if let Some(ref eff_cwd) = effective_cwd {
        let eff_canon = canonical_path_string(Path::new(eff_cwd));
        let nonterminal_ids: Vec<String> = ro
            .list_tasks(false)?
            .into_iter()
            .map(|t| t.task_id)
            .collect();
        let mut collisions = Vec::new();
        for seat in list_sessions(&root, None).unwrap_or_default() {
            if seat.task_id == task || seat.liveness != LivenessState::Live {
                continue;
            }
            if !nonterminal_ids.iter().any(|id| id == &seat.task_id) {
                continue;
            }
            if let Some(scwd) = seat.cwd.as_deref().map(str::trim).filter(|c| !c.is_empty())
                && canonical_path_string(Path::new(scwd)) == eff_canon
            {
                collisions.push(format!(
                    "{}/{} ({})",
                    seat.task_id, seat.role, seat.session_id
                ));
            }
        }
        if !collisions.is_empty() {
            eprintln!(
                "WARN: cwd {} is shared with live seat(s) on another non-terminal task: {}; use one worktree + branch per task",
                eff_canon,
                collisions.join(", ")
            );
        }
    }
    let canonical_harness = if parsed_transport == TransportKind::Acp {
        harness.map(|raw| {
            find_acp_harness(&raw, Some(&root))
                .map(|s| s.id)
                .unwrap_or(raw)
        })
    } else {
        harness
    };
    let record = orbit_actions::bind_seat(
        &root,
        BindRoleRequest {
            task_id: task,
            role,
            session_id: session,
            harness: canonical_harness,
            transport: parsed_transport,
            handle: resolved_handle,
            acp_session_id: resolved_acp_session,
            cwd: effective_cwd,
            model: model
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            thinking: thinking
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            host,
            pid: resolved_pid,
            replace,
            liveness_override: None,
        }
        .with_slot(slot.as_deref())?,
        lock_timeout,
    )?;
    if matches!(
        parsed_transport,
        TransportKind::RexBlock | TransportKind::HerdrPane | TransportKind::TmuxPane
    ) && record
        .handle
        .as_deref()
        .is_some_and(|h| !h.trim().is_empty() && !h.starts_with("remote:"))
        && record.liveness == LivenessState::Unverifiable
        && resolved_pid.is_none()
    {
        eprintln!(
            "WARN: local {} handle '{}' bound with liveness=unverifiable because multiplexer metadata (pid/cwd) could not be probed (e.g. sandboxed shell); always-on wakes will fail closed until rebound outside the sandbox or with --pid <PID>",
            record.transport.as_str(),
            record.handle.as_deref().unwrap_or("")
        );
    }
    match resolve_output_format(format) {
        OutputFormat::Json => print_json(&record)?,
        OutputFormat::Text => {
            println!("{}", format_bind_text(&record));
            if let Ok(registry) = RoleRegistry::load(&root, Some(&record.task_id))
                && let Some(spec) = registry.get(&record.role)
            {
                println!("Role '{}': {}", spec.id, spec.description);
            }
            if record.role != "planner"
                && record.role != "solo"
                && let Ok(task_seats) = list_sessions(&root, Some(&record.task_id))
                && let Some(planner) = task_seats
                    .iter()
                    .find(|s| s.role == "planner" && s.liveness == LivenessState::Live)
            {
                println!(
                    "Tip: planner '{}' is live; announce your seat with `orbit notify --task {} --to {} --by {} --msg \"Joined as {}\"`",
                    planner.session_id,
                    record.task_id,
                    planner.seat_key(),
                    record.session_id,
                    record.seat_key()
                );
            }
        }
    }
    Ok(0)
}

/// Resolve a bound seat by explicit `<role>:<slot>` / `seat_key` first, then by an unambiguous
/// bare role; bare roles with >=2 bound seats fail loudly listing all seat keys.
pub(crate) fn resolve_target_seat(
    root: &Path,
    task: &str,
    role: Option<&str>,
    seat: Option<&str>,
) -> Result<SessionRecord, OrbitError> {
    let seats = list_sessions(root, Some(task))?;
    let available = || {
        seats
            .iter()
            .map(|s| s.seat_key())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if seats.is_empty() {
        return Err(OrbitError::invalid(format!(
            "no bound seats on task '{task}'; run `orbit seats --task {task}`"
        )));
    }
    if let Some(seat_raw) = seat.map(str::trim).filter(|s| !s.is_empty()) {
        let key = SeatKey::parse(seat_raw)?.as_key();
        if let Some(found) = seats.iter().find(|s| s.seat_key() == key) {
            return Ok(found.clone());
        }
        if let Some(found) = seats.iter().find(|s| s.session_id == seat_raw) {
            return Ok(found.clone());
        }
        return Err(OrbitError::invalid(format!(
            "seat '{key}' is not bound on task '{task}' (bound: {})",
            available()
        )));
    }
    let role_raw = role
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OrbitError::invalid("pass --role <role> or --seat <role>:<slot>"))?;
    let lower = role_raw.to_ascii_lowercase();
    if lower.contains(':') {
        let key = SeatKey::parse(&lower)?.as_key();
        if let Some(found) = seats.iter().find(|s| s.seat_key() == key) {
            return Ok(found.clone());
        }
        return Err(OrbitError::invalid(format!(
            "seat '{key}' is not bound on task '{task}' (bound: {})",
            available()
        )));
    }
    let matching: Vec<&SessionRecord> = seats.iter().filter(|s| s.role == lower).collect();
    match matching.as_slice() {
        [] => Err(OrbitError::invalid(format!(
            "role '{lower}' is not bound on task '{task}'; run `orbit seats --task {task}` (bound: {})",
            available()
        ))),
        [only] => Ok((*only).clone()),
        many => {
            let keys = many
                .iter()
                .map(|s| s.seat_key())
                .collect::<Vec<_>>()
                .join(", ");
            Err(OrbitError::invalid(format!(
                "role '{lower}' is ambiguous on task '{task}' (matches {keys}); pass --seat <seat_key> or --role <role>:<slot>"
            )))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_seat_retire_command(
    root: &Path,
    task: String,
    seat: String,
    by: String,
    next: Option<String>,
    release_claims: bool,
    force: bool,
    format: Option<OutputFormat>,
    lock_timeout: f64,
) -> Result<i32, OrbitError> {
    let outcome = orbit_actions::retire_seat(
        root,
        orbit_actions::RetireSeatAction {
            task_id: task,
            actor: by,
            seat,
            new_next: next,
            release_claims,
            force,
        },
        lock_timeout,
    )?;
    match resolve_output_format(format) {
        OutputFormat::Json => print_json(&json!({
            "task": outcome.task_id,
            "kind": "seat_retired",
            "seat_key": outcome.seat_key,
            "session_id": outcome.session_id,
            "new_next": outcome.new_next,
            "released_claim_ids": outcome.released_claim_ids,
            "cancelled_wakes": outcome.cancelled_wakes,
            "event_id": outcome.event_id,
            "state": outcome.state.state.as_str(),
            "next": outcome.state.next,
        }))?,
        OutputFormat::Text => {
            println!(
                "Retired seat {}/{} (session {})",
                outcome.task_id, outcome.seat_key, outcome.session_id
            );
            if let Some(ref next) = outcome.new_next {
                println!("  Next: {next}");
            }
            if !outcome.released_claim_ids.is_empty() {
                println!(
                    "  Released claims: {}",
                    outcome.released_claim_ids.join(", ")
                );
            }
            if outcome.cancelled_wakes > 0 {
                println!("  Cancelled queued wakes: {}", outcome.cancelled_wakes);
            }
        }
    }
    Ok(0)
}

pub(crate) fn dispatch(cli: &Cli, command: Commands) -> Result<i32, OrbitError> {
    let acp_timeout = cli.acp_timeout();
    let lock_timeout = cli.lock_timeout();
    match command {
        Commands::Bind {
            task,
            role,
            slot,
            session,
            harness,
            transport,
            handle,
            acp_session,
            latest,
            new_session,
            cwd,
            model,
            thinking,
            host,
            pid,
            replace,
            format,
        } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            run_bind_command(
                &root,
                task,
                role,
                slot,
                session,
                harness,
                transport,
                handle,
                acp_session,
                latest,
                new_session,
                cwd,
                model,
                thinking,
                host,
                pid,
                replace,
                format,
                acp_timeout,
                lock_timeout,
            )
        }
        Commands::Unbind {
            task,
            role,
            slot,
            seat,
            session,
            force,
            next,
            release_claims,
            retire,
            format,
        } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            let use_safe_retire = retire || seat.is_some() || next.is_some() || release_claims;
            let target = match (role, seat) {
                (Some(_), Some(_)) => {
                    return Err(OrbitError::invalid(
                        "pass either --role or --seat, not both",
                    ));
                }
                (None, None) => {
                    return Err(OrbitError::invalid("--role or --seat is required"));
                }
                (Some(role), None) => SeatKey::from_parts(&role, slot.as_deref())?.as_key(),
                (None, Some(seat)) => {
                    if slot.is_some() {
                        return Err(OrbitError::invalid("--slot cannot be combined with --seat"));
                    }
                    SeatKey::parse(&seat)?.as_key()
                }
            };
            if use_safe_retire {
                let actor = session.clone().unwrap_or_else(|| "human".to_string());
                return run_seat_retire_command(
                    &root,
                    task,
                    target,
                    actor,
                    next,
                    release_claims,
                    force,
                    format,
                    lock_timeout,
                );
            }
            let removed = orbit_actions::unbind_seat(
                &root,
                UnbindRoleRequest {
                    task_id: task,
                    role: target,
                    session_id: session,
                    force,
                },
                lock_timeout,
            )?;
            match resolve_output_format(format) {
                OutputFormat::Json => print_json(&removed)?,
                OutputFormat::Text => println!("{}", format_unbind_text(&removed)),
            }
            Ok(0)
        }
        Commands::Seats { task, format } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            let seats = list_sessions(&root, task.as_deref())?;
            match resolve_output_format(format) {
                OutputFormat::Json => print_json(&seats)?,
                OutputFormat::Text => {
                    if seats.is_empty() {
                        println!("(no bound seats)");
                    } else {
                        for s in &seats {
                            let label = if s.slot.is_some() {
                                s.seat_key()
                            } else {
                                s.role.clone()
                            };
                            println!(
                                "{} {}={} [{}] transport={}",
                                s.task_id,
                                label,
                                s.session_id,
                                s.liveness.as_str(),
                                s.transport.as_str()
                            );
                        }
                    }
                }
            }
            Ok(0)
        }
        Commands::Seat { action } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            match action {
                SeatCommands::Retire {
                    task,
                    seat,
                    by,
                    next,
                    release_claims,
                    force,
                    format,
                } => run_seat_retire_command(
                    &root,
                    task,
                    seat,
                    by,
                    next,
                    release_claims,
                    force,
                    format,
                    lock_timeout,
                ),
            }
        }
        _ => Err(OrbitError::invalid("internal dispatch error")),
    }
}
