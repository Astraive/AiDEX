//! The native agent on a broker it shares: one record per approval, whoever looks at it
//! or answers it, and a run that says how it ended.
use aidex_broker::{
    ApprovalRefusal, Broker, BrokerConfig, BrokerError, ManualClock, Principal,
    approvals::{ApprovalFilter, ApprovalResolution, ApprovalStatus},
};
use aidex_core::{EntityId, Timestamp};
use aidex_events::{Cursor, EventFilter, EventLog, EventSink, RetentionPolicy};
use aidex_harness::{ConversationTools, EMERGENCY_STOP, NativeEngine, NoExtensions, start_refusal};
use aidex_native_sessions::{Mode, PermissionMode, Run, RunStatus, SessionStore, TaskGraphStatus};
use aidex_providers::{
    CapabilitySource, FakeProvider, FakeScript, FakeTurn, Locality, ModelDescriptor, ModelId,
    ModelRef, NoVault, OfflineMode, ProviderError, ProviderId, ProviderRegistry, ToolCallSupport,
};
use aidex_vault::{KdfParams, SecretString, VaultService, VaultServiceConfig};
use aidex_workspace::WorkspaceRegistry;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

const PASSPHRASE: &str = "fixture-passphrase";
const DAY_MILLIS: i64 = 24 * 60 * 60 * 1000;
const WRITE: &str = r#"{"path":"file.txt","content":"PRIVATE_CONTENT"}"#;

/// What one daemon process holds; dropping it is the end of that process.
struct Daemon {
    engine: Arc<NativeEngine>,
    broker: Arc<Broker>,
    provider: Arc<FakeProvider>,
    events: EventLog,
    clock: Arc<ManualClock>,
}

/// Open the drive as a daemon starting on it does, its model answering `turns`.
fn open(drive: &Path, turns: Vec<FakeTurn>) -> Daemon {
    let paths = aidex_drive::DrivePaths::open(drive).unwrap();
    let vault = VaultService::open(
        paths.ensure_dir(&paths.vault()).unwrap(),
        VaultServiceConfig {
            kdf: KdfParams::new(8, 1, 1).unwrap(),
            idle_timeout: None,
        },
    )
    .unwrap();
    let passphrase = SecretString::from(PASSPHRASE.to_owned());
    if vault.init(&passphrase, false).is_err() {
        vault.unlock(&passphrase).unwrap();
    }
    let sessions = paths.ensure_dir(&paths.sessions()).unwrap();
    let store =
        Arc::new(SessionStore::open(sessions.join("native.sqlite3"), Arc::new(vault)).unwrap());
    let registry = Arc::new(
        ProviderRegistry::load(
            &paths,
            Arc::new(NoVault::default()),
            Arc::new(OfflineMode::new(false)),
        )
        .unwrap(),
    );
    let model = ModelDescriptor::new(
        ModelRef::new(
            ProviderId::new("fixture").unwrap(),
            ModelId::new("small").unwrap(),
        ),
        Locality::Local,
        65536,
    )
    .with_tool_calls(ToolCallSupport::Native)
    .with_source(CapabilitySource::Configured);
    let provider = Arc::new(
        FakeProvider::new(ProviderId::new("fixture").unwrap(), Locality::Local)
            .with_model(model)
            .with_script(turns.into_iter().collect::<FakeScript>()),
    );
    registry.register_shared(provider.clone()).unwrap();
    let workspaces = Arc::new(WorkspaceRegistry::open(&paths).unwrap());
    let events =
        EventLog::open(sessions.join("events.sqlite3"), RetentionPolicy::default()).unwrap();
    let sink: Arc<dyn EventSink> = Arc::new(events.clone());
    let clock = Arc::new(ManualClock::new(&Timestamp::now()));
    let tools = ConversationTools::new();
    let broker = Arc::new(
        Broker::builder(
            BrokerConfig::for_drive(&paths).unwrap(),
            Arc::clone(&workspaces) as _,
            Arc::clone(&sink),
        )
        .conversation_tools(tools.tools().unwrap())
        .clock(clock.clone())
        .open()
        .unwrap(),
    );
    let engine = NativeEngine::with_broker(
        store,
        registry,
        workspaces,
        sink,
        Arc::clone(&broker),
        &tools,
        Arc::new(NoExtensions),
    );
    Daemon {
        engine,
        broker,
        provider,
        events,
        clock,
    }
}

