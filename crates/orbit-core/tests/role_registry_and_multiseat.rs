//! Integration tests for RFC 0007 PR 1: 4-layer `ROLE.md` registry, built-in `tracker`,
//! multi-seat `<role>:<slot>` binding/unbinding, legacy v5 deserialization compatibility,
//! `evaluate_wake_policy` ambiguity handling, and targeted `role_guidance` loading.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use orbit_core::storage::{CreateTaskRequest, JsonlDirStorage, OpenMode, Storage};
use orbit_core::v5::policy::{WakeDecision, evaluate_wake_policy};
use orbit_core::v5::roles::{
    RoleRegistry, RoleScope, RoleStatus, register_role_file, set_role_status_file,
};
use orbit_core::v5::schema::{ExecutionMode, LivenessState, TaskMode};
use orbit_core::v5::sessions::{
    BindRoleRequest, SessionRecord, TransportKind, UnbindRoleRequest, bind_role, list_sessions,
    set_task_execution_policy, unbind_role,
};

struct TempRepo {
    root: PathBuf,
}

impl TempRepo {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let raw = std::env::temp_dir().join(format!("orbit-rfc0007-pr1-{label}-{nanos}"));
        fs::create_dir_all(raw.join(".orbit/tasks")).unwrap();
        fs::write(raw.join("ORBIT.md"), "# ORBIT\n\n## Active task index\n").unwrap();
        let root = fs::canonicalize(&raw).unwrap();
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn create_task(root: &Path, task_id: &str, mode: TaskMode) {
    let mut storage = JsonlDirStorage::open(root, OpenMode::ReadWrite).unwrap();
    let actor = if mode == TaskMode::Solo {
        "solo/s1"
    } else {
        "planner/p1"
    };
    let mut req = CreateTaskRequest::simple(task_id, "RFC 0007 test task", actor);
    req.mode = mode;
    req.workspace = root.display().to_string();
    req.next = "planner — start".to_string();
    storage.create_task(req).unwrap();
}

fn mk_bind(task_id: &str, role: &str, session_id: &str) -> BindRoleRequest {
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
        pid: None,
        replace: false,
        liveness_override: Some(LivenessState::Live),
    }
}

#[test]
fn multi_seat_bind_coexists_and_default_slot_keeps_anti_hijack() {
    let repo = TempRepo::new("multiseat");
    create_task(repo.path(), "demo", TaskMode::Cowork);

    // Default planner slot binds cleanly; second bare planner bind fails without --replace.
    let p1 = bind_role(repo.path(), mk_bind("demo", "planner", "planner/p1"), 2.0).unwrap();
    assert_eq!(p1.seat_key(), "planner");
    let hijack = bind_role(repo.path(), mk_bind("demo", "planner", "planner/p2"), 2.0).unwrap_err();
    assert!(hijack.to_string().contains("already bound"));

    // Multiple named executor slots + built-in tracker coexist without eviction.
    let e_be = bind_role(
        repo.path(),
        mk_bind("demo", "executor", "executor:backend/pi-1")
            .with_slot(Some("backend"))
            .unwrap(),
        2.0,
    )
    .unwrap();
    let e_ui = bind_role(
        repo.path(),
        mk_bind("demo", "executor:ui", "executor:ui/pi-2"),
        2.0,
    )
    .unwrap();
    let trk = bind_role(repo.path(), mk_bind("demo", "tracker", "tracker/t1"), 2.0).unwrap();

    assert_eq!(e_be.role, "executor");
    assert_eq!(e_be.slot.as_deref(), Some("backend"));
    assert_eq!(e_be.seat_key(), "executor:backend");
    assert_eq!(e_ui.seat_key(), "executor:ui");
    assert_eq!(trk.seat_key(), "tracker");

    let sessions = list_sessions(repo.path(), Some("demo")).unwrap();
    assert_eq!(sessions.len(), 4);

    // Hot state.md projects multi-seat executors + compact ## Team table without ROLE.md bodies.
    let hot = fs::read_to_string(repo.path().join(".orbit/tasks/demo/state.md")).unwrap();
    assert!(hot.contains("executor:backend/pi-1"));
    assert!(hot.contains("executor:ui/pi-2"));
    assert!(hot.contains("## Team"), "{hot}");
    assert!(hot.contains("| Seat | Use when |"), "{hot}");
    assert!(hot.contains("| tracker | Monitoring issues"), "{hot}");
    assert!(!hot.contains("- Extra roles:"), "{hot}");
    assert!(!hot.contains("Do not edit source code."));

    // Unbinding one executor slot leaves sibling slot intact.
    let removed = unbind_role(
        repo.path(),
        UnbindRoleRequest {
            task_id: "demo".to_string(),
            role: "executor:backend".to_string(),
            session_id: Some("executor:backend/pi-1".to_string()),
            force: false,
        },
        2.0,
    )
    .unwrap();
    assert_eq!(removed.seat_key(), "executor:backend");
    let remaining = list_sessions(repo.path(), Some("demo")).unwrap();
    assert_eq!(remaining.len(), 3);
    assert!(remaining.iter().any(|s| s.seat_key() == "executor:ui"));
}

#[test]
fn solo_mode_rejects_second_solo_slot() {
    let repo = TempRepo::new("solo_slot");
    create_task(repo.path(), "solo_task", TaskMode::Solo);
    let err = bind_role(
        repo.path(),
        mk_bind("solo_task", "solo:extra", "solo:extra/s2"),
        2.0,
    )
    .unwrap_err();
    assert!(err.to_string().contains("solo mode supports only"));
}

