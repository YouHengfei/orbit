//! Integration tests for RFC 0007 Slice 1C `orbitd` behavior:
//! 1. Dynamic inbox discovery wakes `tracker` and a custom registered role
//!    (`security_reviewer`) without `ROLE_LANES`.
//! 2. Stacked `notify` tickets to a busy/deferred seat coalesce into a single delivery once idle.
//! 3. Two sibling seats (`executor:backend`, `executor:ui`) receive isolated wakes/notifies
//!    without cross-superseding.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use orbit_actions::{
    NotifyAction, NotifyOutcome, RegisterRoleAction, WakeRoleAction, WakeRoleOutcome, notify_seat,
    register_role, wake_role,
};
use orbit_core::storage::{CreateTaskRequest, JsonlDirStorage, OpenMode, Storage};
use orbit_core::v5::roles::RoleScope;
use orbit_core::v5::schema::ExecutionMode;
use orbit_core::v5::sessions::{BindRoleRequest, TransportKind, bind_role};
use orbitd::{
    BoxFuture, DeliveryReceipt, DeliveryStatus, EffectJournal, EffectStatus, LaneConfig,
    ReadinessReport, ReadinessState, WakeContext, WakeTransport, discover_inbox_roles, run_tick,
};
use serde_json::json;

static SEQ: AtomicU64 = AtomicU64::new(0);

struct TempArea {
    base: PathBuf,
    root: PathBuf,
}

impl TempArea {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "orbitd-dynamic-{tag}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        let root = base.join("repo");
        fs::create_dir_all(&root).expect("create temp repo");
        let root = fs::canonicalize(&root).expect("canonical temp repo");
        fs::write(root.join("ORBIT.md"), "# ORBIT\n").expect("write ORBIT.md");
        Self { base, root }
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

fn setup_always_on_task(root: &Path, task_id: &str) {
    let mut rw = JsonlDirStorage::open(root, OpenMode::ReadWrite).expect("open rw");
    let mut req =
        CreateTaskRequest::simple(task_id, "dynamic roles and notify fixture", "planner/p1");
    req.execution_mode = ExecutionMode::AlwaysOn;
    rw.create_task(req).expect("create task");
}

fn bind_seat(root: &Path, task_id: &str, role: &str, session_id: &str, handle: &str) {
    bind_role(
        root,
        BindRoleRequest {
            task_id: task_id.to_string(),
            role: role.to_string(),
            session_id: session_id.to_string(),
            harness: Some("pi".to_string()),
            transport: TransportKind::TmuxPane,
            handle: Some(handle.to_string()),
            acp_session_id: None,
            cwd: Some(root.display().to_string()),
            model: None,
            thinking: None,
            host: None,
            pid: Some(std::process::id()),
            replace: true,
            liveness_override: None,
        },
        5.0,
    )
    .expect("bind seat");
}

/// Recorded delivery tuple: `(ticket_id, session_id, prompt_text)`.
type RecordedDeliveries = Arc<Mutex<Vec<(String, String, String)>>>;

struct RecordingTransport {
    delivered: RecordedDeliveries,
    busy: Arc<AtomicBool>,
}

impl WakeTransport for RecordingTransport {
    fn kind(&self) -> TransportKind {
        TransportKind::TmuxPane
    }

    fn check_readiness<'a>(&'a self, _ctx: &'a WakeContext) -> BoxFuture<'a, ReadinessReport> {
        let busy = self.busy.load(Ordering::SeqCst);
        Box::pin(async move {
            if busy {
                ReadinessReport {
                    state: ReadinessState::Deferred,
                    detail: "deferred busy_seat".to_string(),
                    payload: Some(json!({ "busy": true })),
                }
            } else {
                ReadinessReport {
                    state: ReadinessState::Ready,
                    detail: "ready".to_string(),
                    payload: None,
                }
            }
        })
    }

