//! `orbit role` registry management and `orbit notify` non-owning ping commands.

use orbit_actions::{
    NotifyAction, NotifyOutcome, RegisterRoleAction, RoleStatusAction, list_roles, notify_seat,
    register_role, restore_role, retire_role, show_role,
};
use orbit_core::v5::roles::RoleScope;
use orbit_core::{OrbitError, resolve_root};
use serde_json::json;

use crate::cli::*;
use crate::commands::seat::{commit_cli_roster_delta, prepare_cli_write_roster_delta};
use crate::output::*;

fn print_role_list_text(roles: &[orbit_core::v5::roles::RoleSpec]) {
    for r in roles {
        println!(
            "{:<18} [{}/{}] {}",
            r.id,
            r.scope.as_str(),
            r.status.as_str(),
            r.description
        );
    }
}

fn print_role_list_compact(roles: &[orbit_core::v5::roles::RoleSpec]) {
    for r in roles {
        println!(
            "{} | {} | {} | {}",
            r.id,
            r.scope.as_str(),
            r.status.as_str(),
            r.description
        );
    }
}

pub(crate) fn dispatch(cli: &Cli, command: Commands) -> Result<i32, OrbitError> {
    let lock_timeout = cli.lock_timeout();
    match command {
        Commands::Role { action } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            match action {
                RoleCommands::List { task, all, format } => {
                    let roles = list_roles(&root, task.as_deref(), None, all)?;
                    let fmt = match format {
                        Some(f) => f,
                        None => match resolve_output_format(None) {
                            OutputFormat::Json => RoleListFormat::Json,
                            OutputFormat::Text => RoleListFormat::Text,
                        },
                    };
                    match fmt {
                        RoleListFormat::Json => print_json(&roles)?,
                        RoleListFormat::Text => print_role_list_text(&roles),
                        RoleListFormat::Compact => print_role_list_compact(&roles),
                    }
                }
                RoleCommands::Show { id, task, format } => {
                    let spec = show_role(&root, task.as_deref(), None, &id)?;
                    match resolve_output_format(format) {
                        OutputFormat::Json => print_json(&spec)?,
                        OutputFormat::Text => {
                            println!("id: {}", spec.id);
                            println!("scope: {}", spec.scope.as_str());
                            println!("status: {}", spec.status.as_str());
                            println!("description: {}", spec.description);
                            println!(
                                "brief: {}",
                                if spec.brief.trim().is_empty() {
                                    "-"
                                } else {
                                    spec.brief.as_str()
                                }
                            );
                            println!(
                                "source: {}",
                                spec.source_path.as_deref().unwrap_or("builtin")
                            );
                        }
                    }
                }
                RoleCommands::Register {
                    id,
                    desc,
                    brief,
                    brief_file,
                    scope,
                    task,
                    format,
                } => {
                    let parsed_scope = RoleScope::parse_writable(&scope)?;
                    if parsed_scope == RoleScope::Task && task.is_none() {
                        return Err(OrbitError::invalid("--task is required when --scope task"));
                    }
                    let brief_text = match (brief, brief_file) {
                        (Some(b), None) => b,
                        (None, Some(path)) => read_text_flag(None, Some(path), "--brief")?,
                        (None, None) => String::new(),
                        (Some(_), Some(_)) => {
                            return Err(OrbitError::invalid(
                                "pass either --brief or --brief-file, not both",
                            ));
                        }
                    };
                    let spec = register_role(
                        &root,
                        RegisterRoleAction {
                            scope: parsed_scope,
                            task_id: task,
                            global_roles_dir: None,
                            id,
                            description: desc,
                            brief: brief_text,
                        },
                    )?;
                    match resolve_output_format(format) {
                        OutputFormat::Json => print_json(&spec)?,
                        OutputFormat::Text => println!(
                            "Registered role '{}' [{}/{}]: {}",
                            spec.id,
                            spec.scope.as_str(),
                            spec.status.as_str(),
                            spec.description
                        ),
                    }
                }
                RoleCommands::Retire {
                    id,
                    scope,
                    task,
                    format,
                } => {
                    let parsed_scope = RoleScope::parse_writable(&scope)?;
                    if parsed_scope == RoleScope::Task && task.is_none() {
                        return Err(OrbitError::invalid("--task is required when --scope task"));
                    }
                    let spec = retire_role(
                        &root,
                        RoleStatusAction {
                            scope: parsed_scope,
                            task_id: task,
                            global_roles_dir: None,
                            id,
                        },
                    )?;
                    match resolve_output_format(format) {
                        OutputFormat::Json => print_json(&spec)?,
                        OutputFormat::Text => println!(
                            "Retired role '{}' [{}/{}]",
                            spec.id,
                            spec.scope.as_str(),
                            spec.status.as_str()
                        ),
                    }
                }
                RoleCommands::Restore {
                    id,
                    scope,
                    task,
                    format,
                } => {
                    let parsed_scope = RoleScope::parse_writable(&scope)?;
                    if parsed_scope == RoleScope::Task && task.is_none() {
                        return Err(OrbitError::invalid("--task is required when --scope task"));
                    }
                    let spec = restore_role(
                        &root,
                        RoleStatusAction {
                            scope: parsed_scope,
                            task_id: task,
                            global_roles_dir: None,
                            id,
                        },
                    )?;
                    match resolve_output_format(format) {
                        OutputFormat::Json => print_json(&spec)?,
                        OutputFormat::Text => println!(
                            "Restored role '{}' [{}/{}]",
                            spec.id,
                            spec.scope.as_str(),
                            spec.status.as_str()
                        ),
                    }
                }
            }
            Ok(0)
        }
        Commands::Notify {
            task,
            target,
            by,
            msg,
            force,
            op_id,
            format,
        } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            let outcome = notify_seat(
                &root,
                NotifyAction {
                    task_id: task.clone(),
                    actor: by.clone(),
                    target: target.clone(),
                    msg,
                    force,
                    op_id,
                },
                lock_timeout,
            )?;
            let roster_sync = prepare_cli_write_roster_delta(&root, &task, &by, lock_timeout);
            match outcome {
                NotifyOutcome::Enqueued {
                    ticket_id,
                    target_role,
                    target_seat,
                    hop_count,
                    max_hops,
                    event_id,
                } => match resolve_output_format(format) {
                    OutputFormat::Json => {
                        let mut payload = json!({
                            "status": "enqueued",
                            "ticket_id": ticket_id,
                            "task": task,
                            "target_role": target_role,
                            "target_seat": target_seat,
                            "session_id": target_seat,
                            "hop_count": hop_count,
                            "max_hops": max_hops,
                            "event_id": event_id,
                            "force": force,
                        });
                        if let Some((_, ref delta)) = roster_sync
                            && delta.changed
                        {
                            payload["team_delta"] =
                                serde_json::to_value(delta).unwrap_or(serde_json::Value::Null);
                        }
                        print_json(&payload)?;
                    }
                    OutputFormat::Text => {
                        let target_label = if target.contains(':') {
                            target.as_str()
                        } else {
                            target_role.as_str()
                        };
                        println!(
                            "Enqueued{} notify {} for {}/{} (seat {}, hops {}/{})",
                            if force { " forced" } else { "" },
                            ticket_id,
                            task,
                            target_label,
                            target_seat,
                            hop_count,
                            max_hops
                        );
                        if let Some((_, ref delta)) = roster_sync
                            && let Some(notice) = delta.cli_notice()
                        {
                            println!("  {notice}");
                        }
                    }
                },
                NotifyOutcome::HumanGateCard {
                    reason_code,
                    card_id,
                    detail,
                } => match resolve_output_format(format) {
                    OutputFormat::Json => {
                        let mut payload = json!({
                            "status": "human_gate_card",
                            "task": task,
                            "target": target,
                            "reason_code": reason_code,
                            "card_id": card_id,
                            "detail": detail,
                        });
                        if let Some((_, ref delta)) = roster_sync
                            && delta.changed
                        {
                            payload["team_delta"] =
                                serde_json::to_value(delta).unwrap_or(serde_json::Value::Null);
                        }
                        print_json(&payload)?;
                    }
                    OutputFormat::Text => {
                        println!("Notify paused ({reason_code}, card {card_id}): {detail}");
                        if let Some((_, ref delta)) = roster_sync
                            && let Some(notice) = delta.cli_notice()
                        {
                            println!("  {notice}");
                        }
                    }
                },
            }
            if let Some((ref seat_key, ref delta)) = roster_sync {
                commit_cli_roster_delta(&root, &task, seat_key, delta);
            }
            Ok(0)
        }
        _ => Err(OrbitError::invalid("internal dispatch error")),
    }
}
