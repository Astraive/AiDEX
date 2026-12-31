//! An open OMP session over RPC, with the adapters' OMP peer as a real process
//! (`AIDEX_TEST_PYTHON`, as in CI). Its message says what it does: `write PATH`,
//! `work` (until `go.txt` exists), or anything else, which it answers.

use super::*;
use crate::{
    lifecycle::ShutdownSignal,
    router::{CallContext, ClientInfo},
};
use aidex_native_sessions::{RUNTIME_DEFAULT_MODEL, RUNTIME_PROVIDER_ID};
use aidex_vault::KdfParams;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PASSPHRASE: &str = "fixture passphrase only";

/// Fields drop in order: the handlers, then the services, then the folders.
struct Fixture {
    router: Router,
    context: CallContext,
    services: Arc<Services>,
    folders: Folders,
}
struct Folders {
    drive: tempfile::TempDir,
    workspace: tempfile::TempDir,
}

/// What a daemon has open on the drive.
fn start(folders: Folders) -> Fixture {
    let shutdown = ShutdownSignal::new();
    let services = Arc::new(Services::open(folders.drive.path(), shutdown.clone()).unwrap());
    services
        .vault()
        .set_kdf_params(KdfParams::new(8, 1, 1).unwrap());
    let mut router = Router::new();
    crate::methods::register_all(&mut router, &services).unwrap();
    Fixture {
        router,
        context: CallContext::detached(ClientInfo::new("runtime-session-test", "1"), shutdown),
        services,
        folders,
    }
}
fn fixture() -> Fixture {
    let f = start(Folders {
        drive: crate::services::testing::temp_drive(),
        workspace: tempfile::tempdir().unwrap(),
    });
    f.ok("vault.init", json!({"passphrase": PASSPHRASE}));
    let python = std::env::var("AIDEX_TEST_PYTHON").unwrap_or_else(|_| "/usr/bin/python3".into());
    let peer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../adapters/tests/peer.py");
    f.ok(
        "runtime.add",
        json!({"id": "omp", "driver": "omp", "executable": python, "argv": ["-u", peer, "omp", "live"]}),
    );
    f
}
impl Fixture {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.router.call(&self.context, method, params)
    }
    fn ok(&self, method: &str, params: Value) -> Value {
        self.call(method, params)
            .unwrap_or_else(|error| panic!("{method}: {error:?}"))
    }
    /// The refusal's code and `data.reason`.
    fn refused(&self, method: &str, params: Value) -> (Option<ErrorCode>, String) {
        let error = self.call(method, params).unwrap_err();
        let reason = error.data.as_ref().map(|data| data["reason"].clone());
        let reason = reason.as_ref().and_then(Value::as_str).unwrap_or_default();
        (error.kind(), reason.to_owned())
    }
    fn conversation(&self, permission: &str) -> String {
        let workspace = self
            .services
            .workspaces()
            .add_host(self.folders.workspace.path(), None)
            .unwrap();
        let created = self.ok(
            "conversation.create",
            json!({
                "runtime_id": "omp",
                "workspace_id": workspace.id,
                "provider_id": RUNTIME_PROVIDER_ID,
                "model_id": RUNTIME_DEFAULT_MODEL,
                "mode": "agent",
                "permission_mode": permission,
            }),
        );
        created["id"].as_str().unwrap().to_owned()
    }
    fn file(&self, name: &str) -> PathBuf {
        self.folders.workspace.path().join(name)
    }
    fn written(&self, name: &str) -> u64 {
        std::fs::metadata(self.file(name)).map_or(0, |file| file.len())
    }
    fn send(&self, session: &str, text: &str) -> String {
        let run = self.ok("runtime.session.send", message(session, text));
        run["id"].as_str().unwrap().to_owned()
    }
    fn state(&self, session: &str) -> Value {
        self.ok("runtime.session.get", json!({"session_id": session}))
    }
    fn wait(&self, run: &str, status: &str) -> Value {
        let mut now = Value::Null;
        until(&format!("the run is {status}"), || {
            now = self.ok("run.get", json!({"id": run}));
            assert!(
                now["status"] == status || now["status"] == "running" || now["status"] == "pending",
                "{now}"
            );
            now["status"] == status
        });
        // Its thread ends a moment later.
        until("the run is over", || {
            status == "waiting_approval" || !self.services.native().has_active()
        });
        now
    }
    /// Begin a command that runs until `go.txt` exists.
    fn work(&self, session: &str) -> String {
        let _ = std::fs::remove_file(self.file("beats.txt"));
        let run = self.send(session, "work");
        until("the command runs", || self.written("beats.txt") > 0);
        run
    }
    fn messages(&self, session: &str) -> Vec<String> {
        let view = self.ok("conversation.get", json!({"id": session}));
        let messages = view["messages"].as_array().unwrap().iter();
        messages
            .map(|m| m["content"].as_str().unwrap().to_owned())
            .collect()
    }
    fn approval(&self, run: &str) -> Value {
        let list = self.ok("approval.list", json!({"run_id": run}));
        list["approvals"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    }
    fn respond(&self, approval: &Value, approved: bool) -> Result<Value, RpcError> {
        self.call(
            "approval.respond",
            json!({
                "id": approval["id"],
                "fingerprint": approval["fingerprint"],
                "approved": approved,
                "command_id": format!("{}-{approved}", approval["id"].as_str().unwrap()),
            }),
        )
    }
    fn resting(&self) -> usize {
        self.services.runtime().unwrap().resting_sessions()
    }
}
fn message(session: &str, text: &str) -> Value {
    json!({
        "session_id": session,
        "content": text,
        "command_id": aidex_native_sessions::id("command").unwrap(),
    })
}
fn until(what: &str, mut is: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !is() {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn messages_reach_the_running_turn_and_an_interrupt_gives_back_the_rest() {
    let f = fixture();
    let session = f.conversation("full_access");
    let state = f.state(&session);
    assert_eq!(state["runtime_id"], "omp");
    assert_eq!(state["run"], Value::Null);
    assert_eq!(state["capabilities"]["steer"], true);
    let closed = (Some(ErrorCode::Conflict), "no_running_turn".to_owned());
    for method in ["runtime.session.steer", "runtime.session.queue"] {
        assert_eq!(f.refused(method, message(&session, "early")), closed);
    }

    let run = f.work(&session);
    f.ok("runtime.session.queue", message(&session, "later"));
    f.ok("runtime.session.steer", message(&session, "now"));
    let state = f.state(&session);
    assert_eq!(state["run"]["id"], *run);
    assert_eq!(state["steering"], json!(["now"]));
    assert_eq!(state["queued"], json!(["later"]));
    std::fs::write(f.file("go.txt"), "").unwrap();
    f.wait(&run, "completed");
    assert_eq!(
        f.messages(&session),
        ["work", "did work", "now", "did now", "later", "did later"]
    );
    assert_eq!(f.state(&session)["queued"], json!([]));

    std::fs::remove_file(f.file("go.txt")).unwrap();
    let run = f.work(&session);
    f.ok("runtime.session.queue", message(&session, "later"));
    let interrupt = |run: &str| json!({"session_id": session, "run_id": run});
    let other = f.refused("runtime.session.interrupt", interrupt("run_other"));
    assert_eq!(other, closed);
    let asked = Instant::now();
    let ended = f.ok("runtime.session.interrupt", interrupt(&run));
    // The adapter's tests measure it; here a busy machine gets some more.
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert_eq!(ended["run"]["status"], "cancelled");
    assert_eq!(ended["messages"], json!(["later"]));
    let beats = f.written("beats.txt");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(f.written("beats.txt"), beats);
    // The conversation goes on in the same process.
    assert_eq!(f.resting(), 1);
    let run = f.send(&session, "hello");
    f.wait(&run, "completed");
    assert_eq!(f.messages(&session).last().unwrap(), "did hello");
    assert_eq!(f.resting(), 1);
}

#[test]
fn a_tool_runs_once_and_only_after_the_person_allowed_it() {
    let f = fixture();
    let session = f.conversation("supervised");
    let run = f.send(&session, "write note.txt");
    f.wait(&run, "waiting_approval");
    let asked = f.approval(&run);
    assert_eq!(asked["tool_name"], "write");
    assert_eq!(asked["arguments"]["arguments"]["path"], "note.txt");
    let words = asked["arguments"]["request"].as_str().unwrap();
    assert!(words.starts_with("Allow tool: write\nPath: note.txt"));
    f.respond(&asked, false).unwrap();
    f.wait(&run, "completed");
    assert_eq!(f.written("note.txt"), 0);

    let run = f.send(&session, "write note.txt");
    f.wait(&run, "waiting_approval");
    let asked = f.approval(&run);
    f.respond(&asked, true).unwrap();
    // The answer was lost on the way, and the client gives it again.
    f.respond(&asked, true).unwrap();
    f.wait(&run, "completed");
    assert_eq!(f.written("note.txt"), 1);

    // The daemon ends while a request waits. Nobody can answer it later, and
    // going on with the run asks again.
    let run = f.send(&session, "write note.txt");
    f.wait(&run, "waiting_approval");
    let asked = f.approval(&run);
    let Fixture {
        router,
        services,
        folders,
        ..
    } = f;
    services.native().shutdown();
    let _ = services.runtime().unwrap().shutdown();
    drop((router, services));
    let f = start(folders);
    f.ok("vault.unlock", json!({"passphrase": PASSPHRASE}));
    assert_eq!(f.ok("run.get", json!({"id": run}))["status"], "interrupted");
    assert_eq!(f.approval(&run)["status"], "expired");
    assert_eq!(f.state(&session)["questions"], json!([]));
    f.respond(&asked, true).unwrap_err();
    assert_eq!(f.written("note.txt"), 1);
    f.ok("run.resume", json!({"id": run}));
    f.wait(&run, "waiting_approval");
    let again = f.approval(&run);
    assert_ne!(again["id"], asked["id"]);
    assert_eq!(f.written("note.txt"), 1);
    f.respond(&again, true).unwrap();
    f.wait(&run, "completed");
    assert_eq!(f.written("note.txt"), 2);
}

#[test]
fn messages_wait_for_the_end_of_an_emergency_stop() {
    let f = fixture();
    let session = f.conversation("full_access");
    let run = f.work(&session);
    f.ok("runtime.session.queue", message(&session, "later"));
    f.ok("emergency.stop", json!({}));
    f.wait(&run, "cancelled");
    let stored = f.messages(&session);
    let stopped = (Some(ErrorCode::PolicyDenied), "emergency_stop".to_owned());
    for method in [
        "runtime.session.queue",
        "runtime.session.steer",
        "runtime.session.send",
    ] {
        let refused = f.refused(method, message(&session, "later"));
        assert_eq!(refused, stopped, "{method}");
    }
    assert_eq!(f.messages(&session), stored);
    assert_eq!(f.resting(), 0);

    f.ok("emergency.resume", Value::Null);
    let run = f.send(&session, "later");
    f.wait(&run, "completed");
    assert_eq!(f.messages(&session).last().unwrap(), "did later");
}

#[test]
fn an_open_process_ends_with_what_it_needs() {
    for how in [
        "vault.lock",
        "network.offline",
        "emergency.stop",
        "delete",
        "shutdown",
    ] {
        let f = fixture();
        let session = f.conversation("full_access");
        let run = f.send(&session, "hello");
        f.wait(&run, "completed");
        assert_eq!(f.resting(), 1, "{how}");
        match how {
            "network.offline" => f.ok(how, json!({"enabled": true})),
            "emergency.stop" => f.ok(how, json!({})),
            "delete" => f.ok("conversation.delete", json!({"id": session})),
            // Also what the daemon does when its drive is gone.
            "shutdown" => {
                let _ = f.services.runtime().unwrap().shutdown();
                Value::Null
            }
            _ => f.ok(how, Value::Null),
        };
        until(how, || f.resting() == 0);
        until(how, || {
            f.services.runtime().unwrap().process_registry().is_empty()
        });
    }
}

#[test]
fn a_model_and_an_effort_are_kept_with_the_conversation() {
    let f = fixture();
    let session = f.conversation("full_access");
    let effort = |effort: &str| json!({"session_id": session, "effort": effort});
    let model = |model: &str| json!({"session_id": session, "model_id": model});
    // No process runs yet, so nothing says which efforts there are.
    let state = f.ok("runtime.session.set_effort", effort("high"));
    assert_eq!(
        (&state["effort"], &state["capabilities"]["efforts"]),
        (&json!("high"), &json!([]))
    );
    let run = f.work(&session);
    let state = f.state(&session);
    assert_eq!(state["effort"], "high");
    assert_eq!(
        state["capabilities"]["efforts"],
        json!(["off", "low", "high"])
    );
    let unknown = (
        Some(ErrorCode::InvalidArgument),
        "effort_unsupported".into(),
    );
    assert_eq!(
        f.refused("runtime.session.set_effort", effort("ultra")),
        unknown
    );
    let unknown = (Some(ErrorCode::InvalidArgument), "model_invalid".into());
    let refused = f.refused(
        "runtime.session.set_model",
        model("fixture-provider/unknown"),
    );
    assert_eq!(refused, unknown);
    let small = "fixture-provider/small";
    let state = f.ok("runtime.session.set_model", model(small));
    assert_eq!(state["model_id"], small);
    assert_eq!(state["capabilities"]["efforts"], json!(["off"]));
    std::fs::write(f.file("go.txt"), "").unwrap();
    f.wait(&run, "completed");
    let config = f.ok("agent.configuration.get", json!({"session_id": session}));
    assert_eq!(config["model_id"], small);
    let state = f.ok("runtime.session.set_model", model(RUNTIME_DEFAULT_MODEL));
    assert_eq!(state["model_id"], RUNTIME_DEFAULT_MODEL);
    assert_eq!(state["capabilities"]["efforts"], json!([]));
}

#[test]
fn a_refusal_says_why() {
    let f = fixture();
    let native = f.ok(
        "conversation.create",
        json!({"provider_id": "fixture", "model_id": "small"}),
    );
    let id = native["id"].as_str().unwrap();
    assert_eq!(f.state(id)["runtime_id"], Value::Null);
    let unsupported = (Some(ErrorCode::Unavailable), "unsupported".to_owned());
    for method in ["send", "steer", "queue"] {
        let method = format!("runtime.session.{method}");
        assert_eq!(f.refused(&method, message(id, "text")), unsupported);
    }
    let session = f.conversation("full_access");
    let answer = json!({
        "session_id": session,
        "request_id": "gone",
        "reply": {"type": "answers", "answers": [{"id": "q", "selected": ["a"]}]},
    });
    assert_eq!(
        f.refused("runtime.session.answer", answer),
        (Some(ErrorCode::Conflict), "question_closed".into())
    );
    let (code, _) = f.refused("runtime.session.get", json!({"session_id": "session_none"}));
    assert_eq!(code, Some(ErrorCode::NotFound));
    f.ok("vault.lock", Value::Null);
    let (code, _) = f.refused("runtime.session.get", json!({"session_id": session}));
    assert_eq!(code, Some(ErrorCode::VaultLocked));
}