#[test]
fn custom_role_registration_retirement_and_targeted_role_guidance() {
    let repo = TempRepo::new("custom_role");
    create_task(repo.path(), "sec_task", TaskMode::Cowork);

    // Unregistered custom role cannot be bound.
    let unregistered = bind_role(
        repo.path(),
        mk_bind("sec_task", "security_reviewer", "security_reviewer/s1"),
        2.0,
    )
    .unwrap_err();
    assert!(unregistered.to_string().contains("not registered"));

    // Register in repo scope -> binding and targeted role_guidance succeed.
    register_role_file(
        repo.path(),
        RoleScope::Repo,
        None,
        None,
        "security_reviewer",
        "Audit auth and trust boundaries",
        "Check secrets, shell escaping, and negative auth tests.",
    )
    .unwrap();

    bind_role(
        repo.path(),
        mk_bind(
            "sec_task",
            "security_reviewer:auth",
            "security_reviewer:auth/c1",
        ),
        2.0,
    )
    .unwrap();

    let ro = JsonlDirStorage::open(repo.path(), OpenMode::ReadOnly).unwrap();
    let status_sec = ro
        .task_status("sec_task", Some("security_reviewer:auth"))
        .unwrap();
    assert!(
        status_sec
            .role_guidance
            .iter()
            .any(|l| l.contains("Audit auth and trust boundaries"))
    );
    assert!(
        status_sec
            .role_guidance
            .iter()
            .any(|l| l.contains("Check secrets, shell escaping"))
    );

    // Cross-role isolation: executor never sees security_reviewer's brief.
    let status_exec = ro.task_status("sec_task", Some("executor")).unwrap();
    assert!(
        !status_exec
            .role_guidance
            .iter()
            .any(|l| l.contains("Check secrets"))
    );

    // Retiring the role definition blocks new bindings but keeps existing tasks/unbinds working.
    set_role_status_file(
        repo.path(),
        RoleScope::Repo,
        None,
        None,
        "security_reviewer",
        RoleStatus::Retired,
    )
    .unwrap();
    let retired_err = bind_role(
        repo.path(),
        mk_bind("sec_task", "security_reviewer:2", "security_reviewer:2/c2"),
        2.0,
    )
    .unwrap_err();
    assert!(retired_err.to_string().contains("retired"));

    // Existing seat of retired role can still be unbound cleanly.
    unbind_role(
        repo.path(),
        UnbindRoleRequest {
            task_id: "sec_task".to_string(),
            role: "security_reviewer:auth".to_string(),
            session_id: None,
            force: true,
        },
        2.0,
    )
    .unwrap();
}

#[test]
fn wake_policy_handles_exact_seat_key_and_flags_ambiguous_base_role() {
    let repo = TempRepo::new("wake_ambiguity");
    create_task(repo.path(), "demo", TaskMode::Cowork);
    set_task_execution_policy(
        repo.path(),
        "demo",
        "planner/p1",
        ExecutionMode::AlwaysOn,
        None,
        None,
        None,
        false,
        None,
        2.0,
    )
    .unwrap();

    bind_role(
        repo.path(),
        mk_bind("demo", "executor:backend", "executor:backend/e1"),
        2.0,
    )
    .unwrap();
    let ro = JsonlDirStorage::open(repo.path(), OpenMode::ReadOnly).unwrap();
    let state_one = ro.get_task("demo").unwrap();

    // Unambiguous base role with 1 named seat resolves cleanly.
    match evaluate_wake_policy(&state_one, "executor", true) {
        WakeDecision::Enqueue { target_role, seat } => {
            assert_eq!(target_role, "executor");
            assert_eq!(seat.seat_key(), "executor:backend");
        }
        other => panic!("expected Enqueue, got {other:?}"),
    }

    // Bind a second executor slot -> bare "executor" becomes ambiguous, exact key still works.
    bind_role(
        repo.path(),
        mk_bind("demo", "executor:ui", "executor:ui/e2"),
        2.0,
    )
    .unwrap();
    let state_two = ro.get_task("demo").unwrap();
    match evaluate_wake_policy(&state_two, "executor", true) {
        WakeDecision::HumanGateCard {
            reason_code,
            prompt,
            ..
        } => {
            assert_eq!(reason_code, "role_ambiguous");
            assert!(prompt.contains("executor:backend"));
            assert!(prompt.contains("executor:ui"));
        }
        other => panic!("expected role_ambiguous HumanGateCard, got {other:?}"),
    }
    match evaluate_wake_policy(&state_two, "executor:ui", true) {
        WakeDecision::Enqueue { target_role, seat } => {
            assert_eq!(target_role, "executor");
            assert_eq!(seat.seat_key(), "executor:ui");
        }
        other => panic!("expected Enqueue for exact seat key, got {other:?}"),
    }
}

#[test]
fn legacy_v5_session_record_without_slot_deserializes_cleanly() {
    let legacy_json = r#"{
        "task_id": "demo",
        "role": "executor",
        "session_id": "executor/pi-1",
        "transport": "rex_block",
        "liveness": "live",
        "bound_at": "2026-12-28 10:00",
        "updated_at": "2026-12-28 10:00"
    }"#;
    let rec: SessionRecord = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(rec.role, "executor");
    assert_eq!(rec.slot, None);
    assert_eq!(rec.seat_key(), "executor");

    // Re-serializing omits `slot` when None (byte-compatible with v5).
    let encoded = serde_json::to_string(&rec).unwrap();
    assert!(!encoded.contains("\"slot\""));
    assert!(RoleRegistry::builtins_only().get("tracker").is_some());
}
