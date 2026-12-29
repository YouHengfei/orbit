use super::*;

/// Initialize an Orbit workspace in `root` via the current `orbit` executable.
pub fn execute_init_workspace(root: &Path) -> MutationOutcome {
    run_orbit_daemon_subcommand(root, &["init"], "init")
}

/// Create a new v5 task in `root` via the current `orbit` executable.
pub fn execute_create_task(root: &Path, req: &crate::app::CreateTaskAction) -> MutationOutcome {
    let by = if req.mode == "solo" {
        "solo"
    } else {
        "planner"
    };
    let label = format!("create_task:{}", req.task_id);
    run_orbit_daemon_subcommand(
        root,
        &[
            "init-task",
            "--task",
            &req.task_id,
            "--goal",
            &req.goal,
            "--by",
            by,
            "--mode",
            &req.mode,
            "--execution",
            &req.execution_mode,
        ],
        &label,
    )
}

/// Start `orbitd` in the background via the current `orbit` executable.
pub fn execute_start_daemon(root: &Path) -> MutationOutcome {
    run_orbit_daemon_subcommand(root, &["daemon", "start", "--background"], "orbitd")
}

/// Stop `orbitd` cleanly via the current `orbit` executable.
pub fn execute_stop_daemon(root: &Path) -> MutationOutcome {
    run_orbit_daemon_subcommand(root, &["daemon", "stop"], "orbitd")
}

fn run_orbit_daemon_subcommand(root: &Path, args: &[&str], label: &str) -> MutationOutcome {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            return MutationOutcome {
                ok: false,
                exit_code: 1,
                label: label.into(),
                message: format!("Failed to locate orbit binary: {e}"),
            };
        }
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .arg("--root")
        .arg(root)
        .args(["--format", "text"]);
    match cmd.output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let message = if !stdout.is_empty() {
                stdout.lines().next().unwrap_or(&stdout).to_string()
            } else if !stderr.is_empty() {
                stderr.lines().next().unwrap_or(&stderr).to_string()
            } else if out.status.success() {
                "orbitd updated".to_string()
            } else {
                format!("orbitd command exited with {}", out.status)
            };
            MutationOutcome {
                ok: out.status.success(),
                exit_code: out.status.code().unwrap_or(1),
                label: label.into(),
                message,
            }
        }
        Err(e) => MutationOutcome {
            ok: false,
            exit_code: 1,
            label: label.into(),
            message: format!("Failed to run orbit daemon command: {e}"),
        },
    }
}
