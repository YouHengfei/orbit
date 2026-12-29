//! TUI coverage for dynamic multi-seat + custom-role rendering (Board roster and Wake modal).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use orbit_core::storage::{CreateTaskRequest, JsonlDirStorage, OpenMode, Storage};
use orbit_core::v5::schema::ExecutionMode;
use orbit_core::v5::sessions::{BindRoleRequest, TransportKind, bind_role};
use orbit_tui::app::{AppState, ModalState};
use orbit_tui::v5_adapter;
use orbit_tui::views;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempRoot {
    base: PathBuf,
    root: PathBuf,
}

impl TempRoot {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos();
        let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "orbit-tui-multiseat-{tag}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&base).expect("create temp base");
        let base = fs::canonicalize(&base).expect("canonical temp base");
        let root = base.join("root");
        fs::create_dir_all(&root).expect("create temp root");
        let root = fs::canonicalize(&root).expect("canonical temp root");
        Self { base, root }
    }

    fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn render_screen(state: &AppState, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("create TestBackend terminal");
    terminal
        .draw(|frame| views::render(state, frame))
        .expect("draw TUI frame");
    let buffer = terminal.backend().buffer();
    let mut screen = String::new();
    for y in 0..height {
        for x in 0..width {
            let symbol = buffer.cell((x, y)).map(|cell| cell.symbol()).unwrap_or(" ");
            screen.push_str(symbol);
        }
        screen.push('\n');
    }
    screen
}

fn bind_seat(root: &Path, task_id: &str, role: &str, session_id: &str) {
    bind_role(
        root,
        BindRoleRequest {
            task_id: task_id.to_string(),
            role: role.to_string(),
            session_id: session_id.to_string(),
            harness: Some("pi".to_string()),
            transport: TransportKind::ExternalCard,
            handle: None,
            acp_session_id: None,
            cwd: None,
            model: None,
            thinking: None,
            host: None,
            pid: Some(std::process::id()),
            replace: true,
            liveness_override: None,
        },
        5.0,
    )
    .expect("bind fixture seat");
}

#[test]
fn multi_seat_and_custom_roles_render_in_board_roster_and_wake_modal() {
    let tmp = TempRoot::new("roster-wake");
    let root = tmp.root();

    // 1. Create always-on v5 task and register a custom repo role.
    let mut store = JsonlDirStorage::open(root, OpenMode::ReadWrite).expect("open rw storage");
    let mut req =
        CreateTaskRequest::simple("multi_roles_task", "TUI multi-seat fixture", "planner/p1");
    req.execution_mode = ExecutionMode::AlwaysOn;
    store.create_task(req).expect("create task");
    drop(store);

    let role_dir = root.join(".orbit/roles/security_reviewer");
    fs::create_dir_all(&role_dir).expect("create custom role dir");
    fs::write(
        role_dir.join("ROLE.md"),
        "---\nid: security_reviewer\ndescription: Audit auth and secrets boundaries\n---\nCheck trust boundaries.\n",
    )
    .expect("write custom ROLE.md");

    // 2. Bind 6 seats (> old 4-row clamp): sibling executors, slotted reviewer, tracker, custom.
    bind_seat(root, "multi_roles_task", "planner", "planner/p1");
    bind_seat(
        root,
        "multi_roles_task",
        "executor:backend",
        "executor/backend",
    );
    bind_seat(root, "multi_roles_task", "executor:ui", "executor/ui");
    bind_seat(
        root,
        "multi_roles_task",
        "reviewer:security",
        "reviewer/security",
    );
    bind_seat(root, "multi_roles_task", "tracker", "tracker/t1");
    bind_seat(
        root,
        "multi_roles_task",
        "security_reviewer",
        "security_reviewer/sr1",
    );

    // 3. Queue a `notify` ticket for tracker to exercise dynamic notify inbox counting.
    let inbox = root.join(".orbit/inbox");
    fs::create_dir_all(&inbox).expect("create inbox dir");
    fs::write(
        inbox.join("tracker.jsonl"),
        serde_json::json!({
            "id": "notify_tui_tracker_1",
            "ts": "2026-12-29 18:00",
            "task_id": "multi_roles_task",
            "from_actor": "planner/p1",
            "target_role": "tracker",
            "target_seat": "tracker/t1",
            "kind": "notify",
            "summary": "Watch CI checks",
            "board_revision": "rev_fixture"
        })
        .to_string()
            + "\n",
    )
    .expect("write tracker notify inbox");

    // 4. Build AppState and verify dynamic roster ordering/completeness.
    let status = v5_adapter::load_status_auto(root).expect("load status auto");
    let mut state = AppState::new(
        root.to_path_buf(),
        status,
        Some("multi_roles_task".to_string()),
        false,
        false,
        (160, 60),
    );
    let roster = state.displayed_roster_roles();
    assert_eq!(
        roster,
        vec![
            "planner".to_string(),
            "executor:backend".to_string(),
            "executor:ui".to_string(),
            "reviewer:security".to_string(),
            "tracker".to_string(),
            "security_reviewer".to_string(),
        ],
        "roster must keep all 6 seats dynamically without 4-row truncation"
    );
    assert_eq!(
        state.live_runtime.pending_inbox.get("tracker").copied(),
        Some(1),
        "notify-kind inbox tickets must be counted for dynamically discovered roles"
    );

    // 5. Board render shows all 6 seat rows (no 4-row truncation or panic).
    let board_screen = render_screen(&state, 160, 60);
    assert!(board_screen.contains("planner/p1"), "{board_screen}");
    assert!(
        board_screen.contains("executor:backend"),
        "missing executor:backend roster row:\n{board_screen}"
    );
    assert!(
        board_screen.contains("executor:ui"),
        "missing executor:ui roster row:\n{board_screen}"
    );
    assert!(
        board_screen.contains("reviewer:security"),
        "missing reviewer:security roster row:\n{board_screen}"
    );
    assert!(
        board_screen.contains("tracker/t1"),
        "missing tracker roster row:\n{board_screen}"
    );
    assert!(
        board_screen.contains("security_reviewer"),
        "missing custom role roster row:\n{board_screen}"
    );

    // 6. Wake modal lists bound seats by seat_key + active registry roles dynamically.
    state.open_confirm_wake_modal();
    let roles = match state.modal.as_ref().expect("wake modal opened") {
        ModalState::ConfirmWake { roles, .. } => roles.clone(),
        other => panic!("expected ConfirmWake modal, got {other:?}"),
    };
    for expected in [
        "executor:backend",
        "executor:ui",
        "reviewer:security",
        "tracker",
        "security_reviewer",
    ] {
        assert!(
            roles.iter().any(|r| r == expected),
            "wake modal missing dynamic role {expected}: {roles:?}"
        );
    }

    let modal_screen = render_screen(&state, 160, 60);
    assert!(modal_screen.contains("Confirm & Wake"), "{modal_screen}");
    assert!(
        modal_screen.contains("executor:backend") && modal_screen.contains("security_reviewer"),
        "wake modal must render dynamic seat/custom role rows without panic:\n{modal_screen}"
    );
}