struct Fixture {
    drive: tempfile::TempDir,
    workspace: tempfile::TempDir,
    session: String,
    daemon: Daemon,
}

fn fixture(mode: PermissionMode, turns: Vec<FakeTurn>) -> Fixture {
    let drive = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    aidex_drive::init_with(
        drive.path(),
        aidex_drive::InitOptions {
            require_removable: false,
        },
    )
    .unwrap();
    let paths = aidex_drive::DrivePaths::open(drive.path()).unwrap();
    let added = WorkspaceRegistry::open(&paths)
        .unwrap()
        .add_host(workspace.path(), Some("fixture"))
        .unwrap();
    let daemon = open(drive.path(), turns);
    let configuration = serde_json::json!({
        "title": "fixture", "workspace_id": added.id, "mode": Mode::Agent,
        "provider_id": "fixture", "model_id": "small", "permission_mode": mode,
    });
    let session = daemon
        .engine
        .store()
        .create(serde_json::from_value(configuration).unwrap())
        .unwrap()
        .id;
    Fixture {
        drive,
        workspace,
        session,
        daemon,
    }
}

impl Fixture {
    /// End the daemon and start another on the same drive.
    fn restart(self, turns: Vec<FakeTurn>) -> Self {
        let Self {
            drive,
            workspace,
            session,
            daemon,
        } = self;
        until(|| !daemon.engine.has_active());
        drop(daemon);
        let daemon = open(drive.path(), turns);
        Self {
            drive,
            workspace,
            session,
            daemon,
        }
    }

    fn start(&self, command: &str) -> Run {
        let run = self
            .daemon
            .engine
            .start(&self.session, command, command, None)
            .unwrap();
        self.stopped(&run.id)
    }

    /// The run once it waits or ended.
    fn stopped(&self, id: &str) -> Run {
        let run = || self.daemon.engine.store().run(id).unwrap();
        until(|| !matches!(run().status, RunStatus::Pending | RunStatus::Running));
        run()
    }

    /// A run waiting to write `file.txt`, and the id of its approval.
    fn waiting(&self) -> (Run, EntityId) {
        let run = self.start("write");
        assert_eq!(run.status, RunStatus::WaitingApproval, "{:?}", run.error);
        (run.clone(), self.asked(&run))
    }

    /// The id of the request `run` waits for.
    fn asked(&self, run: &Run) -> EntityId {
        let approvals = self.daemon.engine.approvals(Some(&run.id)).unwrap();
        let mut pending = approvals.iter().filter(|a| a.status == "pending");
        let id = EntityId::new(pending.next().unwrap().id.as_str()).unwrap();
        assert!(pending.next().is_none());
        id
    }

    fn record(&self, id: &EntityId) -> ApprovalStatus {
        self.daemon.broker.approval(id).unwrap().status()
    }

    /// The status of the same request in the encrypted conversation.
    fn stored(&self, id: &EntityId) -> String {
        self.daemon.engine.approval(id.as_str()).unwrap().status
    }

    fn written(&self) -> bool {
        self.workspace.path().join("file.txt").exists()
    }

    /// What was published once every run's thread is done.
    fn event_names(&self) -> Vec<&'static str> {
        until(|| !self.daemon.engine.has_active());
        let all = EventFilter::default();
        let replay = self.daemon.events.replay(&all, Cursor::ZERO, 256).unwrap();
        replay.events.iter().map(|e| e.event.name()).collect()
    }
}

