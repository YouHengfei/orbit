#![cfg(unix)]

//! End-to-end CLI tests for RFC 0007 `orbit role`, `orbit notify`, multi-seat bind/seats,
//! seat-scoped watch/wake resolution, and `orbit seat retire` / `orbit unbind --retire`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn orbit_bin() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_orbit"))
}

struct TempArea {
    base: PathBuf,
    root: PathBuf,
    config: PathBuf,
    cache: PathBuf,
    trust_file: PathBuf,
}

impl TempArea {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos();
        let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "orbit-role-cli-{tag}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&base).expect("create temp area");
        let base = fs::canonicalize(&base).expect("canonical temp area");
        let root = base.join("root");
        fs::create_dir_all(&root).expect("create temp root");
        let root = fs::canonicalize(&root).expect("canonical temp root");
        let config = base.join("config");
        fs::create_dir_all(&config).expect("create config dir");
        let cache = base.join("cache");
        let trust_file = base.join("trust.json");
        Self {
            base,
            root,
            config,
            cache,
            trust_file,
        }
    }

    fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempArea {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn orbit(area: &TempArea, args: &[&str]) -> Output {
    let mut cmd = Command::new(orbit_bin());
    cmd.arg("--root").arg(area.root()).args(args);
    cmd.env("ORBIT_CONFIG_DIR", &area.config);
    cmd.env("ORBIT_HOME", &area.base);
    cmd.env("ORBIT_TRUST_FILE", &area.trust_file);
    cmd.env("ORBIT_CACHE_DIR", &area.cache);
    cmd.env("ORBIT_COORD_SCRIPT", area.base.join("missing-coord.py"));
    cmd.env("PYTHONDONTWRITEBYTECODE", "1");
    cmd.env_remove("ORBIT_TARGET_ROOT");
    cmd.env_remove("ORBIT_REPO_DIR");
    cmd.output().expect("run orbit CLI")
}

fn assert_exit(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "expected exit {expected}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON ({err}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn stderr_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stderr).unwrap_or_else(|err| {
        panic!(
            "stderr is not JSON ({err}): {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn success_json(output: &Output) -> Value {
    assert_exit(output, 0);
    stdout_json(output)
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(
        &fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

fn state_path(root: &Path, task_id: &str) -> PathBuf {
    root.join(".orbit/tasks").join(task_id).join("state.json")
}

fn events_text(root: &Path, task_id: &str) -> String {
    fs::read_to_string(root.join(".orbit/tasks").join(task_id).join("events.jsonl"))
        .expect("read events.jsonl")
}

fn init_task(area: &TempArea, task_id: &str) {
    let out = success_json(&orbit(
        area,
        &[
            "init-task",
            "--task",
            task_id,
            "--goal",
            "Role registry CLI E2E",
            "--by",
            "planner/p1",
            "--mode",
            "cowork",
            "--format",
            "json",
        ],
    ));
    assert_eq!(out["task_id"], task_id);
}

#[test]
fn role_cli_register_list_show_retire_restore_and_strict_frontmatter() {
    let area = TempArea::new("role-cmd");

    // 1. Register a repo-scoped custom role.
    let registered = success_json(&orbit(
        &area,
        &[
            "role",
            "register",
            "security_reviewer",
            "--desc",
            "Audit auth and secrets boundaries",
            "--brief",
            "Check trust boundaries and credential handling.",
            "--scope",
            "repo",
            "--format",
            "json",
        ],
    ));
    assert_eq!(registered["id"], "security_reviewer");
    assert_eq!(registered["scope"], "repo");
    assert_eq!(registered["status"], "active");
    assert!(
        area.root()
            .join(".orbit/roles/security_reviewer/ROLE.md")
            .is_file()
    );

    // 2. List includes built-ins (incl. tracker) + the custom role.
    let listed = success_json(&orbit(&area, &["role", "list", "--format", "json"]));
    let ids: Vec<&str> = listed
        .as_array()
        .expect("role list array")
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    for expected in [
        "planner",
        "executor",
        "reviewer",
        "tracker",
        "solo",
        "security_reviewer",
    ] {
        assert!(ids.contains(&expected), "missing role {expected}: {ids:?}");
    }

    let compact = orbit(&area, &["role", "list", "--format", "compact"]);
    assert_exit(&compact, 0);
    let compact_txt = String::from_utf8_lossy(&compact.stdout);
    assert!(
        compact_txt
            .contains("security_reviewer | repo | active | Audit auth and secrets boundaries"),
        "unexpected compact list:\n{compact_txt}"
    );

    let text_list = orbit(&area, &["role", "list", "--format", "text"]);
    assert_exit(&text_list, 0);
    assert!(String::from_utf8_lossy(&text_list.stdout).contains("security_reviewer"));

    // 3. Show JSON + text.
    let shown = success_json(&orbit(
        &area,
        &["role", "show", "security_reviewer", "--format", "json"],
    ));
    assert_eq!(shown["description"], "Audit auth and secrets boundaries");
    assert_eq!(
        shown["brief"],
        "Check trust boundaries and credential handling."
    );
    let shown_txt = orbit(
        &area,
        &["role", "show", "security_reviewer", "--format", "text"],
    );
    assert_exit(&shown_txt, 0);
    let shown_txt = String::from_utf8_lossy(&shown_txt.stdout);
    assert!(shown_txt.contains("description: Audit auth and secrets boundaries"));
    assert!(shown_txt.contains("brief: Check trust boundaries and credential handling."));

    // 4. Retire hides from default list, `--all` includes it; restore brings it back.
    let retired = success_json(&orbit(
        &area,
        &[
            "role",
            "retire",
            "security_reviewer",
            "--scope",
            "repo",
            "--format",
            "json",
        ],
    ));
    assert_eq!(retired["status"], "retired");
    let active_list = success_json(&orbit(&area, &["role", "list", "--format", "json"]));
    assert!(
        active_list
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["id"] != "security_reviewer")
    );
    let all_list = success_json(&orbit(
        &area,
        &["role", "list", "--all", "--format", "json"],
    ));
    assert!(
        all_list
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "security_reviewer" && r["status"] == "retired")
    );
    let restored = success_json(&orbit(
        &area,
        &[
            "role",
            "restore",
            "security_reviewer",
            "--scope",
            "repo",
            "--format",
            "json",
        ],
    ));
    assert_eq!(restored["status"], "active");

    // 5. Strict ROLE.md frontmatter: unknown key fails loudly with exit 2.
    let broken_dir = area.root().join(".orbit/roles/broken_role");
    fs::create_dir_all(&broken_dir).expect("create broken role dir");
    fs::write(
        broken_dir.join("ROLE.md"),
        "---\nid: broken_role\ndescription: Broken role\nowner: nobody\n---\nBody\n",
    )
    .expect("write malformed ROLE.md");
    let bad = orbit(&area, &["role", "list", "--format", "json"]);
    assert_exit(&bad, 2);
    let bad_err = stderr_json(&bad);
    assert!(
        bad_err["error"]
            .as_str()
            .unwrap_or_default()
            .contains("unknown frontmatter key 'owner'"),
        "unexpected error payload: {bad_err}"
    );
}

#[test]
fn bind_slot_seats_notify_watch_seat_and_ambiguous_bare_role() {
    let area = TempArea::new("multi-seat");
    init_task(&area, "role_cli");
    let live_pid = std::process::id().to_string();

    // 1. Bind two sibling executor seats via --slot.
    let backend = success_json(&orbit(
        &area,
        &[
            "bind",
            "--task",
            "role_cli",
            "--role",
            "executor",
            "--slot",
            "backend",
            "--session",
            "executor/backend",
            "--harness",
            "pi",
            "--transport",
            "external_card",
            "--pid",
            &live_pid,
            "--format",
            "json",
        ],
    ));
    assert_eq!(backend["role"], "executor");
    assert_eq!(backend["slot"], "backend");
    assert_eq!(backend["session_id"], "executor/backend");

    let ui = success_json(&orbit(
        &area,
        &[
            "bind",
            "--task",
            "role_cli",
            "--role",
            "executor",
            "--slot",
            "ui",
            "--session",
            "executor/ui",
            "--harness",
            "pi",
            "--transport",
            "external_card",
            "--pid",
            &live_pid,
            "--format",
            "json",
        ],
    ));
    assert_eq!(ui["role"], "executor");
    assert_eq!(ui["slot"], "ui");

    // Plain bind text output also prints the concise role brief hint.
    let bound_txt = orbit(
        &area,
        &[
            "bind",
            "--task",
            "role_cli",
            "--role",
            "planner",
            "--session",
            "planner/p1",
            "--harness",
            "pi",
            "--transport",
            "external_card",
            "--pid",
            &live_pid,
            "--format",
            "text",
        ],
    );
    assert_exit(&bound_txt, 0);
    let bound_txt = String::from_utf8_lossy(&bound_txt.stdout);
    assert!(bound_txt.contains("Bound role_cli/planner -> planner/p1"));
    assert!(
        bound_txt.contains("Role 'planner':"),
        "bind text output must include role brief hint:\n{bound_txt}"
    );

    // 2. Seats text shows seat_key for slotted seats.
    let seats_txt = orbit(&area, &["seats", "--task", "role_cli", "--format", "text"]);
    assert_exit(&seats_txt, 0);
    let seats_txt = String::from_utf8_lossy(&seats_txt.stdout);
    assert!(
        seats_txt.contains("executor:backend=executor/backend"),
        "seats text must show seat_key:\n{seats_txt}"
    );
    assert!(seats_txt.contains("executor:ui=executor/ui"), "{seats_txt}");

    // 3. Notify `executor:backend` never mutates Next/state/stage.
    let before = read_json(&state_path(area.root(), "role_cli"));
    let notified = success_json(&orbit(
        &area,
        &[
            "notify",
            "--task",
            "role_cli",
            "--to",
            "executor:backend",
            "--by",
            "planner/p1",
            "--msg",
            "Sync on API contract",
            "--format",
            "json",
        ],
    ));
    assert_eq!(notified["status"], "enqueued");
    assert_eq!(notified["target_role"], "executor");
    assert_eq!(notified["target_seat"], "executor/backend");
    let ticket_id = notified["ticket_id"].as_str().expect("ticket id");
    assert!(ticket_id.starts_with("notify_"));
    let after = read_json(&state_path(area.root(), "role_cli"));
    assert_eq!(after["next"], before["next"]);
    assert_eq!(after["state"], before["state"]);
    assert_eq!(after["stage"], before["stage"]);
    assert_eq!(
        after["hop_count"].as_u64(),
        Some(before["hop_count"].as_u64().unwrap() + 1)
    );
    let inbox = fs::read_to_string(area.root().join(".orbit/inbox/executor.jsonl"))
        .expect("read executor inbox");
    let row: Value = serde_json::from_str(inbox.lines().last().expect("inbox row")).unwrap();
    assert_eq!(row["kind"], "notify");
    assert_eq!(row["target_seat"], "executor/backend");

    // 4. Watch resolves an explicit seat key.
    let watched = success_json(&orbit(
        &area,
        &[
            "watch",
            "--task",
            "role_cli",
            "--seat",
            "executor:ui",
            "--format",
            "json",
        ],
    ));
    assert_eq!(watched["seat_key"], "executor:ui");
    assert_eq!(watched["session_id"], "executor/ui");

    // 5. Bare ambiguous role errors loudly listing seat keys.
    let ambiguous = orbit(
        &area,
        &[
            "watch", "--task", "role_cli", "--role", "executor", "--format", "json",
        ],
    );
    assert_exit(&ambiguous, 2);
    let amb_err = stderr_json(&ambiguous);
    let amb_msg = amb_err["error"].as_str().unwrap_or_default();
    assert!(
        amb_msg.contains("ambiguous")
            && amb_msg.contains("executor:backend")
            && amb_msg.contains("executor:ui"),
        "ambiguous watch error must list seats: {amb_err}"
    );

    // Wake also resolves seat keys and rejects ambiguous bare role.
    let wake_seat = success_json(&orbit(
        &area,
        &[
            "wake",
            "--task",
            "role_cli",
            "--seat",
            "executor:backend",
            "--by",
            "planner/p1",
            "--msg",
            "Explicit seat wake",
            "--format",
            "json",
        ],
    ));
    assert_eq!(wake_seat["status"], "enqueued");
    assert_eq!(wake_seat["session_id"], "executor/backend");
    let wake_ambiguous = orbit(
        &area,
        &[
            "wake",
            "--task",
            "role_cli",
            "--role",
            "executor",
            "--by",
            "planner/p1",
            "--format",
            "json",
        ],
    );
    assert_exit(&wake_ambiguous, 2);
    let w_amb_err = stderr_json(&wake_ambiguous);
    assert!(
        w_amb_err["error"]
            .as_str()
            .unwrap_or_default()
            .contains("ambiguous"),
        "ambiguous wake error: {w_amb_err}"
    );
}

#[test]
fn seat_retire_refuses_stale_next_succeeds_with_next_and_cancels_wakes() {
    let area = TempArea::new("seat-retire");
    init_task(&area, "retire_cli");
    let live_pid = std::process::id().to_string();

    for (role, session) in [
        ("planner", "planner/p1"),
        ("executor:backend", "executor/backend"),
    ] {
        success_json(&orbit(
            &area,
            &[
                "bind",
                "--task",
                "retire_cli",
                "--role",
                role,
                "--session",
                session,
                "--harness",
                "pi",
                "--transport",
                "external_card",
                "--pid",
                &live_pid,
                "--format",
                "json",
            ],
        ));
    }

    // Route Next to executor:backend.
    let handoff = success_json(&orbit(
        &area,
        &[
            "handoff",
            "--task",
            "retire_cli",
            "--by",
            "planner/p1",
            "--msg",
            "Delegate backend slice",
            "--state",
            "running",
            "--next",
            "executor:backend — implement slice",
            "--no-wake",
            "--format",
            "json",
        ],
    ));
    assert_eq!(handoff["next"], "executor:backend — implement slice");

    // Queue a notify wake for the retiring seat.
    let queued = success_json(&orbit(
        &area,
        &[
            "notify",
            "--task",
            "retire_cli",
            "--to",
            "executor:backend",
            "--by",
            "planner/p1",
            "--msg",
            "Queued work ping",
            "--format",
            "json",
        ],
    ));
    let ticket_id = queued["ticket_id"].as_str().expect("ticket id").to_string();

    // 1. Refuses stale Next ownership (`seat_owns_next`) with exit 3.
    let refused = orbit(
        &area,
        &[
            "seat",
            "retire",
            "--task",
            "retire_cli",
            "--seat",
            "executor:backend",
            "--by",
            "planner/p1",
            "--format",
            "json",
        ],
    );
    assert_exit(&refused, 3);
    let refused_err = stderr_json(&refused);
    assert_eq!(refused_err["code"], "seat_owns_next", "{refused_err}");

    // 2. Retires cleanly with --next, cancels the queued notify as superseded (`seat_retired`).
    let retired = success_json(&orbit(
        &area,
        &[
            "seat",
            "retire",
            "--task",
            "retire_cli",
            "--seat",
            "executor:backend",
            "--by",
            "planner/p1",
            "--next",
            "human — review slice",
            "--format",
            "json",
        ],
    ));
    assert_eq!(retired["kind"], "seat_retired");
    assert_eq!(retired["seat_key"], "executor:backend");
    assert_eq!(retired["new_next"], "human — review slice");
    assert!(retired["cancelled_wakes"].as_u64().unwrap_or(0) >= 1);

    let state = read_json(&state_path(area.root(), "retire_cli"));
    assert_eq!(state["next"], "human — review slice");
    assert!(state["seats"].get("executor:backend").is_none());

    let effects = fs::read_to_string(area.root().join(".orbit/daemon/effects.jsonl"))
        .expect("read effects.jsonl");
    let row: Value = serde_json::from_str(effects.lines().last().expect("effect row")).unwrap();
    assert_eq!(row["ticket_id"], ticket_id);
    assert_eq!(row["status"], "superseded");
    assert!(
        row["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("seat_retired"),
        "unexpected effect detail: {row}"
    );

    let events = events_text(area.root(), "retire_cli");
    assert!(
        events.lines().any(|line| {
            let ev: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            ev["kind"] == "seat_updated"
                && ev["payload"]["action"] == "retired"
                && ev["payload"]["seat_key"] == "executor:backend"
        }),
        "expected SeatUpdated action=retired event:\n{events}"
    );

    // 3. `orbit unbind --seat ... --retire --force` routes through safe retirement too.
    success_json(&orbit(
        &area,
        &[
            "bind",
            "--task",
            "retire_cli",
            "--role",
            "executor",
            "--slot",
            "ui",
            "--session",
            "executor/ui",
            "--harness",
            "pi",
            "--transport",
            "external_card",
            "--pid",
            &live_pid,
            "--format",
            "json",
        ],
    ));
    success_json(&orbit(
        &area,
        &[
            "handoff",
            "--task",
            "retire_cli",
            "--by",
            "planner/p1",
            "--msg",
            "Delegate UI slice",
            "--state",
            "running",
            "--next",
            "executor:ui — implement UI",
            "--no-wake",
            "--format",
            "json",
        ],
    ));
    let retired_ui = success_json(&orbit(
        &area,
        &[
            "unbind",
            "--task",
            "retire_cli",
            "--seat",
            "executor:ui",
            "--retire",
            "--force",
            "--session",
            "planner/p1",
            "--format",
            "json",
        ],
    ));
    assert_eq!(retired_ui["kind"], "seat_retired");
    assert_eq!(retired_ui["seat_key"], "executor:ui");
    assert_eq!(
        retired_ui["next"],
        "human — reassign after executor:ui retired"
    );
}

#[test]
fn slice_write_scope_notices_extra_roles_and_doctor_role_validation() {
    let area = TempArea::new("dogfood_polish");
    init_task(&area, "polish_task");
    let live_pid = std::process::id().to_string();

    // 1. Bind slotted executor and tracker; verify bind text prints seat_key.
    let bind_out = orbit(
        &area,
        &[
            "bind",
            "--task",
            "polish_task",
            "--role",
            "executor",
            "--slot",
            "backend",
            "--session",
            "executor:backend/e1",
            "--transport",
            "external_card",
            "--pid",
            &live_pid,
            "--format",
            "text",
        ],
    );
    assert!(bind_out.status.success());
    let bind_txt = String::from_utf8_lossy(&bind_out.stdout);
    assert!(
        bind_txt.contains("Bound polish_task/executor:backend -> executor:backend/e1"),
        "expected seat_key in bind text: {bind_txt}"
    );

    success_json(&orbit(
        &area,
        &[
            "bind",
            "--task",
            "polish_task",
            "--role",
            "tracker",
            "--session",
            "tracker/t1",
            "--transport",
            "external_card",
            "--pid",
            &live_pid,
            "--format",
            "json",
        ],
    ));

    // 2. Sticky module slice with --write-scope projects into state.md Scope column & slice list.
    let slice_json = success_json(&orbit(
        &area,
        &[
            "slice",
            "upsert",
            "--task",
            "polish_task",
            "--slice",
            "backend",
            "--by",
            "planner/p1",
            "--owner",
            "executor:backend/e1",
            "--write-scope",
            "crates/orbit-core/**",
            "--state",
            "running",
        ],
    ));
    assert_eq!(slice_json["write_scope"], "crates/orbit-core/**");

    let list_out = orbit(
        &area,
        &["slice", "list", "--task", "polish_task", "--format", "text"],
    );
    assert!(list_out.status.success());
    let list_txt = String::from_utf8_lossy(&list_out.stdout);
    assert!(
        list_txt.contains("scope=crates/orbit-core/**"),
        "{list_txt}"
    );

    // 3. Notify projects into state.md `## Notices` and prints seat_key in text output.
    let notify_out = orbit(
        &area,
        &[
            "notify",
            "--task",
            "polish_task",
            "--to",
            "executor:backend",
            "--by",
            "planner/p1",
            "--msg",
            "Fix audit item in roles.rs",
            "--format",
            "text",
        ],
    );
    assert!(notify_out.status.success());
    let notify_txt = String::from_utf8_lossy(&notify_out.stdout);
    assert!(
        notify_txt.contains("for polish_task/executor:backend"),
        "{notify_txt}"
    );

    let board = fs::read_to_string(area.root.join(".orbit/tasks/polish_task/state.md")).unwrap();
    assert!(board.contains("| Scope |"), "{board}");
    assert!(board.contains("crates/orbit-core/**"), "{board}");
    assert!(board.contains("## Notices"), "{board}");
    assert!(
        board.contains("planner/p1 -> executor:backend — Fix audit item in roles.rs"),
        "{board}"
    );

    // 4. `orbit status --task` surfaces Extra roles (`tracker`).
    let status_out = orbit(
        &area,
        &["status", "--task", "polish_task", "--format", "text"],
    );
    assert!(status_out.status.success());
    let status_txt = String::from_utf8_lossy(&status_out.stdout);
    assert!(
        status_txt.contains("Extra roles: tracker (tracker/t1)"),
        "{status_txt}"
    );

    // 5. `orbit doctor` flags malformed ROLE.md files loudly.
    let broken_dir = area.root.join(".orbit/roles/bad_role");
    fs::create_dir_all(&broken_dir).unwrap();
    fs::write(
        broken_dir.join("ROLE.md"),
        "---\nid: bad_role\ndesc: typo\n---\nBody\n",
    )
    .unwrap();
    let doc_out = orbit(&area, &["doctor", "--format", "json"]);
    assert!(!doc_out.status.success());
    let doc_json: Value = serde_json::from_slice(&doc_out.stdout).unwrap();
    let issues = doc_json["issues"].as_array().unwrap();
    assert!(
        issues
            .iter()
            .any(|i| i.as_str().is_some_and(|s| s.contains("invalid ROLE.md"))),
        "expected doctor issue for invalid ROLE.md: {doc_json}"
    );
}

#[test]
fn peer_awareness_status_guidance_bind_tip_and_review_handoff_hint() {
    let area = TempArea::new("peer_awareness");
    init_task(&area, "peer_task");

    // Bind live planner first, then bind reviewer -> should print planner-announce tip.
    let pid = std::process::id().to_string();
    let bind_planner = orbit(
        &area,
        &[
            "bind",
            "--task",
            "peer_task",
            "--role",
            "planner",
            "--session",
            "planner/p1",
            "--transport",
            "external_card",
            "--pid",
            &pid,
            "--format",
            "text",
        ],
    );
    assert!(bind_planner.status.success());

    let bind_rev = orbit(
        &area,
        &[
            "bind",
            "--task",
            "peer_task",
            "--role",
            "reviewer",
            "--session",
            "reviewer/r1",
            "--transport",
            "external_card",
            "--pid",
            &pid,
            "--format",
            "text",
        ],
    );
    assert!(bind_rev.status.success());
    let bind_rev_txt = String::from_utf8_lossy(&bind_rev.stdout);
    assert!(
        bind_rev_txt.contains("Tip: planner 'planner/p1' is live"),
        "{bind_rev_txt}"
    );

    // `orbit status --task peer_task --role planner` surfaces bound reviewer peer + 1-line description.
    let status_out = orbit(
        &area,
        &[
            "status",
            "--task",
            "peer_task",
            "--role",
            "planner",
            "--format",
            "text",
        ],
    );
    assert!(status_out.status.success());
    let status_txt = String::from_utf8_lossy(&status_out.stdout);
    assert!(
        status_txt.contains("Bound peer reviewer (reviewer/r1, live): Independent read-only audit"),
        "{status_txt}"
    );

    // Handoff to `review` with Next=human prints non-blocking reviewer routing hint.
    let ho_human = orbit(
        &area,
        &[
            "handoff",
            "--task",
            "peer_task",
            "--by",
            "planner/p1",
            "--state",
            "review",
            "--next",
            "human — inspect changes",
            "--msg",
            "Ready for review",
            "--no-wake",
            "--format",
            "text",
        ],
    );
    assert!(ho_human.status.success());
    let ho_human_txt = String::from_utf8_lossy(&ho_human.stdout);
    assert!(
        ho_human_txt.contains("Hint: bound reviewer seat(s) present (reviewer (reviewer/r1))"),
        "{ho_human_txt}"
    );

    // Handoff to `review` targeting reviewer does NOT print the redundant hint.
    let ho_rev = orbit(
        &area,
        &[
            "handoff",
            "--task",
            "peer_task",
            "--by",
            "planner/p1",
            "--state",
            "review",
            "--to",
            "reviewer",
            "--next",
            "reviewer/r1 — audit diff",
            "--msg",
            "Dispatched to reviewer",
            "--no-wake",
            "--format",
            "text",
        ],
    );
    assert!(ho_rev.status.success());
    let ho_rev_txt = String::from_utf8_lossy(&ho_rev.stdout);
    assert!(!ho_rev_txt.contains("Hint: bound reviewer"), "{ho_rev_txt}");

    // Plain `orbit unbind --task peer_task --seat reviewer` enforces safe retirement guards
    // without needing `--retire` when `Next` still points at `reviewer/r1`.
    let unsafe_unbind = orbit(
        &area,
        &[
            "unbind",
            "--task",
            "peer_task",
            "--seat",
            "reviewer",
            "--format",
            "json",
        ],
    );
    assert_eq!(
        unsafe_unbind.status.code(),
        Some(3),
        "expected exit 3 seat_owns_next on bare `orbit unbind --seat`: {}",
        String::from_utf8_lossy(&unsafe_unbind.stderr)
    );
    let err_txt = String::from_utf8_lossy(&unsafe_unbind.stderr);
    assert!(err_txt.contains("seat_owns_next"), "{err_txt}");
}

#[test]
fn team_awareness_readonly_status_cli_write_delta_bind_notify_and_retire_cleanup() {
    let area = TempArea::new("team_awareness_e2e");
    init_task(&area, "team_cli");
    let pid = std::process::id().to_string();

    // 1. Bind live planner -> seeds planner's initial empty snapshot.
    let bind_p = orbit(
        &area,
        &[
            "bind",
            "--task",
            "team_cli",
            "--role",
            "planner",
            "--session",
            "planner/p1",
            "--transport",
            "external_card",
            "--pid",
            &pid,
            "--format",
            "text",
        ],
    );
    assert!(bind_p.status.success());
    let bind_p_txt = String::from_utf8_lossy(&bind_p.stdout);
    assert!(bind_p_txt.contains("Brief:"), "{bind_p_txt}");
    let planner_snap = area
        .root
        .join(".orbit/tasks/team_cli/roster-seen/planner.json");
    assert!(
        planner_snap.is_file(),
        "bind must seed observer baseline snapshot"
    );
    let snap_before_status = fs::read_to_string(&planner_snap).unwrap();

    // 2. Mid-task bind reviewer:security -> silent by default (no notify), prints Brief + peer planner.
    let bind_r = orbit(
        &area,
        &[
            "bind",
            "--task",
            "team_cli",
            "--role",
            "reviewer",
            "--slot",
            "security",
            "--session",
            "reviewer:security/r1",
            "--transport",
            "external_card",
            "--pid",
            &pid,
            "--format",
            "text",
        ],
    );
    assert!(bind_r.status.success());
    let bind_r_txt = String::from_utf8_lossy(&bind_r.stdout);
    assert!(bind_r_txt.contains("Brief:"), "{bind_r_txt}");
    assert!(
        bind_r_txt.contains("Bound peer planner (planner/p1, live):"),
        "{bind_r_txt}"
    );
    let rev_snap = area
        .root
        .join(".orbit/tasks/team_cli/roster-seen/reviewer.security.json");
    assert!(rev_snap.is_file());

    // 3. Read-only `orbit status --task team_cli --role planner` shows Team note WITHOUT mutating disk!
    let status_out = orbit(
        &area,
        &[
            "status", "--task", "team_cli", "--role", "planner", "--format", "text",
        ],
    );
    assert!(status_out.status.success());
    let status_txt = String::from_utf8_lossy(&status_out.stdout);
    assert!(
        status_txt.contains("Team note: Team changed: +reviewer:security."),
        "{status_txt}"
    );
    assert_eq!(
        fs::read_to_string(&planner_snap).unwrap(),
        snap_before_status,
        "read-only `orbit status` MUST NOT write roster-seen snapshot"
    );

    // 4. Write-path `orbit handoff` surfaces Team changed once and commits planner's snapshot.
    let ho1 = orbit(
        &area,
        &[
            "handoff",
            "--task",
            "team_cli",
            "--by",
            "planner/p1",
            "--state",
            "running",
            "--msg",
            "Start planning",
            "--no-wake",
            "--format",
            "text",
        ],
    );
    assert!(ho1.status.success());
    let ho1_txt = String::from_utf8_lossy(&ho1.stdout);
    assert!(
        ho1_txt.contains("Team changed: +reviewer:security. Read ## Team before assigning work."),
        "{ho1_txt}"
    );
    // Second handoff produces NO duplicate reminder.
    let ho2 = orbit(
        &area,
        &[
            "handoff",
            "--task",
            "team_cli",
            "--by",
            "planner/p1",
            "--state",
            "running",
            "--msg",
            "Continue work",
            "--no-wake",
            "--format",
            "text",
        ],
    );
    assert!(ho2.status.success());
    assert!(
        !String::from_utf8_lossy(&ho2.stdout).contains("Team changed:"),
        "second handoff should be silent once snapshot committed"
    );

    // 5. `orbit bind --notify` explicitly pings live planner.
    let bind_t = orbit(
        &area,
        &[
            "bind",
            "--task",
            "team_cli",
            "--role",
            "tracker",
            "--session",
            "tracker/t1",
            "--transport",
            "external_card",
            "--pid",
            &pid,
            "--notify",
            "--format",
            "text",
        ],
    );
    assert!(bind_t.status.success());
    let bind_t_txt = String::from_utf8_lossy(&bind_t.stdout);
    assert!(
        bind_t_txt.contains("Notified planner (planner/p1"),
        "{bind_t_txt}"
    );

    // 6. Retiring reviewer:security deletes its roster-seen snapshot file cleanly.
    let ret = orbit(
        &area,
        &[
            "seat",
            "retire",
            "--task",
            "team_cli",
            "--seat",
            "reviewer:security",
            "--by",
            "planner/p1",
            "--format",
            "json",
        ],
    );
    assert!(
        ret.status.success(),
        "retire failed: {}",
        String::from_utf8_lossy(&ret.stderr)
    );
    assert!(
        !rev_snap.exists(),
        "retiring seat must delete roster-seen/reviewer.security.json"
    );
}

#[test]
fn bind_json_defers_roster_seen_and_manual_notify_skips_cleanly() {
    let area = TempArea::new("bind_json_manual");
    let pid = std::process::id().to_string();

    // 1. Always-on task: bind reviewer:security first, then bind planner with --format json.
    let init = orbit(
        &area,
        &[
            "init-task",
            "--task",
            "json_bind_task",
            "--goal",
            "Verify JSON bind does not hide pre-existing peers",
            "--by",
            "planner/p1",
            "--mode",
            "cowork",
            "--format",
            "json",
        ],
    );
    assert!(init.status.success());

    let bind_rev = orbit(
        &area,
        &[
            "bind",
            "--task",
            "json_bind_task",
            "--role",
            "reviewer",
            "--slot",
            "security",
            "--session",
            "reviewer/s1",
            "--harness",
            "codex",
            "--transport",
            "tmux_pane",
            "--handle",
            "%71",
            "--pid",
            &pid,
            "--notify",
            "--format",
            "json",
        ],
    );
    assert!(bind_rev.status.success());
    let bind_rev_json: Value = serde_json::from_slice(&bind_rev.stdout).expect("bind rev json");
    assert_eq!(
        bind_rev_json["notify"]["status"], "skipped_no_live_planner",
        "bind --notify with no live planner must report skipped_no_live_planner: {bind_rev_json}"
    );

    // Bind planner in JSON mode -> MUST NOT pre-commit roster-seen/planner.json!
    let bind_p = orbit(
        &area,
        &[
            "bind",
            "--task",
            "json_bind_task",
            "--role",
            "planner",
            "--session",
            "planner/p1",
            "--harness",
            "codex",
            "--transport",
            "tmux_pane",
            "--handle",
            "%72",
            "--pid",
            &pid,
            "--format",
            "json",
        ],
    );
    assert!(bind_p.status.success());
    let planner_snap = area
        .root
        .join(".orbit/tasks/json_bind_task/roster-seen/planner.json");
    assert!(
        !planner_snap.exists(),
        "bind --format json MUST NOT pre-commit roster-seen/planner.json"
    );

    // Read-only status surfaces cold-start +reviewer:security without creating snapshot.
    let status = orbit(
        &area,
        &[
            "status",
            "--task",
            "json_bind_task",
            "--role",
            "planner",
            "--format",
            "json",
        ],
    );
    assert!(status.status.success());
    let status_json: Value = serde_json::from_slice(&status.stdout).expect("status json");
    assert_eq!(status_json["team_delta"]["changed"], true);
    assert_eq!(
        status_json["team_delta"]["added"],
        serde_json::json!(["reviewer:security"])
    );
    assert!(!planner_snap.exists());

    // First write-path handoff emits team_delta and commits planner's snapshot.
    let ho = orbit(
        &area,
        &[
            "handoff",
            "--task",
            "json_bind_task",
            "--by",
            "planner/p1",
            "--state",
            "running",
            "--next",
            "planner/p1 — plan",
            "--msg",
            "Start planning",
            "--no-wake",
            "--format",
            "json",
        ],
    );
    assert!(ho.status.success());
    let ho_json: Value = serde_json::from_slice(&ho.stdout).expect("handoff json");
    assert_eq!(ho_json["team_delta"]["changed"], true);
    assert!(planner_snap.is_file());

    // 2. Manual-mode task: bind --notify skips cleanly (no stray Notify event, no Decision Card).
    let init_man = orbit(
        &area,
        &[
            "init-task",
            "--task",
            "manual_bind_task",
            "--goal",
            "Verify manual mode skips bind --notify cleanly",
            "--by",
            "planner/p1",
            "--mode",
            "cowork",
            "--execution",
            "manual",
            "--format",
            "json",
        ],
    );
    assert!(init_man.status.success());
    assert!(
        orbit(
            &area,
            &[
                "bind",
                "--task",
                "manual_bind_task",
                "--role",
                "planner",
                "--session",
                "planner/p1",
                "--harness",
                "codex",
                "--transport",
                "tmux_pane",
                "--handle",
                "%73",
                "--pid",
                &pid,
                "--format",
                "json",
            ],
        )
        .status
        .success()
    );

    let events_before =
        fs::read_to_string(area.root.join(".orbit/tasks/manual_bind_task/events.jsonl")).unwrap();
    let bind_t = orbit(
        &area,
        &[
            "bind",
            "--task",
            "manual_bind_task",
            "--role",
            "tracker",
            "--session",
            "tracker/t1",
            "--harness",
            "codex",
            "--transport",
            "tmux_pane",
            "--handle",
            "%74",
            "--pid",
            &pid,
            "--notify",
            "--format",
            "json",
        ],
    );
    assert!(bind_t.status.success());
    let bind_t_json: Value = serde_json::from_slice(&bind_t.stdout).expect("manual bind json");
    assert_eq!(
        bind_t_json["notify"]["status"], "skipped_manual_mode",
        "manual mode bind --notify must skip cleanly: {bind_t_json}"
    );
    let events_after =
        fs::read_to_string(area.root.join(".orbit/tasks/manual_bind_task/events.jsonl")).unwrap();
    assert!(
        !events_after.contains("\"kind\":\"notify\""),
        "manual mode bind --notify must not write a stray Notify event:\n{events_after}"
    );
    assert!(
        events_after.lines().count() == events_before.lines().count() + 1,
        "only SeatUpdated should be added (no Notify or DecisionCard):\nbefore={events_before}\nafter={events_after}"
    );
}
