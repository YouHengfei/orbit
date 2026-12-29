//! `orbit tui` command handler.

use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};

use orbit_core::{OrbitError, resolve_root, validate_canonical_root};

use crate::cli::*;

/// Resolve the target directory for `orbit tui`.
///
/// - Initialized Orbit workspaces (Git or non-Git) resolve immediately.
/// - Uninitialized Git repos or plain folders resolve on interactive non-readonly terminals
///   so `orbit-tui` can display its native `WorkspaceInit` popup modal.
/// - `--readonly` and non-interactive invocations remain fail-closed outside Orbit workspaces.
pub(crate) fn resolve_root_for_tui(
    cli_root: Option<&Path>,
    readonly: bool,
) -> Result<PathBuf, OrbitError> {
    let interactive = !readonly && io::stdin().is_terminal() && io::stdout().is_terminal();

    match resolve_root(cli_root, None) {
        Ok(root) => Ok(root),
        Err(err) => {
            if !interactive {
                return Err(err);
            }
            match cli_root {
                Some(p) => validate_canonical_root(p),
                None => {
                    let cwd = std::env::current_dir()?;
                    let canon = fs::canonicalize(&cwd).unwrap_or(cwd);
                    validate_canonical_root(&canon)
                }
            }
        }
    }
}

#[cfg(feature = "tui")]
pub(crate) fn handle_tui_command(
    root: PathBuf,
    task: Option<String>,
    readonly: bool,
    popup: bool,
    inline: bool,
    ascii: bool,
    theme: Option<String>,
) -> Result<(), OrbitError> {
    orbit_tui::run(orbit_tui::TuiOptions {
        root,
        task,
        readonly,
        popup,
        inline,
        ascii,
        theme,
    })
}

#[cfg(not(feature = "tui"))]
fn handle_tui_command(
    _root: PathBuf,
    _task: Option<String>,
    _readonly: bool,
    _popup: bool,
    _inline: bool,
    _ascii: bool,
    _theme: Option<String>,
) -> Result<(), OrbitError> {
    Err(OrbitError::invalid(
        "orbit-cli was compiled without the `tui` feature; rebuild with `--features tui`",
    ))
}

pub(crate) fn dispatch(cli: &Cli, command: Commands) -> Result<i32, OrbitError> {
    match command {
        Commands::Tui {
            task,
            readonly,
            popup,
            inline,
            ascii,
            theme,
        } => {
            let root = resolve_root_for_tui(cli.root.as_deref(), readonly)?;
            handle_tui_command(root, task, readonly, popup, inline, ascii, theme)?;
            Ok(0)
        }
        _ => Err(OrbitError::invalid("internal dispatch error")),
    }
}