fn until(done: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < limit, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn write_then(text: &str) -> Vec<FakeTurn> {
    vec![FakeTurn::tool_call("fs_write", WRITE), FakeTurn::text(text)]
}

#[test]
fn a_request_has_one_record_that_only_its_conversation_answers() {
    let f = fixture(PermissionMode::Supervised, write_then("done"));
    let (run, id) = f.waiting();
    let listed = f
        .daemon
        .broker
        .list_approvals(&ApprovalFilter::pending())
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].approval_id, id);
    assert_eq!(listed[0].session_id.as_str(), f.session);
    assert_eq!(listed[0].tool_id, "fs.write");
    let kept = f.daemon.engine.approval(id.as_str()).unwrap();
    assert_eq!(kept.fingerprint, listed[0].intent_fingerprint);
    assert_eq!(kept.arguments["content"], "PRIVATE_CONTENT");
    // The broker's database is not encrypted.
    let record = serde_json::to_string(&listed[0]).unwrap();
    for private in ["PRIVATE_CONTENT", "file.txt"] {
        assert!(!record.contains(private), "{record}");
    }
    // Deciding the record alone would leave the run behind.
    let refused = f.daemon.broker.resolve_approval(
        &id,
        ApprovalResolution::ApproveOnce,
        &Principal::LocalUser,
    );
    assert!(
        matches!(
            refused,
            Err(BrokerError::Approval {
                refusal: ApprovalRefusal::InConversation,
                ..
            })
        ),
        "{refused:?}"
    );
    assert!(!f.written());

    f.daemon.engine.answer_approval(id.as_str(), true).unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Completed);
    assert!(f.written());
    assert_eq!(f.record(&id), ApprovalStatus::Approved);
    assert_eq!(f.stored(&id), "approved");
    // Answered once: again changes nothing, and otherwise is refused.
    f.daemon.engine.answer_approval(id.as_str(), true).unwrap();
    f.daemon
        .engine
        .answer_approval(id.as_str(), false)
        .unwrap_err();
    assert_eq!(f.daemon.provider.requests().len(), 2);
}

#[test]
fn a_denied_call_never_runs() {
    let f = fixture(PermissionMode::Supervised, write_then("understood"));
    let (run, id) = f.waiting();
    f.daemon.engine.answer_approval(id.as_str(), false).unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Completed);
    assert_eq!(f.record(&id), ApprovalStatus::Denied);
    assert_eq!(f.stored(&id), "denied");
    // Nor can anything run it later.
    f.daemon
        .engine
        .answer_approval(id.as_str(), true)
        .unwrap_err();
    f.daemon.broker.continue_in_conversation(&id).unwrap_err();
    assert!(!f.written());
    let names = f.event_names();
    assert!(names.contains(&"approval.denied"), "{names:?}");
    assert!(!names.contains(&"tool.started"), "{names:?}");
    // The model hears that the user said no.
    let told = &f.daemon.provider.requests()[1].messages;
    assert!(told.last().unwrap().content.contains("denied by user"));
}

/// Withdraw the request in a way that is not an answer, check how the run ended, and
/// return the fixture with the run and the request.
fn withdrawn(
    withdraw: impl Fn(&Fixture, &Run, &EntityId),
    status: ApprovalStatus,
    ends: RunStatus,
) -> (Fixture, Run, EntityId) {
    let mut turns = write_then("done");
    turns.insert(0, FakeTurn::tool_call("fs_write", WRITE));
    let f = fixture(PermissionMode::Supervised, turns);
    let (run, id) = f.waiting();
    withdraw(&f, &run, &id);
    let run = f.stopped(&run.id);
    assert_eq!(run.status, ends, "{:?}", run.error);
    assert_eq!(f.record(&id), status);
    assert_eq!(f.stored(&id), "expired");
    f.daemon
        .engine
        .answer_approval(id.as_str(), true)
        .unwrap_err();
    f.daemon.broker.continue_in_conversation(&id).unwrap_err();
    assert!(!f.written());
    (f, run, id)
}

