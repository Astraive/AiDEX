//! A request of the native agent over IPC: the broker's methods (which `aidex approvals`
//! uses) and the conversation's (which the desktop uses) show and answer the same one.

mod common;

use aidex_providers::{
    CapabilitySource, FakeProvider, FakeTurn, Locality, ModelDescriptor, ModelId, ModelRef,
    ProviderId, ToolCallSupport,
};
use aidex_workspace::Workspace;
use aidexd::{
    Client, ClientError, DaemonHandle, ErrorCode,
    methods::{approvals, emergency, tools, vault, workspace::CREATE_DRIVE},
};
use common::{eventually, options, start};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

const PRIVATE: &str = "PRIVATE_CONTENT";

struct Setup {
    _daemon: DaemonHandle,
    client: Client,
    provider: Arc<FakeProvider>,
    workspace: PathBuf,
    conversation: String,
}

fn setup(root: &std::path::Path) -> Setup {
    setup_in(root, "supervised")
}

/// [`setup`] with a conversation in the permission mode `mode`.
fn setup_in(root: &std::path::Path, mode: &str) -> Setup {
    let id = ProviderId::new("local").unwrap();
    let model = ModelDescriptor::new(
        ModelRef::new(id.clone(), ModelId::new("coder").unwrap()),
        Locality::Local,
        65_536,
    )
    .with_tool_calls(ToolCallSupport::Native)
    .with_source(CapabilitySource::Configured);
    let provider = Arc::new(FakeProvider::new(id, Locality::Local).with_model(model));
    let daemon = start(root, options(), |daemon| {
        let models = daemon.services().models();
        models.registry().register_shared(provider.clone()).unwrap();
    });
    let mut client = Client::connect(root, "test-native-approvals").unwrap();
    client
        .call(vault::INIT, json!({"passphrase": "fixture passphrase"}))
        .unwrap();
    let workspace: Workspace = client
        .call_as(CREATE_DRIVE, json!({"name": "project"}))
        .unwrap();
    let configuration = json!({
        "title": "fixture", "workspace_id": workspace.id.as_str(), "mode": "agent",
        "provider_id": "local", "model_id": "coder", "permission_mode": mode,
    });
    let created = client.call("conversation.create", configuration).unwrap();
    Setup {
        _daemon: daemon,
        client,
        provider,
        workspace: PathBuf::from(&workspace.path),
        conversation: created["id"].as_str().unwrap().to_owned(),
    }
}

impl Setup {
    /// Start a run that asks to write `name`: its id and that of its request.
    fn asks_to_write(&mut self, name: &str) -> (String, String) {
        let input = json!({"path": name, "content": PRIVATE}).to_string();
        self.provider
            .push_turn(FakeTurn::tool_call("fs_write", input));
        let message = json!({
            "session_id": self.conversation, "content": "write it", "command_id": name,
        });
        let run = self.client.call("message.send", message).unwrap();
        let run = run["id"].as_str().unwrap().to_owned();
        let waiting = self.ended(&run);
        assert_eq!(waiting["status"], "waiting_approval", "{waiting}");
        let asked = self.asked(&run);
        assert_eq!(asked["status"], "pending");
        (run, asked["id"].as_str().unwrap().to_owned())
    }

    /// The run once no thread works on it.
    fn ended(&mut self, run: &str) -> Value {
        let mut found = Value::Null;
        eventually("the run to stop", || {
            found = self.client.call("run.get", json!({"id": run})).unwrap();
            !matches!(found["status"].as_str(), Some("pending" | "running"))
        });
        found
    }

    /// The request of `run` as the desktop lists it.
    fn asked(&mut self, run: &str) -> Value {
        let listed = self
            .client
            .call("approval.list", json!({"run_id": run}))
            .unwrap();
        assert_eq!(listed["total_approvals"], 1, "{listed}");
        listed["approvals"][0].clone()
    }

    fn record(&mut self, id: &str) -> Value {
        self.client
            .call(approvals::SHOW, json!({"id": id}))
            .unwrap()
    }

    fn resolve(&mut self, id: &str, decision: &str) -> Result<Value, ClientError> {
        self.client
            .call(approvals::RESOLVE, json!({"id": id, "decision": decision}))
    }

