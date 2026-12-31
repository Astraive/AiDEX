//! A process of OMP that stays open: what it is told while it works, how it is
//! stopped, and what it may do only after a person allowed it.
use crate::{Fixture, details::next, drive::files, peer};
use aidex_core::CancelToken;
use aidex_native_sessions::*;
use aidex_providers::{ChatMessage, ContentPart};
use aidex_sandbox::StopReason;
use serde_json::{Value, json};
use std::{
    sync::{atomic::Ordering, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant},
};
/// A turn on a thread of its own, as the daemon runs one.
pub struct Turn {
    events: mpsc::Receiver<RuntimeEvent>,
    seen: Vec<RuntimeEvent>,
    thread: JoinHandle<Result<RuntimeResponse, RuntimeError>>,
}
pub type Ended = (Result<RuntimeResponse, RuntimeError>, Vec<RuntimeEvent>);
impl Turn {
    /// It stops at the first request for a decision.
    pub fn start(session: &SharedRuntimeSession, request: &RuntimeRequest) -> Self {
        let (sender, events) = mpsc::channel();
        let (session, request) = (session.clone(), request.clone());
        let thread = std::thread::spawn(move || {
            session.send(
                &request,
                &mut |event| {
                    let _ = sender.send(event.clone());
                    if matches!(event, RuntimeEvent::ApprovalRequest { .. }) {
                        RuntimeControl::Pause
                    } else {
                        RuntimeControl::Continue
                    }
                },
                &CancelToken::new(),
            )
        });
        Self {
            events,
            seen: vec![],
            thread,
        }
    }
    /// Wait for an event.
    pub fn until(&mut self, what: &str, is: impl Fn(&RuntimeEvent) -> bool) {
        while !self.seen.last().is_some_and(&is) {
            match self.events.recv_timeout(Duration::from_secs(60)) {
                Ok(event) => self.seen.push(event),
                Err(e) => panic!("{what}: {e}: {:?}", self.seen),
            }
        }
    }
    pub fn last(&self) -> Option<&RuntimeEvent> {
        self.seen.last()
    }
    pub fn end(mut self) -> Ended {
        let done = self.thread.join().unwrap();
        self.seen.extend(self.events.try_iter());
        (done, self.seen)
    }
}
pub fn started(event: &RuntimeEvent) -> bool {
    matches!(
        event,
        RuntimeEvent::ToolProgress {
            status: RuntimeToolStatus::Started,
            ..
        }
    )
}
/// The reply as the user reads it: each message with the text after it.
pub fn talk(events: &[RuntimeEvent]) -> Vec<String> {
    let mut talk = vec![String::new()];
    for event in events {
        match event {
            RuntimeEvent::TextDelta { text } => talk.last_mut().unwrap().push_str(text),
            RuntimeEvent::UserMessage { text } => talk.push(format!("[{text}]")),
            _ => {}
        }
    }
    talk
}
/// The request for a decision that ended a turn.
pub fn asked(events: &[RuntimeEvent]) -> (&str, &str, &Value, &Value) {
    match events.last().unwrap() {
        RuntimeEvent::ApprovalRequest {
            request_id,
            tool_name,
            arguments,
            runtime_ref,
            ..
        } => (request_id, tool_name, arguments, runtime_ref),
        event => panic!("{event:?}"),
    }
}
impl Fixture {
    pub fn session(&self, request: &RuntimeRequest) -> SharedRuntimeSession {
        let runtime = self.manager.executors().unwrap().remove(0);
        assert!(runtime.capabilities().live_session);
        runtime.open_session(request).unwrap()
    }
    pub fn supervised(&self, message: &str) -> RuntimeRequest {
        let mut request = self.request(message);
        request.permission_mode = PermissionMode::Supervised;
        request
    }
}
/// The request that continues the turn with a decision.
pub fn decided(request: &RuntimeRequest, ended: &Ended, approved: bool) -> RuntimeRequest {
    let (request_id, tool, arguments, reference) = asked(&ended.1);
    let fingerprint = digest(
        json!({
            "runtime": "omp",
            "session": request.session_id,
            "run": request.run_id,
            "workspace": request.workspace,
            "permission": request.permission_mode,
            "request": request_id,
            "tool": tool,
            "arguments": arguments,
            "reference": reference,
        })
        .to_string()
        .as_bytes(),
    );
    let mut next = request.clone();
    next.operation = RuntimeOperation::Approval;
    next.runtime_ref
        .clone_from(&ended.0.as_ref().unwrap().runtime_ref);
    next.approvals = vec![RuntimeApprovalDecision {
        request_id: request_id.into(),
        approved,
        fingerprint,
        runtime_ref: reference.clone(),
    }];
    next
}
/// A tool the agent may use only after a decision.
fn waits(tool: &'static str) -> impl Fn(&RuntimeEvent) -> bool {
    move |event| {
        matches!(event, RuntimeEvent::ToolProgress { tool_name, status: RuntimeToolStatus::Started, .. }
            if tool_name == tool)
    }
}
pub fn wait_until(what: &str, is: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    while !is() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// The conversation's latest reference, as the harness saves it.
fn reference(ended: &Ended) -> Value {
    match &ended.0 {
        Ok(response) => response.runtime_ref.clone().unwrap(),
        // An interrupted turn has only the one it began with.
        Err(_) => started_with(&ended.1),
    }
}
fn started_with(events: &[RuntimeEvent]) -> Value {
    let started = events.iter().find_map(|event| match event {
        RuntimeEvent::SessionStarted { runtime_ref } => Some(runtime_ref.clone()),
        _ => None,
    });
    started.unwrap()
}
/// What the harness sends after a turn that did not complete.
fn after(
    omp: &Fixture,
    run: &str,
    said: [&str; 2],
    message: &str,
    ended: &Ended,
) -> RuntimeRequest {
    let mut next = omp.next(run, message, &reference(ended));
    next.messages = vec![
        ChatMessage::user(said[0]),
        ChatMessage::assistant(said[1]),
        ChatMessage::user(message),
    ];
    next
}
impl Fixture {
    /// A turn from start to end in an open session.
    fn live(&self, request: &RuntimeRequest) -> Ended {
        Turn::start(&self.session(request), request).end()
    }
    fn process(&self) -> Value {
        self.launched()["pid"].clone()
    }
    fn prompts(&self) -> Vec<String> {
        let received = self.received().into_iter();
        received
            .filter(|line| line["type"] == "prompt")
            .map(|line| {
                let message = line["message"].as_str().unwrap();
                // A conversation that starts names who said what.
                message.trim_start().trim_start_matches("user: ").to_owned()
            })
            .collect()
    }
    /// Nothing OMP started runs any more.
    fn nothing_runs(&self) {
        assert_eq!(self.manager.resting_sessions(), 0);
        wait_until("a process is left", || {
            self.manager.process_registry().is_empty()
        });
    }
    fn written(&self, name: &str) -> usize {
        std::fs::read_to_string(self.workspace.join(name)).map_or(0, |text| text.len())
    }
}
#[test]
fn a_process_stays_open_for_the_next_turn() {
    let omp = peer("live");
    let first = omp.live(&omp.request("hello"));
    assert_eq!(talk(&first.1), ["did hello"]);
    assert_eq!(omp.manager.resting_sessions(), 1);
    let process = omp.process();
    let next = omp.next("run-2", "again", &reference(&first));
    let second = omp.live(&next);
    assert_eq!(
        second.0.as_ref().unwrap().message.as_ref().unwrap().content,
        "did again"
    );
    assert_eq!(started_with(&second.1)["run_id"], "run-2");
    assert_eq!(omp.process(), process);
    assert_eq!(omp.prompts(), ["hello", "again"]);
    // The reference of the first turn leads back to where it ended, which this
    // process is past.
    omp.live(&omp.next("run-3", "late", &reference(&first)))
        .0
        .unwrap();
    assert_ne!(omp.process(), process);
    let entries = omp.launched()["entries"].as_array().unwrap().len();
    assert_eq!(entries, 2);
}
#[test]
fn a_process_that_rests_too_long_ends() {
    let omp = peer("live").idle_after(Duration::from_secs(2));
    let first = omp.live(&omp.request("hello"));
    let process = omp.process();
    wait_until("the process rests on", || {
        omp.manager.resting_sessions() == 0
    });
    omp.nothing_runs();
    // The conversation goes on in another one.
    let second = omp.live(&omp.next("run-2", "again", &reference(&first)));
    second.0.unwrap();
    assert_ne!(omp.process(), process);
}
/// Going offline, a vault lock and an emergency stop close the gate or end every
/// process, and removing the drive ends the daemon.
#[test]
fn a_process_that_rests_ends_with_everything_else() {
    for how in ["gate", "emergency stop", "release", "settings"] {
        let omp = peer("live");
        omp.live(&omp.request("hello")).0.unwrap();
        assert_eq!(omp.manager.resting_sessions(), 1, "{how}");
        match how {
            "gate" => omp.open.store(false, Ordering::SeqCst),
            "emergency stop" => {
                let processes = omp.manager.process_registry();
                let report = processes.terminate_all(StopReason::EmergencyStop);
                assert_eq!(report.terminated.len(), 1, "{report:?}");
            }
            "release" => {
                omp.manager.release_paused();
            }
            _ => {
                let config = omp.manager.get("omp").unwrap();
                omp.manager.save(config).unwrap();
            }
        }
        wait_until(how, || omp.manager.resting_sessions() == 0);
        omp.nothing_runs();
    }
}
#[test]
fn no_more_than_three_processes_stay_open() {
    let omp = peer("live");
    let mut references = vec![];
    for name in ["one", "two", "three", "four"] {
        let mut request = omp.request("hello");
        request.session_id = name.into();
        request.run_id = format!("run-{name}");
        references.push(reference(&omp.live(&request)));
    }
    assert_eq!(omp.manager.resting_sessions(), 3);
    wait_until("four processes", || {
        omp.manager.process_registry().len() == 3
    });
    // The one that rested longest made room.
    for (name, at, kept) in [("four", 3, true), ("two", 1, true), ("one", 0, false)] {
        let mut request = omp.next(&format!("next-{name}"), "again", &references[at]);
        request.session_id = name.into();
        let last = omp.process();
        omp.live(&request).0.unwrap();
        assert_eq!(omp.process() == last, kept, "{name}");
    }
    assert_eq!(omp.manager.resting_sessions(), 3);
}
#[test]
fn a_process_goes_on_only_with_what_it_was_started_with() {
    let omp = peer("live");
    let first = omp.live(&omp.request("hello"));
    let process = omp.process();
    let mut next = omp.next("run-2", "again", &reference(&first));
    next.permission_mode = PermissionMode::Supervised;
    let second = omp.live(&next);
    second.0.as_ref().unwrap();
    assert_ne!(omp.process(), process);
    let args = omp.launched()["args"].to_string();
    assert!(args.contains("always-ask"), "{args}");
    assert_eq!(omp.manager.resting_sessions(), 1);

    // The project has settings for Bun by now, which JavaScript cells use.
    assert_eq!(omp.launched()["settings"]["eval"], Value::Null);
    std::fs::write(omp.workspace.join("bunfig.toml"), "").unwrap();
    let process = omp.process();
    let mut next = omp.next("run-3", "again", &reference(&second));
    next.permission_mode = PermissionMode::Supervised;
    omp.live(&next).0.unwrap();
    assert_ne!(omp.process(), process);
    assert_eq!(omp.launched()["settings"]["eval"], json!({"js": false}));
}
#[test]
fn messages_reach_a_running_turn_in_their_order() {
    let omp = peer("live");
    let request = omp.request("work");
    let session = omp.session(&request);
    assert!(session.capabilities().steer && session.capabilities().queue);
    let no_turn = session.steer("early").unwrap_err();
    assert_eq!(no_turn.code, "no_running_turn");
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    session.queue("later 1").unwrap();
    session.steer("now 1").unwrap();
    session.queue("later 2").unwrap();
    session.steer("now 2").unwrap();
    // OMP says no to some of them.
    let refused = session.queue("/command").unwrap_err();
    assert_eq!(refused.code, "runtime_failed");
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let (done, events) = turn.end();
    assert_eq!(
        talk(&events),
        [
            "did work",
            "[now 1]did now",
            "[now 2]did now",
            "[later 1]did later",
            "[later 2]did later",
        ]
    );
    // The reply is what followed the last message.
    assert_eq!(done.unwrap().message.unwrap().content, "did later");
    let queues = events.iter().filter_map(|event| match event {
        RuntimeEvent::Queue { steering, queued } => Some((steering.len(), queued.len())),
        _ => None,
    });
    assert_eq!(
        queues.collect::<Vec<_>>(),
        [
            (0, 1),
            (1, 1),
            (1, 2),
            (2, 2),
            (1, 2),
            (0, 2),
            (0, 1),
            (0, 0)
        ]
    );
    assert_eq!(
        session.queue("too late").unwrap_err().code,
        "no_running_turn"
    );
}
/// OMP's own outcome of a turn is about the message that began it.
#[test]
fn a_message_given_to_a_turn_that_gets_no_reply_fails_it() {
    for (message, reply) in [("fails", None), ("recovers", Some("did recovers"))] {
        let omp = peer("live");
        let request = omp.request("work");
        let session = omp.session(&request);
        let mut turn = Turn::start(&session, &request);
        turn.until("the command", started);
        session.steer(message).unwrap();
        std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
        let (done, events) = turn.end();
        match (done, reply) {
            (Ok(done), Some(reply)) => assert_eq!(done.message.unwrap().content, reply),
            (Err(e), None) => {
                assert_eq!(e.code, "runtime_failed");
                assert!(e.message.contains("529"), "{e}");
            }
            (done, _) => panic!("{message}: {done:?}"),
        }
        assert_eq!(
            talk(&events)[1],
            format!("[{message}]{}", reply.unwrap_or(""))
        );
        assert!(!format!("{events:?}").contains("private"), "{events:?}");
    }
}
/// It is not known then whether the agent gets it, and here it does.
#[test]
fn a_message_omp_does_not_answer_for_is_neither_taken_nor_refused() {
    let omp = peer("live-slow");
    let request = omp.request("work");
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    let unknown = session.steer("now").unwrap_err();
    assert_eq!(unknown.code, RuntimeError::DELIVERY_UNKNOWN);
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let (done, events) = turn.end();
    done.unwrap();
    assert_eq!(talk(&events), ["did work", "[now]did now"]);
}
/// OMP can take a message after it was asked whether the turn is over, and say
/// so after it answered that.
#[test]
fn a_message_given_as_the_turn_ends_still_belongs_to_it() {
    let omp = peer("live-late");
    let request = omp.request("hello");
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the reply", |event| {
        matches!(event, RuntimeEvent::TextDelta { .. })
    });
    session.steer("write late.txt").unwrap();
    let (done, events) = turn.end();
    assert_eq!(done.unwrap().message.unwrap().content, "did write");
    assert_eq!(talk(&events), ["did hello", "[write late.txt]did write"]);
    assert_eq!(omp.written("late.txt"), 1);
    assert_eq!(omp.manager.resting_sessions(), 1);
}
#[test]
fn an_interrupted_turn_ends_at_once_and_its_process_goes_on() {
    let omp = peer("live");
    let request = omp.request("work");
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    wait_until("the command", || omp.beats() > 0);
    session.queue("later").unwrap();
    session.steer("now").unwrap();
    let asked = Instant::now();
    assert_eq!(session.interrupt().unwrap(), ["now", "later"]);
    assert!(asked.elapsed() < Duration::from_secs(2));
    omp.command_ended("interrupted");
    let ended = turn.end();
    assert_eq!(ended.0.as_ref().unwrap_err().code, "cancelled");
    // What the turn did not take up is no part of the conversation.
    assert_eq!(talk(&ended.1), [""]);
    assert_eq!(session.interrupt().unwrap_err().code, "no_running_turn");
    let process = omp.process();
    let next = after(&omp, "run-2", ["work", ""], "go on", &ended);
    Turn::start(&session, &next).end().0.unwrap();
    assert_eq!(omp.process(), process);
    assert_eq!(omp.prompts(), ["work", "go on"]);
}
#[test]
fn a_turn_that_does_not_stop_is_stopped_with_its_process() {
    let omp = peer("live-stubborn");
    let request = omp.request("work");
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    wait_until("the command", || omp.beats() > 0);
    session.queue("later").unwrap();
    let asked = Instant::now();
    assert_eq!(session.interrupt().unwrap(), ["later"]);
    let took = asked.elapsed();
    // About two seconds, and longer where ending a process is slow. Without a
    // limit of its own the interrupt would wait for ever.
    assert!(took < Duration::from_secs(20), "{took:?}");
    let ended = turn.end();
    assert_eq!(ended.0.as_ref().unwrap_err().code, "cancelled");
    omp.command_ended("stopped");
    omp.nothing_runs();
    // The next turn tells a new process what the stopped one was about.
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let next = after(&omp, "run-2", ["work", ""], "go on", &ended);
    Turn::start(&session, &next).end().0.unwrap();
    let prompts = omp.prompts();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1].contains("go on"), "{prompts:?}");
}
#[test]
fn a_model_and_an_effort_are_used_from_then_on() {
    let omp = peer("live");
    let request = omp.request("work");
    let session = omp.session(&request);
    assert_eq!(session.effort(), None);
    session.set_effort("high").unwrap();
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    assert_eq!(session.capabilities().efforts, ["off", "low", "high"]);
    assert_eq!(session.effort().as_deref(), Some("high"));
    assert_eq!(
        session.set_effort("ultra").unwrap_err().code,
        "effort_unsupported"
    );
    session.set_effort("low").unwrap();
    assert_eq!(session.effort().as_deref(), Some("low"));
    let unknown = session.set_model("fixture-provider/unknown").unwrap_err();
    assert_eq!(unknown.code, "model_invalid");
    session.set_model("fixture-provider/small").unwrap();
    assert_eq!(session.capabilities().efforts, ["off"]);
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    turn.end().0.unwrap();
    let sent: Vec<_> = omp
        .received()
        .into_iter()
        .filter_map(|line| match line["type"].as_str()? {
            "set_model" => Some(line["modelId"].as_str()?.to_owned()),
            "set_thinking_level" => Some(line["level"].as_str()?.to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(sent, ["high", "low", "unknown", "small"]);
    // Between two turns nothing is known of another model's efforts.
    session.set_model("fixture-provider/fixture").unwrap();
    session.set_effort("high").unwrap();
    assert_eq!(session.effort().as_deref(), Some("high"));
}
/// `request` with images of these sizes in its message.
fn with_images(mut request: RuntimeRequest, sizes: &[usize]) -> RuntimeRequest {
    let part = |size: &usize| ContentPart::image("image/png", vec![7; *size]);
    request.messages.last_mut().unwrap().parts = sizes.iter().map(part).collect();
    request
}
#[test]
fn images_reach_a_model_that_reads_them() {
    let omp = peer("live");
    // Far more than the other messages to OMP may have.
    let request = with_images(omp.request("images"), &[3_000_000, 12]);
    let session = omp.session(&request);
    assert!(session.capabilities().images);
    let first = Turn::start(&session, &request).end();
    assert_eq!(talk(&first.1), ["2 images, [3000000, 12] bytes"]);
    // A model that does not read them would get the message without a word
    // about them, so the turn does not begin.
    let mut request = with_images(next(&omp, "run-2", "images", &first), &[5]);
    request.model = Some("fixture-provider/small".into());
    let refused = Turn::start(&session, &request).end();
    let error = refused.0.unwrap_err();
    assert_eq!(error.code, RuntimeError::IMAGES_UNSUPPORTED, "{error}");
    assert!(refused.1.is_empty(), "{:?}", refused.1);
    // Those of an earlier message are left out, and the person learns it.
    let mut request = next(&omp, "run-3", "images", &first);
    request.messages = vec![ChatMessage::user("look"), ChatMessage::user("images")];
    request.messages[0].parts = vec![ContentPart::image("image/png", vec![7])];
    request.model = Some("fixture-provider/small".into());
    let ended = Turn::start(&session, &request).end();
    ended.0.as_ref().unwrap();
    let told = |event: &RuntimeEvent| matches!(event, RuntimeEvent::Notice { message, .. } if message.contains("cannot read images"));
    assert!(ended.1.iter().any(told), "{:?}", ended.1);
    assert!(!session.capabilities().images);
    // With another model it is not known again.
    session.set_model("fixture-provider/fixture").unwrap();
    assert!(session.capabilities().images);
}
#[test]
fn a_copy_of_a_conversation_goes_on_by_itself() {
    let omp = peer("live");
    let runtime = omp.manager.executors().unwrap().remove(0);
    assert!(runtime.capabilities().fork);
    let request = omp.request("first");
    let session = omp.session(&request);
    let first = Turn::start(&session, &request).end();
    let reference = first.0.as_ref().unwrap().runtime_ref.clone().unwrap();
    let sessions = omp.root.path().join("drive/private/runtimes");
    let conversations = || {
        let mut found = files(&sessions);
        found.retain(|file| file.ends_with("aidex.jsonl"));
        found.sort();
        found
    };
    let saved = conversations();
    assert_eq!(saved.len(), 1);
    // OMP keeps long outputs beside the conversation.
    std::fs::create_dir(saved[0].with_extension("")).unwrap();
    std::fs::write(saved[0].with_file_name("aidex/1.bash.log"), "long").unwrap();

    // A turn that runs still changes the conversation.
    let request = next(&omp, "run-2", "work", &first);
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    let refused = runtime.fork(&reference, "copy").unwrap_err();
    assert_eq!(refused.code, "runtime_busy");
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let second = turn.end();
    let latest = second.0.as_ref().unwrap().runtime_ref.clone().unwrap();
    assert_eq!(omp.manager.resting_sessions(), 1);

    let copy = runtime.fork(&latest, "copy").unwrap();
    // Its process would write to the conversation.
    assert_eq!(omp.manager.resting_sessions(), 0);
    assert!(is_resumable_reference(&copy));
    assert_ne!(copy["native_session_id"], latest["native_session_id"]);
    let both = conversations();
    assert_eq!(both.len(), 2);
    let copied = both.iter().find(|file| **file != saved[0]).unwrap();
    let output = std::fs::read(copied.with_file_name("aidex/1.bash.log"));
    assert_eq!(output.unwrap(), b"long");

    let mut request = omp.next("run-3", "third", &copy);
    request.session_id = "copy".into();
    let other = runtime.open_session(&request).unwrap();
    let before = std::fs::read(&saved[0]).unwrap();
    let done = Turn::start(&other, &request).end().0.unwrap();
    assert_eq!(done.message.unwrap().content, "did third");
    let text = std::fs::read_to_string(copied).unwrap();
    for message in ["first", "work", "third"] {
        assert!(text.contains(message), "{message}: {text}");
    }
    // The first conversation has nothing of it, and goes on.
    assert_eq!(std::fs::read(&saved[0]).unwrap(), before);
    let request = next(&omp, "run-4", "fourth", &second);
    Turn::start(&session, &request).end().0.unwrap();
    // Without the copy it still has its own.
    assert!(omp.manager.forget_snapshot(&copy));
    assert_eq!(conversations(), saved);

    // What the reference names has to be there.
    let refused = |reference: &Value| runtime.fork(reference, "new").unwrap_err().code;
    assert_eq!(refused(&copy), "resume_unavailable");
    let mut foreign = latest.clone();
    foreign["session_id"] = json!("another");
    assert_eq!(refused(&foreign), "resume_unavailable");
    let mut other = latest.clone();
    other["snapshot_digest"] = json!("0".repeat(64));
    assert_eq!(refused(&other), "resume_unavailable");
    assert_eq!(conversations(), saved);
}
#[test]
fn an_effort_the_model_does_not_have_is_not_dropped_silently() {
    let omp = peer("live");
    let request = omp.request("hello");
    let session = omp.session(&request);
    // Nothing is known of its efforts before the first turn.
    session.set_effort("ultra").unwrap();
    let first = Turn::start(&session, &request).end();
    let told = |events: &[RuntimeEvent]| {
        let notices = events.iter().filter_map(|event| match event {
            RuntimeEvent::Notice { message, .. } => Some(message.clone()),
            _ => None,
        });
        notices.collect::<Vec<_>>()
    };
    assert_eq!(
        told(&first.1),
        [r#"The selected model has no thinking level "ultra", so it uses its own."#]
    );
    assert_eq!(session.effort().as_deref(), Some("low"));
    let next = omp.next("run-2", "again", &reference(&first));
    let second = Turn::start(&session, &next).end();
    second.0.unwrap();
    assert!(told(&second.1).is_empty());
}
#[test]
fn a_conversation_goes_back_to_the_model_omp_chooses() {
    let omp = peer("live");
    let mut request = omp.request("hello");
    request.model = Some("fixture-provider/small".into());
    let session = omp.session(&request);
    let first = Turn::start(&session, &request).end();
    assert_eq!(session.capabilities().efforts, ["off"]);
    session.set_model(RUNTIME_DEFAULT_MODEL).unwrap();
    assert!(session.capabilities().efforts.is_empty());
    std::fs::remove_file(omp.workspace.join("omp-received.jsonl")).unwrap();
    let mut turn = Turn::start(&session, &omp.next("run-2", "work", &reference(&first)));
    turn.until("the command", started);
    assert_eq!(session.capabilities().efforts, ["off", "low", "high"]);
    // The running turn has a model, and OMP has no command to undo that.
    let refused = session.set_model(RUNTIME_DEFAULT_MODEL).unwrap_err();
    assert_eq!(refused.code, "model_invalid");
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    turn.end().0.unwrap();
    let received = omp.received();
    assert!(received.iter().all(|line| line["type"] != "set_model"));
}
#[test]
fn a_tool_runs_only_after_it_was_allowed() {
    let omp = peer("live");
    let request = omp.supervised("write note.txt");
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the tool", waits("write"));
    let ended = turn.end();
    assert_eq!(
        ended.0.as_ref().unwrap().status,
        RuntimeStatus::WaitingApproval
    );
    let (_, tool, arguments, _) = asked(&ended.1);
    assert_eq!(tool, "write");
    assert_eq!(
        *arguments,
        json!({
            "request": "Allow tool: write\nPath: note.txt\nContent:\nx",
            "tool_call_id": "call-1",
            "arguments": {"path": "note.txt", "content": "x"},
        })
    );
    assert_eq!(omp.written("note.txt"), 0);
    let denied = Turn::start(&session, &decided(&request, &ended, false)).end();
    assert_eq!(omp.written("note.txt"), 0);
    assert!(denied.1.iter().any(|event| matches!(
        event,
        RuntimeEvent::ToolProgress {
            status: RuntimeToolStatus::Failed,
            ..
        }
    )));
    // The process goes on with the next turn, and another decision.
    let mut next = omp.next("run-2", "write note.txt", &reference(&denied));
    next.permission_mode = PermissionMode::Supervised;
    let ended = Turn::start(&session, &next).end();
    let approval = decided(&next, &ended, true);
    Turn::start(&session, &approval).end().0.unwrap();
    assert_eq!(omp.written("note.txt"), 1);
    let again = Turn::start(&session, &approval).end();
    assert_eq!(again.0.unwrap_err().code, "approval_expired");
    assert_eq!(omp.written("note.txt"), 1);
}
#[test]
fn messages_wait_while_a_turn_waits_for_a_decision() {
    let omp = peer("live");
    let request = omp.supervised("write note.txt");
    let session = omp.session(&request);
    let ended = Turn::start(&session, &request).end();
    let asked = Instant::now();
    session.queue("later").unwrap();
    session.steer("now").unwrap();
    assert!(asked.elapsed() < Duration::from_secs(5));
    let done = Turn::start(&session, &decided(&request, &ended, true)).end();
    done.0.unwrap();
    assert_eq!(
        talk(&done.1),
        ["did write", "[now]did now", "[later]did later"]
    );

    // OMP says no to one of them only once it can.
    let mut request = omp.supervised("write other.txt");
    request.session_id = "session-1".into();
    request.run_id = "run-2".into();
    let session = omp.session(&request);
    let ended = Turn::start(&session, &request).end();
    session.queue("/command").unwrap();
    session.queue("later").unwrap();
    session.set_model("fixture-provider/unknown").unwrap();
    let (done, events) = Turn::start(&session, &decided(&request, &ended, true)).end();
    done.unwrap();
    assert_eq!(talk(&events), ["did write", "[later]did later"]);
    let told: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(at, event)| match event {
            RuntimeEvent::Notice { message, .. } => Some((message.as_str(), &events[at + 1])),
            _ => None,
        })
        .collect();
    let refused = |event: &&RuntimeEvent| matches!(event, RuntimeEvent::ModelRefused { .. });
    assert!(
        matches!(
            events.iter().find(refused),
            Some(RuntimeEvent::ModelRefused { model, using: None })
                if model == "fixture-provider/unknown"
        ),
        "{events:?}"
    );
    let [(command, now), (model, _)] = told[..] else {
        panic!("{events:?}");
    };
    assert_eq!(command, "OMP did not take this message: /command");
    // Nobody lists it any more.
    assert!(
        matches!(now, RuntimeEvent::Queue { steering, queued } if steering.is_empty() && queued.is_empty()),
        "{now:?}"
    );
    assert_eq!(model, "OMP cannot use the model fixture-provider/unknown.");

    let mut request = omp.supervised("write note.txt");
    request.session_id = "session-2".into();
    request.run_id = "run-3".into();
    let session = omp.session(&request);
    let ended = Turn::start(&session, &request).end();
    session.steer("now").unwrap();
    assert_eq!(session.interrupt().unwrap(), ["now"]);
    let late = Turn::start(&session, &decided(&request, &ended, true)).end();
    assert_eq!(late.0.unwrap_err().code, "approval_expired");
    assert_eq!(omp.written("note.txt"), 1);
    omp.manager.release_paused();
    omp.nothing_runs();
}
#[test]
fn accepted_edits_stay_in_the_project() {
    let omp = peer("live");
    let edits = |message: &str, run: &str| {
        let mut request = omp.request(message);
        request.session_id = run.into();
        request.run_id = run.into();
        request.permission_mode = PermissionMode::AutoAcceptEdits;
        request
    };
    omp.live(&edits("write note.txt", "run-1")).0.unwrap();
    assert_eq!(omp.written("note.txt"), 1);
    let outside = omp.root.path().join("outside.txt");
    let outside = outside.to_str().unwrap();
    // The settings of tools and what git runs decide more than a file does.
    for path in [outside, "../outside.txt", ".git/config", ".omp/config.yml"] {
        let request = edits(&format!("write {path}"), "run-2");
        let ended = omp.live(&request);
        assert_eq!(asked(&ended.1).2["arguments"]["path"], path);
        omp.manager.release_paused();
    }
    // Which of two calls the request is about cannot be told, so it is shown as
    // OMP puts it and never answered for the person.
    let request = edits("twice one.txt two.txt", "run-3");
    let ended = omp.live(&request);
    assert_eq!(
        *asked(&ended.1).2,
        json!({"request": "Allow tool: write\nPath: one.txt\nContent:\nx"})
    );
    assert_eq!(omp.written("one.txt"), 0);
}
#[test]
fn a_conversation_that_cannot_go_on_is_an_error_and_no_empty_one() {
    let omp = peer("live");
    let first = reference(&omp.live(&omp.request("hello")));
    omp.manager.release_paused();
    // OMP opens it, but without what was said in it.
    let mut config = omp.manager.get("omp").unwrap();
    *config.argv.last_mut().unwrap() = "forgets".into();
    omp.manager.save(config).unwrap();
    let before = omp.prompts().len();
    let ended = omp.live(&omp.next("run-2", "again", &first));
    assert_eq!(ended.0.unwrap_err().code, "resume_unavailable");
    assert!(ended.1.is_empty(), "{:?}", ended.1);
    // Its file is gone.
    let mut config = omp.manager.get("omp").unwrap();
    *config.argv.last_mut().unwrap() = "live".into();
    omp.manager.save(config).unwrap();
    for file in omp.conversations() {
        std::fs::remove_file(file).unwrap();
    }
    let ended = omp.live(&omp.next("run-3", "again", &first));
    assert_eq!(ended.0.unwrap_err().code, "resume_unavailable");
    assert!(ended.1.is_empty(), "{:?}", ended.1);
    assert_eq!(omp.prompts().len(), before);
    omp.nothing_runs();
}