#[test]
fn a_withdrawn_request_interrupts_its_run_which_asks_again_when_resumed() {
    let revoke = |f: &Fixture, _: &Run, id: &EntityId| {
        f.daemon
            .broker
            .revoke_approval(id, &Principal::LocalUser, None)
            .unwrap();
    };
    let expire = |f: &Fixture, _: &Run, _: &EntityId| {
        f.daemon.clock.advance_millis(DAY_MILLIS + 1);
        assert_eq!(f.daemon.broker.expire_due().unwrap().len(), 1);
    };
    for (f, run, id) in [
        withdrawn(revoke, ApprovalStatus::Revoked, RunStatus::Interrupted),
        withdrawn(expire, ApprovalStatus::Expired, RunStatus::Interrupted),
    ] {
        let error = run.error.unwrap();
        assert!(error.contains("resume the run"), "{error}");
        f.daemon.engine.resume(&run.id).unwrap();
        let again = f.stopped(&run.id);
        assert_eq!(again.status, RunStatus::WaitingApproval);
        let second = f.asked(&again);
        assert_ne!(second, id);
        f.daemon
            .engine
            .answer_approval(second.as_str(), true)
            .unwrap();
        assert_eq!(f.stopped(&run.id).status, RunStatus::Completed);
        assert!(f.written());
    }
}

#[test]
fn stopping_a_waiting_run_takes_its_request_back() {
    withdrawn(
        |f, run, _| {
            f.daemon.engine.cancel(&run.id).unwrap();
        },
        ApprovalStatus::Cancelled,
        RunStatus::Cancelled,
    );
    withdrawn(
        |f, _, _| {
            f.daemon
                .broker
                .emergency_stop("fixture", &Principal::LocalUser)
                .unwrap();
        },
        ApprovalStatus::Cancelled,
        RunStatus::Cancelled,
    );
}

#[test]
fn no_run_starts_or_resumes_during_an_emergency_stop() {
    let f = fixture(PermissionMode::Supervised, write_then("done"));
    let (run, id) = f.waiting();
    let user = Principal::LocalUser;
    f.daemon.broker.revoke_approval(&id, &user, None).unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Interrupted);
    f.daemon.broker.emergency_stop("fixture", &user).unwrap();

    let engine = &f.daemon.engine;
    let stored = engine.store().get(&f.session).unwrap();
    for refused in [
        engine.start(&f.session, "again", "again", None),
        engine.resume(&run.id),
    ] {
        let error = refused.unwrap_err();
        let (reason, detail) = start_refusal(&error).unwrap();
        assert_eq!(reason, EMERGENCY_STOP);
        assert!(detail.contains("in effect (fixture)"), "{detail}");
    }
    // A message that was accepted before still names its run.
    let sent = engine.start(&f.session, "write", "write", None).unwrap();
    assert_eq!(sent.id, run.id);
    assert_eq!(sent.status, RunStatus::Interrupted);
    let after = engine.store().get(&f.session).unwrap();
    assert_eq!(after.runs.len(), stored.runs.len());
    assert_eq!(after.messages, stored.messages);
    assert_eq!(f.daemon.provider.requests().len(), 1);

    f.daemon.broker.resume_operations(&user).unwrap();
    engine.resume(&run.id).unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Completed);
    assert!(!f.written());
}