    fn written(&self, name: &str) -> bool {
        self.workspace.join(name).exists()
    }
}

fn reason(error: &ClientError) -> Option<&str> {
    match error {
        ClientError::Rpc {
            data: Some(data), ..
        } => data["reason"].as_str(),
        _ => None,
    }
}

#[test]
fn both_ways_to_answer_decide_the_same_request() {
    let root = common::temp_drive();
    let mut s = setup(root.path());

    // Asked once, listed under one id, and shown with what it writes.
    let (run, id) = s.asks_to_write("a.txt");
    s.provider.push_turn(FakeTurn::text("done"));
    let pending: approvals::ApprovalList = s
        .client
        .call_as(approvals::LIST, json!({"state": "pending"}))
        .unwrap();
    assert_eq!(pending.approvals.len(), 1);
    assert_eq!(pending.approvals[0].approval_id.as_str(), id);
    let shown = s.record(&id);
    assert_eq!(shown["card"]["targets"], json!(["a.txt"]), "{shown}");
    assert!(shown["card"].to_string().contains(PRIVATE), "{shown}");
    // Both say how risky it is, what it does and where, what an answer can cover, and
    // how long it waits.
    let asked = s.asked(&run);
    for field in [
        "risk",
        "effect",
        "workspace_id",
        "workspace_name",
        "scope_options",
        "expires_at",
    ] {
        assert!(!shown["card"][field].is_null(), "{field}: {shown}");
        assert_eq!(asked[field], shown["card"][field], "{field}");
    }
    assert_eq!(asked["scope_options"], json!(["once"]));
    assert_eq!(asked["workspace_name"], "project");
    assert!(
        asked["effect"].as_str().unwrap().contains("a.txt"),
        "{asked}"
    );

    // The broker's own way: the run continues by itself.
    let continued = s
        .client
        .call(tools::CONTINUE, json!({"approval_id": id}))
        .unwrap_err();
    assert_eq!(reason(&continued), Some("in_conversation"));
    let refused = s.resolve(&id, "approve_session").unwrap_err();
    assert_eq!(reason(&refused), Some("scope_not_offered"));
    assert!(!s.written("a.txt"));
    let approved = s.resolve(&id, "approve_once").unwrap();
    assert_eq!(approved["state"]["status"], "approved");
    // The answer says what was answered.
    assert_eq!(approved["card"]["targets"], json!(["a.txt"]));
    assert_eq!(s.ended(&run)["status"], "completed");
    assert!(s.written("a.txt"));
    assert_eq!(s.asked(&run)["status"], "approved");
    // Its details are gone from the record once it is answered.
    assert!(!s.record(&id).to_string().contains(PRIVATE));
    let again = s.resolve(&id, "deny").unwrap_err();
    assert_eq!(reason(&again), Some("already_resolved"));

    // The desktop's way decides the broker's record.
    let (run, id) = s.asks_to_write("b.txt");
    s.provider.push_turn(FakeTurn::text("done"));
    let fingerprint = s.asked(&run)["fingerprint"].clone();
    let answer = json!({
        "id": id, "fingerprint": fingerprint, "approved": true, "command_id": "answer",
    });
    s.client.call("approval.respond", answer).unwrap();
    assert_eq!(s.ended(&run)["status"], "completed");
    assert!(s.written("b.txt"));
    assert_eq!(s.record(&id)["state"]["status"], "approved");

    // Denied: the run goes on without it.
    let (run, id) = s.asks_to_write("c.txt");
    s.provider.push_turn(FakeTurn::text("done"));
    let denied = s.resolve(&id, "deny").unwrap();
    assert_eq!(denied["state"]["status"], "denied");
    assert_eq!(s.ended(&run)["status"], "completed");
    assert_eq!(s.asked(&run)["status"], "denied");
    assert!(!s.written("c.txt"));
}

