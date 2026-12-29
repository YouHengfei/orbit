//! `orbit watch` command handler.

use std::path::Path;

#[cfg(feature = "daemon")]
use orbit_core::install::resolve_effective_transport_settings;
use orbit_core::{OrbitError, resolve_root};
#[cfg(feature = "daemon")]
use serde_json::json;

use crate::cli::*;
use crate::commands::seat::resolve_target_seat;
#[cfg(feature = "daemon")]
use crate::output::*;

pub(crate) fn handle_watch_command(
    root: &Path,
    task: &str,
    role: Option<&str>,
    seat: Option<&str>,
    exec: bool,
    format: OutputFormat,
) -> Result<i32, OrbitError> {
    let seat = resolve_target_seat(root, task, role, seat)?;

    #[cfg(feature = "daemon")]
    {
        let eff_transport = resolve_effective_transport_settings(Some(root));
        let cfg = orbitd::TransportConfig::from_effective(&eff_transport);
        let target = orbitd::resolve_watch_target(&seat, &cfg);
        let seat_model = orbitd::seat_model_for(seat.transport);

        if exec {
            match target {
                orbitd::WatchTarget::ExternalCommand { cmd, args, .. } => {
                    let status = std::process::Command::new(&cmd).args(&args).status()?;
                    return Ok(status.code().unwrap_or(1));
                }
                orbitd::WatchTarget::NativeProtocolEndpoint {
                    endpoint, term_id, ..
                } => {
                    return Err(OrbitError::invalid(format!(
                        "native protocol attach ({endpoint} / {term_id}) is not yet wired to --exec"
                    )));
                }
                orbitd::WatchTarget::NotSupported { reason } => {
                    return Err(OrbitError::invalid(reason));
                }
            }
        }

        match format {
            OutputFormat::Json => {
                print_json(&json!({
                    "task_id": seat.task_id,
                    "role": seat.role,
                    "seat_key": seat.seat_key(),
                    "session_id": seat.session_id,
                    "harness": seat.harness,
                    "transport": seat.transport.as_str(),
                    "seat_model": seat_model,
                    "seat_model_label": seat_model.display_label(),
                    "liveness": seat.liveness.as_str(),
                    "handle": seat.handle,
                    "watch_target": target,
                }))?;
            }
            OutputFormat::Text => {
                let label = if seat.slot.is_some() {
                    seat.seat_key()
                } else {
                    seat.role.clone()
                };
                println!(
                    "Seat: {} {}={} [{}] ({} / {})",
                    seat.task_id,
                    label,
                    seat.session_id,
                    seat.liveness.as_str(),
                    seat.transport.as_str(),
                    seat_model.display_label()
                );
                match target {
                    orbitd::WatchTarget::ExternalCommand { cmd, args, label } => {
                        let shell_quote = |tok: &str| -> String {
                            if tok.is_empty()
                                || tok.bytes().any(|b| {
                                    b.is_ascii_whitespace()
                                        || matches!(
                                            b,
                                            b'\''
                                                | b'"'
                                                | b'\\'
                                                | b'$'
                                                | b'`'
                                                | b';'
                                                | b'&'
                                                | b'|'
                                                | b'<'
                                                | b'>'
                                                | b'('
                                                | b')'
                                                | b'*'
                                                | b'?'
                                                | b'['
                                                | b']'
                                                | b'#'
                                                | b'~'
                                        )
                                })
                            {
                                format!("'{}'", tok.replace('\'', "'\\''"))
                            } else {
                                tok.to_string()
                            }
                        };
                        let full = std::iter::once(cmd)
                            .chain(args)
                            .map(|t| shell_quote(&t))
                            .collect::<Vec<_>>()
                            .join(" ");
                        println!("Watch: {label}");
                        println!("Command: {full}");
                    }
                    orbitd::WatchTarget::NativeProtocolEndpoint {
                        endpoint,
                        term_id,
                        role,
                    } => {
                        println!(
                            "Watch: native orbit-protocol ({endpoint}, term_id={term_id}, role={role:?})"
                        );
                    }
                    orbitd::WatchTarget::NotSupported { reason } => {
                        println!("Watch: not supported — {reason}");
                    }
                }
            }
        }
        Ok(0)
    }
    #[cfg(not(feature = "daemon"))]
    {
        let _ = (exec, format, seat);
        Err(OrbitError::invalid(
            "orbit watch requires the `daemon` feature enabled at compile time",
        ))
    }
}

pub(crate) fn dispatch(cli: &Cli, command: Commands) -> Result<i32, OrbitError> {
    match command {
        Commands::Watch {
            task,
            role,
            seat,
            exec,
            format,
        } => {
            let root = resolve_root(cli.root.as_deref(), None)?;
            handle_watch_command(&root, &task, role.as_deref(), seat.as_deref(), exec, format)
        }
        _ => Err(OrbitError::invalid("internal dispatch error")),
    }
}