    fn deliver<'a>(&'a self, ctx: &'a WakeContext) -> BoxFuture<'a, DeliveryReceipt> {
        let delivered = Arc::clone(&self.delivered);
        let ticket_id = ctx.ticket.id.clone();
        let session_id = ctx.session.session_id.clone();
        let prompt_text = ctx.prompt_text.clone();
        Box::pin(async move {
            delivered
                .lock()
                .expect("lock")
                .push((ticket_id, session_id, prompt_text));
            DeliveryReceipt {
                transport: TransportKind::TmuxPane,
                status: DeliveryStatus::Delivered,
                detail: "recorded delivery".to_string(),
                response_payload: None,
            }
        })
    }
}

fn notify_action(task_id: &str, target: &str, msg: &str) -> NotifyAction {
    NotifyAction {
        task_id: task_id.to_string(),
        actor: "planner/p1".to_string(),
        target: target.to_string(),
        msg: msg.to_string(),
        force: false,
        op_id: None,
    }
}

#[tokio::test]
async fn dynamic_inbox_discovery_wakes_tracker_and_custom_role() {
    let area = TempArea::new("discovery");
    let root = area.root();
    setup_always_on_task(root, "dyn_task");

    register_role(
        root,
        RegisterRoleAction {
            scope: RoleScope::Repo,
            task_id: None,
            global_roles_dir: None,
            id: "security_reviewer".to_string(),
            description: "Audit auth and secrets boundaries".to_string(),
            brief: "Check trust boundaries and credential handling.".to_string(),
        },
    )
    .expect("register custom repo role");

    bind_seat(root, "dyn_task", "tracker", "tracker/t1", "%21");
    bind_seat(
        root,
        "dyn_task",
        "security_reviewer",
        "security_reviewer/sr1",
        "%22",
    );

    let tracker_ticket = match notify_seat(
        root,
        notify_action("dyn_task", "tracker", "Watch PR checks"),
        5.0,
    )
    .expect("notify tracker")
    {
        NotifyOutcome::Enqueued {
            ticket_id,
            target_role,
            ..
        } => {
            assert_eq!(target_role, "tracker");
            ticket_id
        }
        other => panic!("expected Enqueued notify for tracker, got {other:?}"),
    };
    let security_ticket = match notify_seat(
        root,
        notify_action("dyn_task", "security_reviewer", "Audit auth boundary"),
        5.0,
    )
    .expect("notify security_reviewer")
    {
        NotifyOutcome::Enqueued {
            ticket_id,
            target_role,
            ..
        } => {
            assert_eq!(target_role, "security_reviewer");
            ticket_id
        }
        other => panic!("expected Enqueued notify for security_reviewer, got {other:?}"),
    };

    let discovered = discover_inbox_roles(root);
    assert!(
        discovered.contains(&"tracker".to_string()),
        "{discovered:?}"
    );
    assert!(
        discovered.contains(&"security_reviewer".to_string()),
        "{discovered:?}"
    );

    let delivered = Arc::new(Mutex::new(Vec::new()));
    let cfg = LaneConfig::new(root).with_transport(
        TransportKind::TmuxPane,
        Arc::new(RecordingTransport {
            delivered: delivered.clone(),
            busy: Arc::new(AtomicBool::new(false)),
        }),
    );
    let report = run_tick(&cfg).await.expect("tick dynamic roles");
    let deliveries = delivered.lock().unwrap().clone();
    assert_eq!(
        deliveries.len(),
        2,
        "expected both tracker and security_reviewer delivered; outcomes={:?}",
        report.lane_outcomes
    );

    let tracker_delivery = deliveries
        .iter()
        .find(|(_, sid, _)| sid == "tracker/t1")
        .expect("tracker delivery");
    assert_eq!(tracker_delivery.0, tracker_ticket);
    assert!(
        tracker_delivery
            .2
            .starts_with("[Orbit notify task=dyn_task role=tracker from=planner/p1]"),
        "unexpected tracker prompt: {}",
        tracker_delivery.2
    );
    assert!(tracker_delivery.2.contains("Watch PR checks"));

    let security_delivery = deliveries
        .iter()
        .find(|(_, sid, _)| sid == "security_reviewer/sr1")
        .expect("security_reviewer delivery");
    assert_eq!(security_delivery.0, security_ticket);
    assert!(
        security_delivery
            .2
            .starts_with("[Orbit notify task=dyn_task role=security_reviewer from=planner/p1]"),
        "unexpected security prompt: {}",
        security_delivery.2
    );

    let effects = EffectJournal::latest_by_ticket(&EffectJournal::read_all(root).unwrap());
    assert_eq!(effects[&tracker_ticket].status, EffectStatus::Delivered);
    assert_eq!(effects[&security_ticket].status, EffectStatus::Delivered);
}

#[tokio::test]
async fn stacked_notify_tickets_coalesce_for_deferred_seat_once_idle() {
    let area = TempArea::new("coalesce-defer");
    let root = area.root();
    setup_always_on_task(root, "coalesce_task");
    bind_seat(root, "coalesce_task", "executor", "executor/e1", "%31");

    let busy = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let cfg = LaneConfig::new(root).with_transport(
        TransportKind::TmuxPane,
        Arc::new(RecordingTransport {
            delivered: delivered.clone(),
            busy: busy.clone(),
        }),
    );

    let first_ticket = match notify_seat(
        root,
        notify_action("coalesce_task", "executor", "first notify"),
        5.0,
    )
    .expect("first notify")
    {
        NotifyOutcome::Enqueued { ticket_id, .. } => ticket_id,
        other => panic!("expected Enqueued first notify, got {other:?}"),
    };

    // Tick 1 (busy): first ticket deferred, zero deliveries.
    let rep1 = run_tick(&cfg).await.expect("busy tick 1");
    assert!(delivered.lock().unwrap().is_empty());
    assert!(
        rep1.lane_outcomes
            .iter()
            .any(|o| o.ticket_id == first_ticket && o.status == EffectStatus::Deferred),
        "expected first ticket deferred: {:?}",
        rep1.lane_outcomes
    );

    // Stack a second notify while the seat is still busy/deferred.
    let second_ticket = match notify_seat(
        root,
        notify_action("coalesce_task", "executor", "second stacked notify"),
        5.0,
    )
    .expect("second notify")
    {
        NotifyOutcome::Enqueued { ticket_id, .. } => ticket_id,
        other => panic!("expected Enqueued second notify, got {other:?}"),
    };

    // Tick 2 (still busy): older ticket superseded, newest deferred.
    let rep2 = run_tick(&cfg).await.expect("busy tick 2");
    assert!(delivered.lock().unwrap().is_empty());
    assert!(
        rep2.lane_outcomes
            .iter()
            .any(|o| o.ticket_id == first_ticket && o.status == EffectStatus::Superseded),
        "older deferred notify must coalesce into superseded: {:?}",
        rep2.lane_outcomes
    );
    assert!(
        rep2.lane_outcomes
            .iter()
            .any(|o| o.ticket_id == second_ticket && o.status == EffectStatus::Deferred),
        "newest notify must remain deferred: {:?}",
        rep2.lane_outcomes
    );

    // Tick 3 (idle): exactly ONE delivery — the newest stacked notify.
    busy.store(false, Ordering::SeqCst);
    let rep3 = run_tick(&cfg).await.expect("idle tick");
    let deliveries = delivered.lock().unwrap().clone();
    assert_eq!(
        deliveries.len(),
        1,
        "stacked notifies must coalesce into one delivery: {deliveries:?}; outcomes={:?}",
        rep3.lane_outcomes
    );
    assert_eq!(deliveries[0].0, second_ticket);
    assert_eq!(deliveries[0].1, "executor/e1");
    assert!(
        deliveries[0]
            .2
            .starts_with("[Orbit notify task=coalesce_task role=executor"),
        "unexpected prompt: {}",
        deliveries[0].2
    );
    assert!(deliveries[0].2.contains("second stacked notify"));

    let effects = EffectJournal::latest_by_ticket(&EffectJournal::read_all(root).unwrap());
    assert_eq!(effects[&first_ticket].status, EffectStatus::Superseded);
    assert_eq!(effects[&second_ticket].status, EffectStatus::Delivered);
}

#[tokio::test]
async fn sibling_seats_receive_isolated_wakes_without_cross_superseding() {
    let area = TempArea::new("siblings");
    let root = area.root();
    setup_always_on_task(root, "siblings_task");
    bind_seat(
        root,
        "siblings_task",
        "executor:backend",
        "executor/b1",
        "%41",
    );
    bind_seat(root, "siblings_task", "executor:ui", "executor/u1", "%42");

    let wake_ticket = match wake_role(
        root,
        WakeRoleAction {
            task_id: "siblings_task".to_string(),
            actor: "planner/p1".to_string(),
            target_role: "executor:backend".to_string(),
            summary: "backend wake work".to_string(),
            ticket_prefix: None,
            trust_file: None,
            force: false,
        },
        5.0,
    )
    .expect("wake executor:backend")
    {
        WakeRoleOutcome::Enqueued {
            ticket_id,
            session_id,
            ..
        } => {
            assert_eq!(session_id, "executor/b1");
            ticket_id
        }
        other => panic!("expected Enqueued wake for executor:backend, got {other:?}"),
    };
    let notify_ticket = match notify_seat(
        root,
        notify_action("siblings_task", "executor:ui", "ui notify work"),
        5.0,
    )
    .expect("notify executor:ui")
    {
        NotifyOutcome::Enqueued {
            ticket_id,
            target_seat,
            ..
        } => {
            assert_eq!(target_seat, "executor/u1");
            ticket_id
        }
        other => panic!("expected Enqueued notify for executor:ui, got {other:?}"),
    };

    let delivered = Arc::new(Mutex::new(Vec::new()));
    let cfg = LaneConfig::new(root).with_transport(
        TransportKind::TmuxPane,
        Arc::new(RecordingTransport {
            delivered: delivered.clone(),
            busy: Arc::new(AtomicBool::new(false)),
        }),
    );
    let report = run_tick(&cfg).await.expect("siblings tick");
    let deliveries = delivered.lock().unwrap().clone();
    assert_eq!(
        deliveries.len(),
        2,
        "sibling seats must both receive isolated deliveries: {deliveries:?}; outcomes={:?}",
        report.lane_outcomes
    );
    assert!(
        !report
            .lane_outcomes
            .iter()
            .any(|o| o.status == EffectStatus::Superseded),
        "sibling seats must not cross-supersede: {:?}",
        report.lane_outcomes
    );

    let backend = deliveries
        .iter()
        .find(|(_, sid, _)| sid == "executor/b1")
        .expect("backend delivery");
    assert_eq!(backend.0, wake_ticket);
    assert!(
        backend
            .2
            .starts_with("[Orbit wake task=siblings_task role=executor"),
        "unexpected backend prompt: {}",
        backend.2
    );
    assert!(backend.2.contains("backend wake work"));

    let ui = deliveries
        .iter()
        .find(|(_, sid, _)| sid == "executor/u1")
        .expect("ui delivery");
    assert_eq!(ui.0, notify_ticket);
    assert!(
        ui.2.starts_with("[Orbit notify task=siblings_task role=executor"),
        "unexpected ui prompt: {}",
        ui.2
    );
    assert!(ui.2.contains("ui notify work"));

    let effects = EffectJournal::latest_by_ticket(&EffectJournal::read_all(root).unwrap());
    assert_eq!(effects[&wake_ticket].status, EffectStatus::Delivered);
    assert_eq!(effects[&notify_ticket].status, EffectStatus::Delivered);
}