#[test]
fn a_request_that_is_taken_back_stops_its_run() {
    let root = common::temp_drive();
    let mut s = setup(root.path());
    let (run, id) = s.asks_to_write("a.txt");
    s.client.call(approvals::REVOKE, json!({"id": id})).unwrap();
    assert_eq!(s.ended(&run)["status"], "interrupted");
    assert_eq!(s.asked(&run)["status"], "expired");
    assert_eq!(
        reason(&s.resolve(&id, "approve_once").unwrap_err()),
        Some("approval_revoked")
    );
    s.client.call("run.cancel", json!({"id": run})).unwrap();

    let (run, id) = s.asks_to_write("b.txt");
    let report = s.client.call(emergency::STOP, json!({})).unwrap();
    assert_eq!(report["cancelled_approvals"], json!([id]));
    assert_eq!(s.ended(&run)["status"], "cancelled");
    assert_eq!(s.record(&id)["state"]["status"], "cancelled");
    s.client.call(emergency::RESUME, json!({})).unwrap();

    // A locked vault gives up what waited and shows nothing of it.
    let (_, id) = s.asks_to_write("c.txt");
    s.client.call(vault::LOCK, json!({})).unwrap();
    let record = s.record(&id);
    assert_eq!(record["state"]["status"], "cancelled");
    assert!(!record.to_string().contains("c.txt"), "{record}");
    let late = s.resolve(&id, "approve_once").unwrap_err();
    assert_eq!(reason(&late), Some("approval_cancelled"));
    for name in ["a.txt", "b.txt", "c.txt"] {
        assert!(!s.written(name), "{name}");
    }
}

/// A run that can go on waits until the stop is lifted, and no other one starts.
#[test]
fn an_emergency_stop_holds_an_interrupted_agent_run_until_it_is_lifted() {
    let root = common::temp_drive();
    let mut s = setup(root.path());
    let (run, id) = s.asks_to_write("a.txt");
    s.client.call(approvals::REVOKE, json!({"id": id})).unwrap();
    assert_eq!(s.ended(&run)["status"], "interrupted");
    s.client.call(emergency::STOP, json!({})).unwrap();
    let asked = s.provider.requests().len();
    let message = json!({
        "session_id": s.conversation, "content": "write it", "command_id": "other",
    });
    for (method, params) in [
        ("run.resume", json!({"id": run})),
        ("agent.start", message.clone()),
        ("message.send", message),
    ] {
        let refused = s.client.call(method, params).unwrap_err();
        let kind = refused.rpc_kind();
        assert_eq!(kind, Some(ErrorCode::PolicyDenied), "{method}: {refused}");
        assert_eq!(reason(&refused), Some("emergency_stop"), "{method}");
    }
    assert_eq!(s.ended(&run)["status"], "interrupted");
    let conversation = json!({"id": s.conversation});
    let stored = s.client.call("conversation.get", conversation).unwrap();
    assert_eq!(stored["total_runs"], 1, "{stored}");
    assert_eq!(s.provider.requests().len(), asked);

    s.client.call(emergency::RESUME, json!({})).unwrap();
    s.provider.push_turn(FakeTurn::text("done"));
    s.client.call("run.resume", json!({"id": run})).unwrap();
    assert_eq!(s.ended(&run)["status"], "completed");
}

/// The stop ends the command, and the run is recorded as stopped rather than as failed.
#[test]
fn an_emergency_stop_cancels_a_run_whose_command_is_running() {
    let root = common::temp_drive();
    let mut s = setup_in(root.path(), "full_access");
    let command = if cfg!(windows) {
        json!({"program": "ping", "args": ["-n", "60", "127.0.0.1"]})
    } else {
        json!({"program": "sleep", "args": ["60"]})
    };
    s.provider
        .push_turn(FakeTurn::tool_call("shell_exec", command.to_string()));
    let message = json!({
        "session_id": s.conversation, "content": "wait", "command_id": "wait",
    });
    let run = s.client.call("message.send", message).unwrap();
    let run = run["id"].as_str().unwrap().to_owned();
    eventually("the command to start", || {
        let page = json!({"after": 0, "limit": 256});
        let page = s.client.call("events.replay", page).unwrap();
        page.to_string().contains("process.started")
    });
    let report = s.client.call(emergency::STOP, json!({})).unwrap();
    assert_eq!(report["cancelled_calls"], 1, "{report}");
    let ended = s.ended(&run);
    assert_eq!(ended["status"], "cancelled", "{ended}");
}