#[test]
fn no_child_run_starts_during_an_emergency_stop() {
    // The parent works until it is cancelled below.
    let turns = vec![
        FakeTurn::text("never").with_delay(Duration::from_secs(600)),
        FakeTurn::text("part done"),
    ];
    let f = fixture(PermissionMode::Supervised, turns);
    let engine = &f.daemon.engine;
    let parent = engine.start(&f.session, "go", "go", None).unwrap();
    until(|| f.daemon.provider.requests().len() == 1);
    let user = Principal::LocalUser;
    f.daemon.broker.emergency_stop("fixture", &user).unwrap();
    let child = || engine.start(&f.session, "part", "part", Some(parent.id.clone()));
    let error = child().unwrap_err();
    assert_eq!(start_refusal(&error).unwrap().0, EMERGENCY_STOP);
    assert_eq!(engine.store().get(&f.session).unwrap().runs.len(), 1);
    assert_eq!(f.daemon.provider.requests().len(), 1);

    f.daemon.broker.resume_operations(&user).unwrap();
    let child = child().unwrap();
    assert_eq!(f.stopped(&child.id).status, RunStatus::Completed);
    engine.cancel(&parent.id).unwrap();
    assert_eq!(f.stopped(&parent.id).status, RunStatus::Cancelled);
}

#[test]
fn an_emergency_stop_ends_a_task_graph_before_its_next_task() {
    let task = |id: &str, role: &str, after: &[&str]| {
        serde_json::json!({
            "id": id, "prompt": id, "role": role, "depends_on": after,
            "input_artifacts": [], "step_budget": 2,
        })
    };
    let nodes = [
        task("work", "worker", &[]),
        task("check", "verifier", &["work"]),
    ];
    let graph = serde_json::json!({"max_parallel": 1, "max_steps": 6, "nodes": nodes});
    let turns = vec![
        FakeTurn::tool_call("agent_orchestrate", graph.to_string()),
        FakeTurn::text("under way"),
        // Long enough for the stop to begin before the first task is done.
        FakeTurn::text("done").with_delay(Duration::from_secs(4)),
        FakeTurn::text("never"),
    ];
    let f = fixture(PermissionMode::FullAccess, turns);
    let engine = &f.daemon.engine;
    let run = engine.start(&f.session, "go", "go", None).unwrap();
    until(|| f.daemon.provider.requests().len() == 3);
    let user = Principal::LocalUser;
    f.daemon.broker.emergency_stop("fixture", &user).unwrap();
    let ended = f.stopped(&run.id);
    assert_eq!(ended.status, RunStatus::Cancelled, "{:?}", ended.error);
    let stored = engine.store().get(&f.session).unwrap();
    assert_eq!(stored.task_graphs[0].status, TaskGraphStatus::Cancelled);
    assert_eq!(stored.runs.len(), 2);
    assert_eq!(f.daemon.provider.requests().len(), 3);
}

#[test]
fn an_emergency_stop_ends_a_run_before_its_next_call_or_model_request() {
    let artifact = r##"{"name":"a.md","kind":"document","content":"# A"}"##;
    let busy = ProviderError::Unavailable {
        reason: "busy".into(),
    };
    let stopped_while_asking = |turn: FakeTurn| {
        // Long enough for the stop to begin before the model has answered.
        let turns = vec![
            turn.with_delay(Duration::from_secs(4)),
            FakeTurn::text("never"),
        ];
        let f = fixture(PermissionMode::FullAccess, turns);
        let run = f.daemon.engine.start(&f.session, "go", "go", None).unwrap();
        until(|| f.daemon.provider.requests().len() == 1);
        // Only the broker is told: nothing cancels the run's own work.
        let user = Principal::LocalUser;
        f.daemon.broker.emergency_stop("fixture", &user).unwrap();
        let ended = f.stopped(&run.id);
        assert_eq!(ended.status, RunStatus::Cancelled, "{:?}", ended.error);
        assert_eq!(f.daemon.provider.requests().len(), 1);
        assert!(!f.written());
        assert!(!f.event_names().contains(&"task.failed"));
    };
    std::thread::scope(|scope| {
        for turn in [
            // A call that needs no approval, and one whose refusal the model could read.
            FakeTurn::tool_call("fs_write", WRITE),
            FakeTurn::tool_call("artifact_create", artifact),
            // A request that would be repeated.
            FakeTurn::error(busy),
        ] {
            scope.spawn(move || stopped_while_asking(turn));
        }
    });
}

