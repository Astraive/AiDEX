//! The external runtime contract: resumable references and the native identity event.
use aidex_core::CancelToken;
use aidex_native_sessions::{
    LiveRuntimeSession, Mode, PermissionMode, RuntimeCapabilities, RuntimeControl,
    RuntimeDescriptor, RuntimeError, RuntimeEvent, RuntimeExecutor, RuntimeReply, RuntimeRequest,
    RuntimeResponse, RuntimeStatus, SharedRuntimeSession, is_resumable_reference,
};
use serde_json::json;

#[test]
fn only_references_bound_to_a_native_branch_and_snapshot_are_resumable() {
    // The shape main saved before native continuation.
    let legacy = json!({
        "runtime_id": "codex",
        "native_session_id": "thread-1",
        "native_turn_id": "turn-1",
        "snapshot_id": "runtime-0a1b",
        "run_id": "run_1",
        "session_id": "session_1"
    });
    assert!(!is_resumable_reference(&legacy));
    let mut bound = legacy.clone();
    bound["native_branch_id"] = json!("branch-root");
    bound["snapshot_digest"] = json!("5f0e");
    assert!(is_resumable_reference(&bound));
    for (key, value) in [
        ("native_branch_id", json!("")),
        ("native_branch_id", json!(7)),
        ("snapshot_digest", json!("  ")),
        ("snapshot_digest", json!(null)),
    ] {
        let mut broken = bound.clone();
        broken[key] = value;
        assert!(!is_resumable_reference(&broken), "{broken}");
    }
    for key in ["native_branch_id", "snapshot_digest"] {
        let mut missing = bound.clone();
        missing.as_object_mut().unwrap().remove(key);
        assert!(!is_resumable_reference(&missing), "{missing}");
    }
    for other in [json!(null), json!("branch-root"), json!([bound])] {
        assert!(!is_resumable_reference(&other), "{other}");
    }
}

#[test]
fn session_started_uses_the_tagged_runtime_event_shape() {
    let event = RuntimeEvent::SessionStarted {
        runtime_ref: json!({"native_branch_id": "branch-root"}),
    };
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({"type": "session_started", "runtime_ref": {"native_branch_id": "branch-root"}})
    );
    let decoded: RuntimeEvent = serde_json::from_value(wire).unwrap();
    assert!(matches!(
        decoded,
        RuntimeEvent::SessionStarted { runtime_ref } if runtime_ref["native_branch_id"] == "branch-root"
    ));
}

/// An adapter written before open sessions existed: it implements only what
/// the contract required then.
struct TurnsOnly;
impl RuntimeExecutor for TurnsOnly {
    fn descriptor(&self) -> RuntimeDescriptor {
        RuntimeDescriptor {
            id: "turns".into(),
            name: "Turns".into(),
            modes: vec![Mode::Chat],
            permission_modes: vec![PermissionMode::Supervised],
            supports_resume: false,
            supports_approvals: false,
        }
    }
    fn validate(&self, _: &RuntimeRequest) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn execute(
        &self,
        _: &RuntimeRequest,
        _: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        _: &CancelToken,
    ) -> Result<RuntimeResponse, RuntimeError> {
        Ok(RuntimeResponse {
            status: RuntimeStatus::Completed,
            runtime_ref: None,
            message: None,
        })
    }
}

/// A session that can be steered and closed, and nothing else.
struct SteerOnly(std::sync::Mutex<Vec<String>>);
impl LiveRuntimeSession for SteerOnly {
    fn steer(&self, text: &str) -> Result<(), RuntimeError> {
        self.0.lock().unwrap().push(text.into());
        Ok(())
    }
    fn close(&self) -> Result<(), RuntimeError> {
        Ok(())
    }
}

fn request() -> RuntimeRequest {
    serde_json::from_value(json!({
        "session_id": "session_1", "run_id": "run_1", "parent_run_id": null,
        "operation": "start", "mode": "chat", "workspace": null,
        "permission_mode": "supervised", "instructions": "", "model": null,
        "messages": [], "max_steps": 1, "max_tokens": 1, "runtime_ref": null, "approvals": []
    }))
    .unwrap()
}

#[test]
fn a_runtime_without_open_sessions_says_so_with_a_typed_error() {
    let runtime: Box<dyn RuntimeExecutor> = Box::new(TurnsOnly);
    assert_eq!(runtime.capabilities(), RuntimeCapabilities::default());
    assert!(!runtime.capabilities().live_session);
    let error = runtime.open_session(&request()).err().unwrap();
    assert!(error.is_unsupported(), "{error}");
    assert_eq!(error.code, RuntimeError::UNSUPPORTED);
    let other = RuntimeError {
        code: "vault_locked".into(),
        message: "the vault is locked".into(),
    };
    assert!(!other.is_unsupported());
}

#[test]
fn an_open_session_refuses_each_action_it_does_not_have() {
    let recorded = std::sync::Arc::new(SteerOnly(Default::default()));
    let session: SharedRuntimeSession = recorded.clone();
    session.steer("look at the tests first").unwrap();
    session.close().unwrap();
    assert_eq!(*recorded.0.lock().unwrap(), ["look at the tests first"]);

    let mut events = 0;
    let sent = session.send(
        &request(),
        &mut |_| {
            events += 1;
            RuntimeControl::Continue
        },
        &CancelToken::new(),
    );
    let refused = [
        sent.err(),
        session.queue("then this").err(),
        session.respond("ask_1", &RuntimeReply::Cancelled {}).err(),
        session.interrupt().err(),
        session.set_model("other").err(),
        session.set_effort("high").err(),
        session.commands().err(),
    ];
    for error in refused {
        let error = error.expect("an action without an implementation succeeded");
        assert!(error.is_unsupported(), "{error}");
    }
    assert_eq!(events, 0);
}

#[test]
fn live_details_keep_what_the_runtime_did_not_report_absent() {
    let wire = json!({"type": "usage", "usage": {"input_tokens": 12, "output_tokens": 0}});
    let event: RuntimeEvent = serde_json::from_value(wire.clone()).unwrap();
    let RuntimeEvent::Usage { usage } = &event else {
        panic!("{event:?}")
    };
    assert_eq!(usage.output_tokens, Some(0));
    assert_eq!(usage.cost_micro_usd, None);
    assert_eq!(serde_json::to_value(&event).unwrap(), wire);
    // An answer repeats the labels that were offered and may add typed text.
    let reply = json!({"type": "answers", "answers": [
        {"id": "q1", "selected": ["Yes"]},
        {"id": "q2", "selected": [], "text": "neither"}
    ]});
    let decoded: RuntimeReply = serde_json::from_value(reply.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), reply);
}
