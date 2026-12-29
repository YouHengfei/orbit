//! Integration tests for RFC 0007 Slice 1C `orbit-actions` behavior:
//! 1. `notify_seat` wakes sibling seats and dynamic built-in roles (`tracker`) without mutating
//!    `state.next` / `state.state` / `state.stage`, recording `EventKind::Notify`.
//! 2. `notify_seat` targeting a bare role with 2 live slots opens a `role_ambiguous` Decision Card.
//! 3. `retire_seat` refuses stale `Next` owners and active claims unless overridden, cancels
//!    queued wakes as `superseded` (`seat_retired`), emits `SeatUpdated` `action: "retired"`,
//!    and resets `Next` to `human` on `--force`.
//! 4. Role-registry wrappers (`list_roles` / `show_role` / `register_role` / `retire_role` /
//!    `restore_role`) delegate cleanly to the 4-layer `ROLE.md` registry.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use orbit_actions::{
    ClaimAction, HandoffAction, NotifyAction, NotifyOutcome, RegisterRoleAction, RetireSeatAction,
    RoleStatusAction, WakeOutcome, WakeTriggerPolicy, bind_seat, claim, handoff, list_roles,
    notify_seat, register_role, restore_role, retire_role, retire_seat, show_role,
};
use orbit_core::effects::EffectJournal;
use orbit_core::storage::{CreateTaskRequest, EventQuery, JsonlDirStorage, OpenMode, Storage};
use orbit_core::v5::roles::{RoleScope, RoleStatus};
use orbit_core::v5::schema::{EventKind, ExecutionMode, TaskStateV5, WorkState};
use orbit_core::v5::sessions::{BindRoleRequest, TransportKind, list_sessions};

