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
    /// What was said, and which tools were called in between.
    fn messages(&self, session: &str) -> Vec<String> {
        let view = self.ok("conversation.get", json!({"id": session}));
        let messages = view["messages"].as_array().unwrap().iter();
        messages
            .map(|m| match m["tool_calls"][0]["name"].as_str() {
                Some(tool) => format!("calls {tool}"),
                None if m["role"] == "tool" => "its result".into(),
                None => m["content"].as_str().unwrap().to_owned(),
            })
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
        [
            "work",
            "calls bash",
            "its result",
            "did work",
            "now",
            "did now",
            "later",
            "did later"
        ]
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
    let compact = json!({"session_id": session, "command_id": "shorter"});
    assert_eq!(f.refused("runtime.session.compact", compact), stopped);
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
fn a_question_waits_for_the_person_and_takes_their_answer() {
    let f = fixture();
    let session = f.conversation("full_access");
    let asked = |run: &str| {
        let mut state = Value::Null;
        until("a question is open", || {
            state = f.state(&session);
            state["questions"] != json!([])
        });
        assert_eq!(state["run"]["id"], *run);
        assert_eq!(state["capabilities"]["questions"], true);
        state["questions"][0].clone()
    };
    let answer = |question: &Value, reply: Value| json!({"session_id": session, "request_id": question["request_id"], "reply": reply});
    let run = f.send(&session, "ask");
    let question = asked(&run);
    assert_eq!(question["questions"][0]["text"], "Which colors?");
    assert_eq!(question["questions"][0]["multiple"], true);
    let given = |first: &str| {
        json!({"type": "answers", "answers": [
            {"id": "1", "selected": [first]},
            {"id": "2", "text": "Medium"},
        ]})
    };
    let (code, reason) = f.refused("runtime.session.answer", answer(&question, given("Green")));
    assert_eq!(
        (code, &*reason),
        (Some(ErrorCode::InvalidArgument), "invalid_request")
    );
    f.ok("runtime.session.answer", answer(&question, given("Blue")));
    f.wait(&run, "completed");
    let said = f.messages(&session).pop().unwrap();
    assert!(said.contains("Blue") && said.contains("Medium"), "{said}");
    let again = f.refused("runtime.session.answer", answer(&question, given("Blue")));
    assert_eq!(again, (Some(ErrorCode::Conflict), "question_closed".into()));

    // Without an answer the agent does not go on, and the conversation does.
    let run = f.send(&session, "ask");
    let question = asked(&run);
    f.ok(
        "runtime.session.answer",
        answer(&question, json!({"type": "cancelled"})),
    );
    f.wait(&run, "cancelled");
    assert_eq!(f.state(&session)["questions"], json!([]));
    assert_eq!(f.resting(), 1);
    let run = f.send(&session, "hello");
    f.wait(&run, "completed");
    assert_eq!(f.resting(), 1);
}

#[test]
fn commands_are_listed_and_a_message_runs_one() {
    let f = fixture();
    let session = f.conversation("full_access");
    let list = |session: &str| {
        let listed = f.ok("runtime.session.commands", json!({"session_id": session}));
        let commands = listed["commands"].as_array().unwrap().iter();
        commands
            .map(|command| command["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(list(&session), Vec::<String>::new());
    let run = f.send(&session, "hello");
    f.wait(&run, "completed");
    assert_eq!(list(&session), ["context", "compact", "jobs", "review"]);
    // Another conversation knows OMP's own before its first turn. The others
    // can be those of one project.
    let of = f.ok("conversation.get", json!({"id": session}));
    let other = f.ok(
        "conversation.create",
        json!({
            "runtime_id": "omp",
            "workspace_id": of["workspace_id"],
            "provider_id": RUNTIME_PROVIDER_ID,
            "model_id": RUNTIME_DEFAULT_MODEL,
            "mode": "agent",
            "permission_mode": "full_access",
        }),
    );
    let other = other["id"].as_str().unwrap();
    assert_eq!(list(other), ["context", "compact", "jobs"]);
    let run = f.send(&session, "/context");
    f.wait(&run, "completed");
    let said = f.messages(&session).pop().unwrap();
    assert_eq!(said, "Context: 12%\nof 128000");
    assert_eq!(f.state(&session)["capabilities"]["compact"], true);
    std::fs::write(f.file("go.txt"), "").unwrap();
    let run = f.ok(
        "runtime.session.compact",
        json!({"session_id": session, "instructions": "the plan", "command_id": "shorter"}),
    );
    f.wait(run["id"].as_str().unwrap(), "completed");
    let messages = f.messages(&session);
    assert_eq!(messages[messages.len() - 2], "/compact the plan");
}

#[test]
fn a_fork_goes_on_with_what_the_runtime_knows() {
    let f = fixture();
    let session = f.conversation("full_access");
    f.wait(&f.send(&session, "first"), "completed");
    assert_eq!(f.state(&session)["capabilities"]["fork"], true);
    let store = f.services.native().store();
    let configuration = store.get(&session).unwrap().configuration;
    let request =
        json!({"source_id": session, "configuration": configuration, "command_id": "copy"});
    let fork = f.ok("conversation.fork", request.clone());
    assert_eq!(fork["runtime_ref_omitted"], true);
    let fork = fork["id"].as_str().unwrap();
    // Asked again, it is the same one with the same copy.
    let copied = store.get(fork).unwrap().runtime_ref;
    assert_eq!(f.ok("conversation.fork", request)["id"], *fork);
    assert_eq!(store.get(fork).unwrap().runtime_ref, copied);

    let received = || std::fs::read_to_string(f.file("omp-received.jsonl")).unwrap();
    f.wait(&f.send(fork, "second"), "completed");
    // It gets no text of what it has already.
    assert!(!received().contains("user: second"));
    assert_eq!(
        f.messages(fork),
        ["first", "did first", "second", "did second"]
    );
    assert_eq!(f.messages(&session), ["first", "did first"]);
    f.wait(&f.send(&session, "elsewhere"), "completed");
    // Deleting one leaves the other.
    f.ok("conversation.delete", json!({"id": session}));
    f.wait(&f.send(fork, "third"), "completed");
    assert!(!received().contains("user: third"));
}

#[test]
fn a_client_sees_what_the_agent_does_and_the_run_keeps_its_tools() {
    let f = fixture();
    let session = f.conversation("full_access");
    let events = f.services.events();
    let after = events.latest_cursor().unwrap();
    let mut shown = events
        .subscribe(Default::default(), after)
        .unwrap()
        .with_live_details(|| true);
    let run = f.send(&session, "rich");
    f.wait(&run, "completed");
    let mut kinds = std::collections::BTreeSet::new();
    while let Some(item) = shown.next_timeout(Duration::from_millis(200)).unwrap() {
        if let Some(envelope) = item.event {
            let event = serde_json::to_value(&envelope.event).unwrap();
            kinds.insert(event["type"].as_str().unwrap().to_owned());
        }
    }
    for kind in [
        "agent.thinking_delta",
        "agent.usage",
        "agent.todos",
        "agent.subagent",
        "agent.notice",
        "tool.requested",
        "tool.detail",
        "tool.completed",
        "tool.failed",
    ] {
        assert!(kinds.contains(kind), "{kind}: {kinds:?}");
    }
    let view = f.ok("conversation.get", json!({"id": session}));
    let messages = view["messages"].to_string();
    for text in ["bash", "make", "exit 0", "File not found", "did rich"] {
        assert!(messages.contains(text), "{text}: {messages}");
    }
    // OMP chose this level itself.
    assert_eq!(f.state(&session)["effort"], "high");
    let run = f.send(&session, "strange");
    f.wait(&run, "completed");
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
    let refused = f.refused("runtime.session.commands", json!({"session_id": id}));
    assert_eq!(refused, unsupported);
    let session = f.conversation("full_access");
    // An OMP that has not run yet has not said that it can.
    for id in [id, &session] {
        let compact = json!({"session_id": id, "command_id": "shorter"});
        assert_eq!(f.refused("runtime.session.compact", compact), unsupported);
    }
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

/// A model on this computer that has the agent do `calls`, one after the
/// other, and then answers. Every reply took 1,200 tokens.
fn model_server(calls: Vec<(&'static str, Value)>) -> u16 {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut line, mut length) = (String::new(), 0);
            while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
                let header = line.to_lowercase();
                if let Some(value) = header.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap_or_default();
            let messages = body["messages"].as_array().into_iter().flatten();
            let done = messages.filter(|message| message["role"] == "tool").count();
            let (delta, finish) = match calls.get(done) {
                Some((name, arguments)) => (
                    json!({"role": "assistant", "reasoning_content": "A plan.", "tool_calls": [{
                        "index": 0, "id": format!("call_{done}"), "type": "function",
                        "function": {"name": name, "arguments": arguments.to_string()},
                    }]}),
                    "tool_calls",
                ),
                None => (json!({"role": "assistant", "content": "All done."}), "stop"),
            };
            let chunk = json!({
                "id": "c", "object": "chat.completion.chunk", "created": 1, "model": "local-1",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
                "usage": {"prompt_tokens": 1180, "completion_tokens": 20, "total_tokens": 1200},
            });
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {chunk}\n\ndata: [DONE]\n\n"
            );
        }
    });
    port
}
/// A client of the daemon sees what a real OMP does, and reads all of it later.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, the executable of OMP 18.8.7"]
fn a_client_sees_the_work_of_a_real_omp() {
    let port = model_server(vec![
        (
            "todo",
            json!({"op": "init", "list": [{"phase": "Build", "items": ["Compile", "Test"]}], "i": "Plan"}),
        ),
        // Longer than an event or a message of the history.
        (
            "bash",
            json!({"command": "echo first; sleep 1; seq 9000; echo last", "i": "Count"}),
        ),
    ]);
    let f = start(Folders {
        drive: crate::services::testing::temp_drive(),
        workspace: tempfile::tempdir().unwrap(),
    });
    f.ok("vault.init", json!({"passphrase": PASSPHRASE}));
    let extension = f.folders.drive.path().join("model.js");
    let provider = json!({
        "baseUrl": format!("http://127.0.0.1:{port}/v1"),
        "apiKey": "none",
        "api": "openai-completions",
        "models": [{
            "id": "local-1", "name": "Local", "reasoning": false, "input": ["text"],
            "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0},
            "contextWindow": 128_000, "maxTokens": 16_384,
        }],
    });
    let extends = format!("export default pi => pi.registerProvider(\"local\", {provider});\n");
    std::fs::write(&extension, extends).unwrap();
    let omp = std::env::var("AIDEX_TEST_OMP").expect("AIDEX_TEST_OMP names OMP 18.8.7");
    f.ok(
        "runtime.add",
        json!({"id": "omp", "driver": "omp", "executable": omp, "argv": ["--extension", extension]}),
    );
    let session = f.conversation("full_access");
    let model = json!({"session_id": session, "model_id": "local/local-1"});
    f.ok("runtime.session.set_model", model);
    let events = f.services.events();
    let after = events.latest_cursor().unwrap();
    let mut shown = events
        .subscribe(Default::default(), after)
        .unwrap()
        .with_live_details(|| true);
    let run = f.send(&session, "begin");
    f.wait(&run, "completed");

    let mut seen = vec![];
    while let Some(item) = shown.next_timeout(Duration::from_millis(200)).unwrap() {
        seen.extend(item.event.map(|e| serde_json::to_value(&e.event).unwrap()));
    }
    let of = |kind: &str| -> Vec<&Value> {
        let of = seen.iter().filter(|event| event["type"] == kind);
        of.map(|event| &event["data"]).collect()
    };
    let parts = |part: &str| -> Vec<&str> {
        let parts = of("tool.detail").into_iter();
        let parts = parts.filter(|detail| detail["part"] == part);
        parts
            .map(|detail| detail["text"].as_str().unwrap())
            .collect()
    };
    assert!(parts("arguments")[1].contains("echo first"), "{seen:?}");
    assert!(parts("output")[0].starts_with("first"), "{seen:?}");
    assert_eq!(parts("result").len(), 2);
    let todos = of("agent.todos");
    assert_eq!(todos[0]["phases"][0]["items"][0]["text"], "Compile");
    assert_eq!(todos[0]["phases"][0]["items"][0]["status"], "in_progress");
    let usage = &of("agent.usage").pop().unwrap()["usage"];
    println!("{usage}");
    // What OMP asks the model on its own counts too.
    assert!(usage["output_tokens"].as_u64().unwrap() >= 60);
    assert_eq!(usage["context_tokens"], 1200);
    assert_eq!(usage["context_window"], 128_000);
    assert!(!of("agent.thinking_delta").is_empty());

    // The conversation has the calls themselves, and no text about them.
    let said = f.messages(&session);
    assert_eq!(said[..2], ["begin", "calls todo"]);
    assert!(
        !said.iter().any(|text| text.contains("Runtime tool")),
        "{said:?}"
    );
    let view = f.ok("conversation.get", json!({"id": session}));
    let mut results = view["messages"].as_array().unwrap().iter();
    let at = results
        .rposition(|message| message["role"] == "tool")
        .unwrap();
    let call = view["messages"][at]["tool_call_id"].clone();
    let output = f.ok(
        "run.tool_output",
        json!({"run_id": run, "call_id": call, "message_index": at}),
    );
    println!("{}", output.to_string().len());
    for text in ["first", "8999", "last"] {
        assert!(output["content"].as_str().unwrap().contains(text), "{text}");
    }
}