#[test]
fn a_restart_withdraws_what_waited_and_resuming_asks_again() {
    let f = fixture(PermissionMode::Supervised, write_then("never"));
    let (run, id) = f.waiting();
    let mut f = f.restart(write_then("done"));
    // Nobody can answer for the ended daemon: the record says so at once, and the run
    // as soon as its private records can be read.
    assert_eq!(f.record(&id), ApprovalStatus::Cancelled);
    f.daemon
        .engine
        .answer_approval(id.as_str(), true)
        .unwrap_err();
    f.daemon.engine.reconcile_after_unlock().unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Interrupted);
    assert_eq!(f.stored(&id), "expired");
    assert!(!f.written());
    f.daemon.engine.resume(&run.id).unwrap();
    let again = f.stopped(&run.id);
    assert_eq!(again.status, RunStatus::WaitingApproval);
    f.daemon
        .engine
        .answer_approval(f.asked(&again).as_str(), true)
        .unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Completed);
    assert!(f.written());
    f = f.restart(vec![]);
    f.daemon.engine.reconcile_after_unlock().unwrap();
    assert_eq!(f.stopped(&run.id).status, RunStatus::Completed);
}

#[test]
fn the_events_and_checkpoint_of_a_completed_task_survive_a_restart() {
    let f = fixture(PermissionMode::AutoAcceptEdits, write_then("done"));
    let run = f.start("write");
    assert_eq!(run.status, RunStatus::Completed, "{:?}", run.error);
    let published = f.event_names();
    let f = f.restart(vec![]);
    let names = f.event_names();
    assert_eq!(names, published);
    for name in [
        "task.started",
        "tool.requested",
        "policy.decision",
        "tool.started",
        "tool.completed",
        "task.completed",
    ] {
        assert!(names.contains(&name), "{name} missing from {names:?}");
    }
    let last = f.stopped(&run.id).transcript.pop().unwrap();
    assert_eq!(last.content, "done");
    let detail = f.daemon.engine.store().get(&f.session).unwrap();
    assert_eq!(detail.checkpoints.len(), 1);
    let checkpoint = &detail.checkpoints[0];
    assert_eq!(checkpoint.run_id, run.id);
    // It still undoes the work.
    f.daemon
        .engine
        .restore(&f.session, &checkpoint.id, &checkpoint.after_digest)
        .unwrap();
    assert!(!f.written());
}

#[test]
fn the_permission_mode_decides_which_calls_ask() {
    use PermissionMode::{Auto, AutoAcceptEdits, FullAccess, Supervised};
    let write = ("fs_write", WRITE);
    let delete = ("fs_delete", r#"{"path":"old.txt","recursive":false}"#);
    let read = ("fs_read", r#"{"path":"old.txt"}"#);
    for (mode, call, asks) in [
        (Supervised, write, true),
        (Auto, write, true),
        (AutoAcceptEdits, write, false),
        (FullAccess, write, false),
        (Supervised, delete, true),
        (AutoAcceptEdits, delete, true),
        (FullAccess, delete, true),
        (Supervised, read, false),
        (FullAccess, read, false),
    ] {
        let turns = vec![FakeTurn::tool_call(call.0, call.1), FakeTurn::text("done")];
        let f = fixture(mode, turns);
        std::fs::write(f.workspace.path().join("old.txt"), "old").unwrap();
        let run = f.start("go");
        let expected = if asks {
            RunStatus::WaitingApproval
        } else {
            RunStatus::Completed
        };
        assert_eq!(run.status, expected, "{mode:?} {}: {:?}", call.0, run.error);
        let pending = f
            .daemon
            .broker
            .list_approvals(&ApprovalFilter::pending())
            .unwrap();
        assert_eq!(pending.len(), usize::from(asks), "{mode:?} {}", call.0);
    }
}