static SEQ: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    base: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "orbit-actions-roles-{tag}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        let root = base.join("repo");
        fs::create_dir_all(&root).expect("create fixture root");
        let root = fs::canonicalize(&root).expect("canonical fixture root");
        Self { base, root }
    }

    fn seed_task(&self, task_id: &str) {
        let mut rw =
            JsonlDirStorage::open(&self.root, OpenMode::ReadWrite).expect("open fixture storage");
        let mut req =
            CreateTaskRequest::simple(task_id, "role actions registry fixture", "planner/p1");
        req.execution_mode = ExecutionMode::AlwaysOn;
        rw.create_task(req).expect("create fixture task");
    }

    fn bind_seat(&self, task_id: &str, role: &str, session_id: &str) {
        bind_seat(
            &self.root,
            BindRoleRequest {
                task_id: task_id.to_string(),
                role: role.to_string(),
                session_id: session_id.to_string(),
                harness: Some("pi".to_string()),
                transport: TransportKind::TmuxPane,
                handle: Some("%10".to_string()),
                acp_session_id: None,
                cwd: None,
                model: None,
                thinking: None,
                host: None,
                pid: Some(std::process::id()),
                replace: false,
                liveness_override: None,
            },
            2.0,
        )
        .expect("bind fixture seat");
    }

    fn state(&self, task_id: &str) -> TaskStateV5 {
        JsonlDirStorage::open(&self.root, OpenMode::ReadOnly)
            .expect("open read-only storage")
            .get_task(task_id)
            .expect("read fixture task state")
    }

    fn set_next(&self, task_id: &str, actor: &str, next: &str) {
        handoff(
            &self.root,
            HandoffAction {
                task_id: task_id.to_string(),
                actor: actor.to_string(),
                msg: "route ownership".to_string(),
                expected_revision: None,
                state: Some(WorkState::Running),
                stage: None,
                next: Some(next.to_string()),
                blocked_by: None,
                decisions: Vec::new(),
                op_id: None,
                inbox_target_role: None,
                wake_policy: WakeTriggerPolicy::NoWake,
                next_role: None,
                trust_file: None,
            },
            2.0,
        )
        .expect("set fixture next");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn notify_req(task_id: &str, target: &str, msg: &str) -> NotifyAction {
    NotifyAction {
        task_id: task_id.to_string(),
        actor: "planner/p1".to_string(),
        target: target.to_string(),
        msg: msg.to_string(),
        force: false,
        op_id: None,
    }
}

#[test]
fn notify_seat_wakes_sibling_seat_and_tracker_without_mutating_board() {
    let fixture = Fixture::new("notify-seat");
    fixture.seed_task("notify_task");
    fixture.bind_seat("notify_task", "executor:backend", "executor/backend");
    fixture.bind_seat("notify_task", "tracker", "tracker/t1");

    let before = fixture.state("notify_task");
    assert_eq!(before.next, "planner/p1 — define plan");

    // 1. Explicit sibling seat target (`executor:backend`) enqueues a notify ticket.
    let out = notify_seat(
        &fixture.root,
        notify_req("notify_task", "executor:backend", "Sync on API contract"),
        2.0,
    )
    .expect("notify executor:backend");
    match out {
        NotifyOutcome::Enqueued {
            target_role,
            target_seat,
            hop_count,
            ticket_id,
            ..
        } => {
            assert_eq!(target_role, "executor");
            assert_eq!(target_seat, "executor/backend");
            assert_eq!(hop_count, 1);
            assert!(ticket_id.starts_with("notify_"));
        }
        other => panic!("expected Enqueued notify, got {other:?}"),
    }

    // 2. Dynamic non-legacy role target (`tracker`) enqueues on `.orbit/inbox/tracker.jsonl`.
    let tracker_out = notify_seat(
        &fixture.root,
        notify_req("notify_task", "tracker", "Watch PR checks"),
        2.0,
    )
    .expect("notify tracker");
    match tracker_out {
        NotifyOutcome::Enqueued {
            target_role,
            target_seat,
            hop_count,
            ..
        } => {
            assert_eq!(target_role, "tracker");
            assert_eq!(target_seat, "tracker/t1");
            assert_eq!(hop_count, 2);
        }
        other => panic!("expected Enqueued notify for tracker, got {other:?}"),
    }

    // Board ownership state MUST remain untouched by notify.
    let after = fixture.state("notify_task");
    assert_eq!(after.next, before.next, "notify must not mutate state.next");
    assert_eq!(
        after.state, before.state,
        "notify must not mutate state.state"
    );
    assert_eq!(
        after.stage, before.stage,
        "notify must not mutate state.stage"
    );

    let ro = JsonlDirStorage::open(&fixture.root, OpenMode::ReadOnly).unwrap();
    let exec_inbox = ro.read_inbox("executor").unwrap();
    assert_eq!(exec_inbox.len(), 1);
    assert_eq!(exec_inbox[0].kind, "notify");
    assert_eq!(exec_inbox[0].target_role, "executor");
    assert_eq!(
        exec_inbox[0].target_seat.as_deref(),
        Some("executor/backend")
    );
    assert_eq!(exec_inbox[0].summary, "Sync on API contract");

    let tracker_inbox = ro.read_inbox("tracker").unwrap();
    assert_eq!(tracker_inbox.len(), 1);
    assert_eq!(tracker_inbox[0].kind, "notify");
    assert_eq!(tracker_inbox[0].target_seat.as_deref(), Some("tracker/t1"));

    let events = ro
        .get_events("notify_task", &EventQuery::default())
        .unwrap();
    let notify_events: Vec<_> = events
        .iter()
        .filter(|e| e.kind == EventKind::Notify)
        .collect();
    assert_eq!(notify_events.len(), 2);
    assert_eq!(
        notify_events[0]
            .payload
            .get("target")
            .and_then(|v| v.as_str()),
        Some("executor:backend")
    );
    assert_eq!(
        notify_events[1]
            .payload
            .get("target")
            .and_then(|v| v.as_str()),
        Some("tracker")
    );
}

#[test]
fn notify_bare_role_with_two_live_slots_opens_role_ambiguous_card() {
    let fixture = Fixture::new("notify-ambiguous");
    fixture.seed_task("ambiguous_task");
    fixture.bind_seat("ambiguous_task", "executor:backend", "executor/b1");
    fixture.bind_seat("ambiguous_task", "executor:ui", "executor/u1");

    let out = notify_seat(
        &fixture.root,
        notify_req("ambiguous_task", "executor", "Ping both executors"),
        2.0,
    )
    .expect("ambiguous notify opens card");
    let card_id = match out {
        NotifyOutcome::HumanGateCard {
            reason_code,
            card_id,
            ..
        } => {
            assert_eq!(reason_code, "role_ambiguous");
            card_id
        }
        other => panic!("expected role_ambiguous HumanGateCard, got {other:?}"),
    };

    let state = fixture.state("ambiguous_task");
    let card = state
        .cards
        .iter()
        .find(|c| c.id == card_id)
        .expect("decision card opened on task");
    assert!(
        card.context_refs.iter().any(|r| r == "wake:role_ambiguous"),
        "unexpected card refs: {:?}",
        card.context_refs
    );
    let ro = JsonlDirStorage::open(&fixture.root, OpenMode::ReadOnly).unwrap();
    assert!(ro.read_inbox("executor").unwrap().is_empty());

    // When one of two slots is Exited and the other is Live, bare `executor` resolves the sole live seat.
    bind_seat(
        &fixture.root,
        BindRoleRequest {
            task_id: "ambiguous_task".to_string(),
            role: "executor:backend".to_string(),
            session_id: "executor/b1".to_string(),
            harness: Some("pi".to_string()),
            transport: TransportKind::ExternalCard,
            handle: None,
            acp_session_id: None,
            cwd: None,
            model: None,
            thinking: None,
            host: None,
            pid: None,
            replace: true,
            liveness_override: Some(orbit_core::v5::schema::LivenessState::Exited),
        },
        2.0,
    )
    .expect("mark backend exited");

    let resolved = notify_seat(
        &fixture.root,
        notify_req("ambiguous_task", "executor", "Sole live executor resolves"),
        2.0,
    )
    .expect("sole live bare role notify");
    assert!(matches!(
        resolved,
        NotifyOutcome::Enqueued {
            ref target_seat,
            ..
        } if target_seat == "executor/u1"
    ));
}

#[test]
fn retire_seat_guards_claims_next_and_cancels_queued_wakes() {
    let fixture = Fixture::new("retire-seat");
    fixture.seed_task("retire_task");
    fixture.bind_seat("retire_task", "executor:backend", "executor/backend");
    fixture.bind_seat("retire_task", "planner", "planner/p1");
    fixture.set_next(
        "retire_task",
        "planner/p1",
        "executor:backend — implement slice",
    );

    // Queue one non-forced notify ticket for the retiring seat (must be superseded).
    let queued_ticket = match notify_seat(
        &fixture.root,
        notify_req("retire_task", "executor:backend", "Queued context ping"),
        2.0,
    )
    .expect("notify queues ticket")
    {
        NotifyOutcome::Enqueued { ticket_id, .. } => ticket_id,
        other => panic!("expected Enqueued notify, got {other:?}"),
    };

    // Active claim held by the retiring seat.
    let claim_id = claim(
        &fixture.root,
        ClaimAction {
            task_id: "retire_task".to_string(),
            slice_id: None,
            session: "executor/backend".to_string(),
            resources: vec!["host/worker_retire/device/0".to_string()],
            job: "retire fixture claim".to_string(),
            pid: Some(std::process::id()),
            host: None,
            ttl_seconds: None,
        },
        2.0,
    )
    .expect("acquire fixture claim")
    .claim_id;

    // 1. Stale-Next guard refuses without `new_next` or `force`.
    let err = retire_seat(
        &fixture.root,
        RetireSeatAction {
            task_id: "retire_task".to_string(),
            actor: "planner/p1".to_string(),
            seat: "executor:backend".to_string(),
            new_next: None,
            release_claims: false,
            force: false,
        },
        2.0,
    )
    .expect_err("retiring seat that owns Next must conflict");
    assert_eq!(err.code, 3);
    assert_eq!(
        err.details.get("code").and_then(|v| v.as_str()),
        Some("seat_owns_next")
    );
    assert_eq!(
        list_sessions(&fixture.root, Some("retire_task"))
            .unwrap()
            .len(),
        2,
        "refused retirement must not unbind the seat"
    );

    // 2. Active-claim guard refuses when Next is handed off but claims remain.
    let err = retire_seat(
        &fixture.root,
        RetireSeatAction {
            task_id: "retire_task".to_string(),
            actor: "planner/p1".to_string(),
            seat: "executor:backend".to_string(),
            new_next: Some("human — review slice".to_string()),
            release_claims: false,
            force: false,
        },
        2.0,
    )
    .expect_err("retiring seat holding claims must conflict");
    assert_eq!(err.code, 3);
    assert_eq!(
        err.details.get("code").and_then(|v| v.as_str()),
        Some("seat_holds_claims")
    );

    // 3. With `new_next` + `release_claims`, retirement succeeds end-to-end.
    let outcome = retire_seat(
        &fixture.root,
        RetireSeatAction {
            task_id: "retire_task".to_string(),
            actor: "planner/p1".to_string(),
            seat: "executor:backend".to_string(),
            new_next: Some("human — review slice".to_string()),
            release_claims: true,
            force: false,
        },
        2.0,
    )
    .expect("retire seat with new_next + release_claims");
    assert_eq!(outcome.seat_key, "executor:backend");
    assert_eq!(outcome.session_id, "executor/backend");
    assert_eq!(outcome.new_next.as_deref(), Some("human — review slice"));
    assert_eq!(outcome.released_claim_ids, vec![claim_id.clone()]);
    assert_eq!(outcome.cancelled_wakes, 1);
    assert_eq!(outcome.state.next, "human — review slice");
    assert!(!outcome.state.seats.contains_key("executor:backend"));

    // Seat gone from sessions.json.
    let remaining = list_sessions(&fixture.root, Some("retire_task")).unwrap();
    assert!(remaining.iter().all(|s| s.seat_key() != "executor:backend"));

    // Claims released.
    let ro = JsonlDirStorage::open(&fixture.root, OpenMode::ReadOnly).unwrap();
    assert!(ro.list_claims().unwrap().is_empty());

    // Queued wake/notify ticket superseded with reason `seat_retired`.
    let effects = EffectJournal::latest_by_ticket(&EffectJournal::read_all(&fixture.root).unwrap());
    let rec = effects
        .get(&queued_ticket)
        .expect("queued ticket effect recorded");
    assert_eq!(rec.status, orbit_core::effects::EffectStatus::Superseded);
    assert!(
        rec.detail.contains("seat_retired"),
        "unexpected superseded detail: {}",
        rec.detail
    );

    // SeatUpdated event with `action: "retired"` (not `"unbound"`).
    let events = ro
        .get_events("retire_task", &EventQuery::default())
        .unwrap();
    let retired_event = events
        .iter()
        .rev()
        .find(|e| {
            e.kind == EventKind::SeatUpdated
                && e.payload.get("action").and_then(|v| v.as_str()) == Some("retired")
        })
        .expect("SeatUpdated retired event emitted");
    assert_eq!(
        retired_event
            .payload
            .get("seat_key")
            .and_then(|v| v.as_str()),
        Some("executor:backend")
    );
    assert!(
        !events.iter().any(|e| {
            e.kind == EventKind::SeatUpdated
                && e.payload.get("action").and_then(|v| v.as_str()) == Some("unbound")
                && e.payload.get("seat_key").and_then(|v| v.as_str()) == Some("executor:backend")
        }),
        "retired seat must not emit a separate unbound event"
    );

    // 4. `--force` resets owned Next to `human` for a fresh seat.
    fixture.bind_seat("retire_task", "executor:ui", "executor/ui");
    fixture.set_next("retire_task", "planner/p1", "executor:ui — implement UI");
    let forced = retire_seat(
        &fixture.root,
        RetireSeatAction {
            task_id: "retire_task".to_string(),
            actor: "planner/p1".to_string(),
            seat: "executor:ui".to_string(),
            new_next: None,
            release_claims: false,
            force: true,
        },
        2.0,
    )
    .expect("force retire seat");
    assert_eq!(
        forced.new_next.as_deref(),
        Some("human — reassign after executor:ui retired")
    );
    assert_eq!(
        forced.state.next,
        "human — reassign after executor:ui retired"
    );

    // Sanity: an unbound seat cannot be retired.
    let unbound_err = retire_seat(
        &fixture.root,
        RetireSeatAction {
            task_id: "retire_task".to_string(),
            actor: "planner/p1".to_string(),
            seat: "executor:ui".to_string(),
            new_next: None,
            release_claims: false,
            force: true,
        },
        2.0,
    )
    .expect_err("retiring an unbound seat must fail");
    assert_eq!(
        unbound_err.details.get("code").and_then(|v| v.as_str()),
        Some("seat_unbound")
    );
}

#[test]
fn role_registry_wrappers_register_list_show_retire_and_restore() {
    let fixture = Fixture::new("role-wrappers");
    let global_roles = fixture.base.join("global-roles");

    let registered = register_role(
        &fixture.root,
        RegisterRoleAction {
            scope: RoleScope::Repo,
            task_id: None,
            global_roles_dir: Some(global_roles.clone()),
            id: "security_reviewer".to_string(),
            description: "Audit auth and secrets boundaries".to_string(),
            brief: "Check trust boundaries and credential handling.".to_string(),
        },
    )
    .expect("register repo role");
    assert_eq!(registered.id, "security_reviewer");
    assert_eq!(registered.status, RoleStatus::Active);
    assert_eq!(registered.scope, RoleScope::Repo);

    let listed = list_roles(&fixture.root, None, Some(&global_roles), false).unwrap();
    assert!(listed.iter().any(|r| r.id == "security_reviewer"));
    assert!(listed.iter().any(|r| r.id == "tracker"));

    let shown = show_role(
        &fixture.root,
        None,
        Some(&global_roles),
        "security_reviewer",
    )
    .unwrap();
    assert_eq!(
        shown.brief,
        "Check trust boundaries and credential handling."
    );

    let retired = retire_role(
        &fixture.root,
        RoleStatusAction {
            scope: RoleScope::Repo,
            task_id: None,
            global_roles_dir: Some(global_roles.clone()),
            id: "security_reviewer".to_string(),
        },
    )
    .expect("retire role");
    assert_eq!(retired.status, RoleStatus::Retired);
    let active = list_roles(&fixture.root, None, Some(&global_roles), false).unwrap();
    assert!(active.iter().all(|r| r.id != "security_reviewer"));
    let all = list_roles(&fixture.root, None, Some(&global_roles), true).unwrap();
    assert!(all.iter().any(|r| r.id == "security_reviewer"));

    let restored = restore_role(
        &fixture.root,
        RoleStatusAction {
            scope: RoleScope::Repo,
            task_id: None,
            global_roles_dir: Some(global_roles.clone()),
            id: "security_reviewer".to_string(),
        },
    )
    .expect("restore role");
    assert_eq!(restored.status, RoleStatus::Active);

    let missing = show_role(&fixture.root, None, Some(&global_roles), "nonexistent_role")
        .expect_err("unregistered role must error");
    assert_eq!(
        missing.details.get("code").and_then(|v| v.as_str()),
        Some("role_not_registered")
    );
}

#[test]
fn sibling_seat_handoff_wakes_and_retire_ignores_non_owner_session_mention() {
    let fixture = Fixture::new("sibling_handoff_retire");
    fixture.seed_task("demo");
    fixture.bind_seat("demo", "executor:backend", "executor:backend/pi-1");
    fixture.bind_seat("demo", "executor:ui", "executor:ui/pi-2");

    // 1. Sibling seat `executor:backend` handing off to `executor:ui` must auto-wake `executor:ui`.
    let out = handoff(
        &fixture.root,
        HandoffAction {
            task_id: "demo".to_string(),
            actor: "executor:backend/pi-1".to_string(),
            msg: "Backend API ready for UI wiring".to_string(),
            expected_revision: None,
            state: Some(WorkState::Ready),
            stage: None,
            next: Some("executor:ui — wire frontend".to_string()),
            blocked_by: None,
            decisions: Vec::new(),
            op_id: None,
            inbox_target_role: None,
            wake_policy: WakeTriggerPolicy::AutoAlwaysOn,
            next_role: None,
            trust_file: None,
        },
        2.0,
    )
    .expect("sibling handoff succeeds");
    assert!(matches!(
        out.wake,
        WakeOutcome::Enqueued {
            ref target_role,
            ref session_id,
            ..
        } if target_role == "executor" && session_id == "executor:ui/pi-2"
    ));

    // 2. When `Next` is owned by `planner` and merely mentions `executor:backend/pi-1` in prose,
    //    retiring `executor:backend` must succeed without false `seat_owns_next`.
    fixture.set_next(
        "demo",
        "executor:ui/pi-2",
        "planner — review work from executor:backend/pi-1",
    );

    let retired = retire_seat(
        &fixture.root,
        RetireSeatAction {
            task_id: "demo".to_string(),
            actor: "planner/p1".to_string(),
            seat: "executor:backend".to_string(),
            new_next: None,
            release_claims: false,
            force: false,
        },
        2.0,
    )
    .expect("planner-owned Next mentioning retired seat in prose must not block retirement");
    assert_eq!(retired.seat_key, "executor:backend");
    assert_eq!(retired.new_next, None);
}

#[test]
fn handoff_to_updates_state_next_and_notify_rejects_self_before_event() {
    let fixture = Fixture::new("defects-1-and-3");
    fixture.seed_task("defect_task");
    fixture.bind_seat("defect_task", "planner", "planner/p1");
    fixture.bind_seat("defect_task", "executor:backend", "executor:backend/e1");
    fixture.bind_seat("defect_task", "executor:ui", "executor:ui/e2");

    // Defect 1: `handoff --to executor:backend` without `--next` MUST update `state.next`.
    let out = handoff(
        &fixture.root,
        HandoffAction {
            task_id: "defect_task".to_string(),
            actor: "planner/p1".to_string(),
            msg: "Assign backend work".to_string(),
            expected_revision: None,
            state: Some(WorkState::Ready),
            stage: None,
            next: None,
            blocked_by: None,
            decisions: Vec::new(),
            op_id: None,
            inbox_target_role: None,
            wake_policy: WakeTriggerPolicy::AutoAlwaysOn,
            next_role: Some("executor:backend".to_string()),
            trust_file: None,
        },
        2.0,
    )
    .expect("handoff with next_role succeeds");
    assert_eq!(out.state.next, "executor:backend");
    assert!(matches!(
        out.wake,
        WakeOutcome::Enqueued {
            ref session_id,
            ..
        } if session_id == "executor:backend/e1"
    ));

    // Defect 3: self-notify must fail BEFORE appending any EventKind::Notify event.
    let ro = JsonlDirStorage::open(&fixture.root, OpenMode::ReadOnly).unwrap();
    let events_before = ro
        .get_events("defect_task", &EventQuery::default())
        .unwrap()
        .len();
    let err = notify_seat(
        &fixture.root,
        NotifyAction {
            task_id: "defect_task".to_string(),
            actor: "executor:backend/e1".to_string(),
            target: "executor:backend".to_string(),
            msg: "Ping myself".to_string(),
            force: false,
            op_id: None,
        },
        2.0,
    )
    .expect_err("self-notify must fail");
    assert_eq!(err.code, 2);
    assert!(err.message.contains("cannot notify self"), "{err}");
    let events_after = ro
        .get_events("defect_task", &EventQuery::default())
        .unwrap()
        .len();
    assert_eq!(
        events_before, events_after,
        "rejected self-notify must not append EventKind::Notify"
    );

    // Sibling slot notify (`executor:backend` -> `executor:ui`) MUST still succeed.
    let sibling = notify_seat(
        &fixture.root,
        NotifyAction {
            task_id: "defect_task".to_string(),
            actor: "executor:backend/e1".to_string(),
            target: "executor:ui".to_string(),
            msg: "API schema ready".to_string(),
            force: false,
            op_id: None,
        },
        2.0,
    )
    .expect("sibling slot notify succeeds");
    assert!(matches!(
        sibling,
        NotifyOutcome::Enqueued {
            ref target_seat,
            ..
        } if target_seat == "executor:ui/e2"
    ));
}
