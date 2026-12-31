//! A runtime whose session stays open: what clients do with it while a turn
//! runs, and what they can read of it.
use super::*;
use aidex_harness::{CompactError, Delivery};
use std::collections::VecDeque;
#[path = "calls.rs"]
mod calls;
#[path = "forks.rs"]
mod forks;

enum Say {
    Event(RuntimeEvent),
    /// The turn waits for a decision, about this call if it is not empty.
    Ask(&'static str),
    /// The turn ends with this reply, or with an error.
    End(Result<&'static str, &'static str>),
}
/// The open session of the fixture runtime. The test says what it reports, and
/// it notes what it is asked for.
#[derive(Default)]
struct Session {
    opened: AtomicUsize,
    running: AtomicUsize,
    say: Mutex<VecDeque<Say>>,
    asked: Mutex<Vec<String>>,
    requests: Mutex<Vec<RuntimeRequest>>,
    model: Mutex<Option<String>>,
    /// Whether it copies no conversation.
    refuses: std::sync::atomic::AtomicBool,
}
fn text(reference: &Value, key: &str) -> String {
    reference[key].as_str().unwrap().into()
}
impl Session {
    fn ask(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
    /// Have the running turn do something, and wait until it did.
    fn say(&self, what: Say) {
        self.say.lock().unwrap().push_back(what);
        until("the turn does nothing", || {
            self.say.lock().unwrap().is_empty()
        });
    }
    fn report(&self, event: RuntimeEvent) {
        self.say(Say::Event(event));
    }
    fn text(&self, text: &str) {
        self.report(RuntimeEvent::TextDelta { text: text.into() });
    }
}
fn until(what: &str, is: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while !is() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
impl LiveRuntimeSession for Session {
    fn capabilities(&self) -> RuntimeCapabilities {
        let small = self.model.lock().unwrap().as_deref() == Some("small");
        let efforts = if small {
            &["low"][..]
        } else {
            &["low", "high"]
        };
        RuntimeCapabilities {
            live_session: true,
            commands: true,
            compact: true,
            efforts: efforts.iter().map(|&effort| effort.into()).collect(),
            ..Default::default()
        }
    }
    fn send(
        &self,
        request: &RuntimeRequest,
        on: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        cancel: &CancelToken,
    ) -> Result<RuntimeResponse, RuntimeError> {
        self.requests.lock().unwrap().push(request.clone());
        let reference = if request.operation == RuntimeOperation::Approval {
            branch_reference(request)
        } else {
            session_started(request, on)
        };
        self.running.store(1, Ordering::SeqCst);
        let ended = loop {
            if cancel.is_stopped() {
                break Err(refusal("cancelled"));
            }
            let mut say = self.say.lock().unwrap();
            match say.front() {
                None => {
                    drop(say);
                    std::thread::sleep(Duration::from_millis(2));
                }
                Some(Say::Event(event)) => {
                    assert_eq!(on(event), RuntimeControl::Continue);
                    say.pop_front();
                }
                Some(&Say::Ask(call)) => {
                    say.pop_front();
                    let mut asked = json!({"path": "a.txt"});
                    if !call.is_empty() {
                        asked["tool_call_id"] = json!(call);
                    }
                    break ask(on, "ask", asked, &reference);
                }
                Some(Say::End(end)) => {
                    let ended = end.map_err(refusal);
                    say.pop_front();
                    break ended.and_then(|text| finish(reference.clone(), text));
                }
            }
        };
        self.running.store(0, Ordering::SeqCst);
        ended
    }
    fn steer(&self, text: &str) -> Result<(), RuntimeError> {
        self.ask(format!("steer {text}"));
        match text {
            "refused" => Err(refusal("runtime_failed")),
            "unanswered" => Err(refusal(RuntimeError::DELIVERY_UNKNOWN)),
            _ => Ok(()),
        }
    }
    fn queue(&self, text: &str) -> Result<(), RuntimeError> {
        self.ask(format!("queue {text}"));
        Ok(())
    }
    fn respond(&self, id: &str, reply: &RuntimeReply) -> Result<(), RuntimeError> {
        self.ask(format!("respond {id} {}", json!(reply)));
        Ok(())
    }
    fn interrupt(&self) -> Result<Vec<String>, RuntimeError> {
        self.say(Say::End(Err("cancelled")));
        until("the turn goes on", || {
            self.running.load(Ordering::SeqCst) == 0
        });
        Ok(vec!["not taken up".into()])
    }
    fn set_model(&self, model: &str) -> Result<(), RuntimeError> {
        self.ask(format!("model {model}"));
        if model == "unknown" {
            return Err(refusal("model_invalid"));
        }
        *self.model.lock().unwrap() = Some(model.into());
        Ok(())
    }
    fn set_effort(&self, effort: &str) -> Result<(), RuntimeError> {
        self.ask(format!("effort {effort}"));
        if self.capabilities().efforts.iter().any(|has| has == effort) {
            Ok(())
        } else {
            Err(refusal("effort_unsupported"))
        }
    }
    fn commands(&self) -> Result<Vec<RuntimeCommand>, RuntimeError> {
        Ok(vec![command("compact")])
    }
}
fn command(name: &str) -> RuntimeCommand {
    RuntimeCommand {
        name: name.into(),
        aliases: vec![],
        description: None,
        input_hint: None,
    }
}
struct Runtime(Arc<Session>);
impl RuntimeExecutor for Runtime {
    fn descriptor(&self) -> RuntimeDescriptor {
        RuntimeDescriptor {
            id: "fixture-runtime".into(),
            name: "Fixture".into(),
            modes: vec![Mode::Agent],
            permission_modes: vec![PermissionMode::Supervised],
            supports_resume: true,
            supports_approvals: true,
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
        panic!("the turn has to use the open session")
    }
    fn capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities {
            live_session: true,
            commands: true,
            fork: true,
            ..Default::default()
        }
    }
    fn commands(&self) -> Vec<RuntimeCommand> {
        vec![command("known")]
    }
    fn forget(&self, reference: &Value) {
        self.0
            .ask(format!("forget {}", text(reference, "session_id")));
    }
    fn fork(&self, reference: &Value, session: &str) -> Result<Value, RuntimeError> {
        self.0
            .ask(format!("fork {}", text(reference, "session_id")));
        if self.0.refuses.load(Ordering::SeqCst) {
            return Err(refusal("resume_unavailable"));
        }
        let mut copy = reference.clone();
        copy["session_id"] = json!(session);
        copy["snapshot_id"] = json!("runtime-fixture-copy.sealed");
        copy["snapshot_digest"] = json!("digest-copy");
        copy["native_session_id"] = json!("thread-copy");
        Ok(copy)
    }
    fn open_session(&self, _: &RuntimeRequest) -> Result<SharedRuntimeSession, RuntimeError> {
        self.0.opened.fetch_add(1, Ordering::SeqCst);
        Ok(self.0.clone())
    }
}
struct Conversation {
    _drive: tempfile::TempDir,
    _workspace: tempfile::TempDir,
    engine: Arc<NativeEngine>,
    id: String,
    session: Arc<Session>,
    events: Arc<MemoryEventSink>,
}
impl Conversation {
    fn new() -> Self {
        let events = Arc::new(MemoryEventSink::new());
        let (drive, workspace, engine, id) = fixture_with_events("runtime-model", events.clone());
        let session = Arc::new(Session::default());
        engine
            .register_runtime("fixture-runtime", Arc::new(Runtime(session.clone())))
            .unwrap();
        Self {
            _drive: drive,
            _workspace: workspace,
            engine,
            id,
            session,
            events,
        }
    }
    /// Begin a turn and wait until the runtime works on it.
    fn begin(&self, text: &str) -> Run {
        let run = self.engine.start(&self.id, text, text, None).unwrap();
        until("no turn", || {
            self.session.running.load(Ordering::SeqCst) == 1
        });
        run
    }
    fn deliver(&self, text: &str, how: Delivery, command: &str) -> Result<Run, RuntimeError> {
        self.engine.deliver(&self.id, text, how, command)
    }
    fn end(&self, run: &Run, text: &'static str) {
        self.session.say(Say::End(Ok(text)));
        assert_eq!(wait(&self.engine, &run.id).status, RunStatus::Completed);
        until("the run is still active", || !self.engine.has_active());
    }
    fn messages(&self) -> Vec<String> {
        let messages = self.engine.store().get(&self.id).unwrap().messages;
        messages.into_iter().map(|m| m.content).collect()
    }
    fn state(&self) -> aidex_harness::RuntimeSessionState {
        self.engine.runtime_session(&self.id).unwrap()
    }
    /// What clients were told of questions.
    fn questions(&self) -> Vec<(String, QuestionStatus)> {
        let events = self.events.events().into_iter();
        events
            .filter_map(|envelope| match envelope.event {
                EventKind::AgentQuestion {
                    request_id, status, ..
                } => Some((request_id, status)),
                _ => None,
            })
            .collect()
    }
}
fn code<T: std::fmt::Debug>(result: Result<T, RuntimeError>) -> String {
    result.unwrap_err().code
}

#[test]
fn a_message_reaches_the_running_turn_once_and_splits_its_reply() {
    let c = Conversation::new();
    assert_eq!(
        code(c.deliver("now", Delivery::Steer, "c1")),
        "no_running_turn"
    );
    let run = c.begin("begin");
    c.session.text("one");
    assert_eq!(c.deliver("now", Delivery::Steer, "c1").unwrap().id, run.id);
    // A client that got no answer sends it again.
    c.deliver("now", Delivery::Steer, "c1").unwrap();
    assert_eq!(code(c.deliver("other", Delivery::Steer, "c1")), "conflict");
    assert_eq!(code(c.deliver("now", Delivery::Queue, "c1")), "conflict");
    c.deliver("later", Delivery::Queue, "c2").unwrap();
    // One the runtime did not take can be sent again.
    for _ in 0..2 {
        let refused = c.deliver("refused", Delivery::Steer, "c3");
        assert_eq!(code(refused), "runtime_failed");
    }
    for (text, command) in [(" ", "c4"), ("text", "")] {
        let refused = c.deliver(text, Delivery::Steer, command);
        assert_eq!(code(refused), "invalid_request");
    }
    assert_eq!(
        c.session.asked(),
        ["steer now", "queue later", "steer refused", "steer refused"]
    );
    c.session.report(RuntimeEvent::Queue {
        steering: vec!["now".into()],
        queued: vec!["later".into()],
    });
    let state = c.state();
    assert_eq!(state.run.unwrap().id, run.id);
    assert_eq!(
        (state.steering, state.queued),
        (vec!["now".into()], vec!["later".into()])
    );

    // Each message the agent takes up comes after the reply so far.
    for (message, reply) in [("now", "two"), ("later", "three")] {
        c.session.report(RuntimeEvent::UserMessage {
            text: message.into(),
        });
        c.session.text(reply);
    }
    c.end(&run, "three");
    let talk = ["begin", "one", "now", "two", "later", "three"];
    assert_eq!(c.messages(), talk);
    let transcript = c.engine.store().run(&run.id).unwrap().transcript;
    let transcript: Vec<_> = transcript.into_iter().map(|m| m.content).collect();
    assert_eq!(transcript[transcript.len() - 5..], talk[1..]);
    assert!(c.state().run.is_none());

    // The next turn goes on in the same session and knows all of it.
    let run = c.begin("next");
    c.end(&run, "four");
    assert_eq!(c.session.opened.load(Ordering::SeqCst), 1);
    let requests = c.session.requests.lock().unwrap();
    assert_eq!(requests[1].operation, RuntimeOperation::Resume);
}
#[test]
fn a_message_the_runtime_did_not_answer_for_is_given_once() {
    let c = Conversation::new();
    let run = c.begin("begin");
    for _ in 0..2 {
        let unknown = c.deliver("unanswered", Delivery::Steer, "c1");
        assert_eq!(code(unknown), RuntimeError::DELIVERY_UNKNOWN);
    }
    assert_eq!(c.session.asked(), ["steer unanswered"]);
    assert_eq!(code(c.deliver("other", Delivery::Steer, "c1")), "conflict");
    // The person looked and gives it again.
    let again = c.deliver("unanswered", Delivery::Steer, "c2");
    assert_eq!(code(again), RuntimeError::DELIVERY_UNKNOWN);
    assert_eq!(c.session.asked(), ["steer unanswered"]);
    c.end(&run, "done");
}
#[test]
fn a_message_waits_visibly_while_the_run_waits_for_a_decision() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.report(RuntimeEvent::Queue {
        steering: vec![],
        queued: vec!["earlier".into()],
    });
    c.session.say(Say::Ask(""));
    wait_for(&c.engine, &run.id, RunStatus::WaitingApproval);
    // The request is announced after the run is saved as waiting.
    until("no request", || {
        let told = c.events.take();
        told.iter()
            .any(|envelope| matches!(envelope.event, EventKind::ApprovalCreated { .. }))
    });
    c.deliver("now", Delivery::Steer, "c1").unwrap();
    c.deliver("later", Delivery::Queue, "c2").unwrap();
    let state = c.state();
    assert_eq!(state.steering, ["now"]);
    assert_eq!(state.queued, ["earlier", "later"]);
    let told = c.events.take().pop().map(|envelope| envelope.event);
    let Some(EventKind::AgentQueue {
        steering, queued, ..
    }) = told
    else {
        panic!("{told:?}");
    };
    assert_eq!((steering, queued), (state.steering, state.queued));

    let approval = c.engine.approvals(Some(&run.id)).unwrap().remove(0);
    c.engine
        .respond(&approval.id, &approval.fingerprint, true, "decide")
        .unwrap();
    until("no turn", || c.session.running.load(Ordering::SeqCst) == 1);
    assert_eq!(c.state().queued, ["earlier", "later"]);
    c.end(&run, "done");
}
#[test]
fn only_so_much_waits_for_one_turn() {
    let c = Conversation::new();
    let run = c.begin("begin");
    let wait = |queued: Vec<String>| {
        c.session.report(RuntimeEvent::Queue {
            steering: vec![],
            queued,
        });
    };
    let late = |command: &str| c.deliver("one more", Delivery::Queue, command);
    wait(vec!["text".into(); 50]);
    assert_eq!(code(late("c1")), "runtime_busy");
    // As JSON this is twice as long.
    wait(vec!["\n".repeat(330 * 1024)]);
    assert_eq!(code(late("c2")), "runtime_busy");
    wait(vec!["text".into(); 49]);
    late("c1").unwrap();
    let long = "x".repeat(256 * 1024 + 1);
    let refused = c.deliver(&long, Delivery::Queue, "c3");
    assert_eq!(code(refused), "invalid_request");
    c.end(&run, "done");
}
#[test]
fn an_interrupted_turn_keeps_its_text_and_its_session() {
    let c = Conversation::new();
    let interrupt = |run: Option<&str>| c.engine.interrupt(&c.id, run);
    assert_eq!(code(interrupt(None)), "no_running_turn");
    let run = c.begin("begin");
    c.session.text("half");
    // A client that is late does not stop another run than the one it means.
    assert_eq!(code(interrupt(Some("run_earlier"))), "no_running_turn");
    let (ended, left) = interrupt(Some(&run.id)).unwrap();
    assert_eq!(
        (ended.id.as_str(), ended.status),
        (run.id.as_str(), RunStatus::Cancelled)
    );
    assert_eq!(left, ["not taken up"]);
    assert_eq!(c.messages(), ["begin", "half"]);
    let run = c.begin("go on");
    c.end(&run, "done");
    assert_eq!(c.messages(), ["begin", "half", "go on", "done"]);
    assert_eq!(c.session.opened.load(Ordering::SeqCst), 1);
}
fn question(id: &str) -> RuntimeEvent {
    RuntimeEvent::Question {
        request_id: id.into(),
        status: QuestionStatus::Asked,
        questions: vec![Question {
            id: "q".into(),
            text: "Which one?".into(),
            options: ["a", "b"]
                .map(|label| aidex_events::QuestionOption {
                    label: label.into(),
                    description: None,
                })
                .into(),
            multiple: false,
        }],
    }
}
fn chosen(labels: &[&str]) -> RuntimeReply {
    RuntimeReply::Answers {
        answers: vec![RuntimeAnswer {
            id: "q".into(),
            selected: labels.iter().map(|&label| label.into()).collect(),
            text: None,
        }],
    }
}
#[test]
fn a_question_takes_one_answer_and_closes_with_its_run() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.report(question("first"));
    c.session.report(question("second"));
    // A client that starts now finds the open questions here.
    let open = |c: &Conversation| -> Vec<_> {
        let open = c.state().questions.into_iter();
        open.map(|open| open.request_id).collect()
    };
    assert_eq!(open(&c), ["first", "second"]);
    for wrong in [
        chosen(&[]),
        chosen(&["c"]),
        chosen(&["a", "b"]),
        chosen(&["a", "a"]),
    ] {
        let refused = c.engine.answer(&c.id, "first", &wrong);
        assert_eq!(code(refused), "invalid_request", "{wrong:?}");
    }
    assert!(c.session.asked().is_empty());
    c.engine.answer(&c.id, "first", &chosen(&["a"])).unwrap();
    assert_eq!(c.session.asked().len(), 1);
    let again = c.engine.answer(&c.id, "first", &chosen(&["b"]));
    assert_eq!(code(again), "question_closed");
    assert_eq!(open(&c), ["second"]);

    // The runtime closes one itself, and the run ends with the other open.
    c.session.report(RuntimeEvent::Question {
        request_id: "first".into(),
        status: QuestionStatus::Cancelled,
        questions: vec![],
    });
    c.engine.cancel(&run.id).unwrap();
    assert_eq!(wait(&c.engine, &run.id).status, RunStatus::Cancelled);
    let late = c.engine.answer(&c.id, "second", &chosen(&["a"]));
    assert_eq!(code(late), "question_closed");
    assert!(open(&c).is_empty());
    // The thread of the run says so, a moment after the run ended.
    until("the question stays open", || c.questions().len() == 4);
    assert_eq!(
        c.questions(),
        [
            ("first".to_owned(), QuestionStatus::Asked),
            ("second".to_owned(), QuestionStatus::Asked),
            ("first".to_owned(), QuestionStatus::Answered),
            ("second".to_owned(), QuestionStatus::Cancelled),
        ]
    );
}
#[test]
fn a_model_and_an_effort_apply_now_and_to_later_turns() {
    let c = Conversation::new();
    // Before the first turn there is no session yet; the choice waits for it.
    c.engine.set_runtime_effort(&c.id, "high").unwrap();
    assert_eq!(c.state().effort.as_deref(), Some("high"));
    assert!(c.session.asked().is_empty());
    let run = c.begin("begin");
    assert_eq!(c.session.asked(), ["model runtime-model", "effort high"]);
    assert_eq!(c.state().capabilities.efforts, ["low", "high"]);
    c.engine.set_runtime_effort(&c.id, "low").unwrap();
    let refused = c.engine.set_runtime_effort(&c.id, "ultra");
    assert_eq!(code(refused), "effort_unsupported");
    c.engine.set_runtime_model(&c.id, "small").unwrap();
    assert_eq!(
        c.session.asked(),
        ["effort low", "effort ultra", "model small"]
    );
    assert_eq!(c.state().model_id, "small");
    assert_eq!(c.state().capabilities.efforts, ["low"]);
    c.end(&run, "done");
    // What was refused is not kept.
    let run = c.begin("next");
    assert_eq!(c.session.asked(), ["model small", "effort low"]);
    assert_eq!(
        c.session.requests.lock().unwrap()[1].model.as_deref(),
        Some("small")
    );
    c.end(&run, "done");
    // The runtime chooses again.
    c.engine
        .set_runtime_model(&c.id, RUNTIME_DEFAULT_MODEL)
        .unwrap();
    assert_eq!(c.session.asked(), ["model default"]);
    let run = c.begin("last");
    assert_eq!(c.session.asked(), ["model default", "effort low"]);
    assert_eq!(c.session.requests.lock().unwrap()[2].model, None);
    c.end(&run, "done");
}
#[test]
fn a_model_the_runtime_does_not_know_is_not_kept() {
    let c = Conversation::new();
    let refuses = |model: &str, using: Option<&str>| {
        c.session.report(RuntimeEvent::ModelRefused {
            model: model.into(),
            using: using.map(str::to_owned),
        });
        c.state().model_id
    };
    let choose = |model: &str| c.engine.set_runtime_model(&c.id, model);
    let run = c.begin("begin");
    assert_eq!(code(choose("unknown")), "model_invalid");
    assert_eq!(c.state().model_id, "runtime-model");
    // One it took before it could look, as while it waits for a decision.
    choose("later").unwrap();
    assert_eq!(c.state().model_id, "later");
    assert_eq!(refuses("later", Some("runtime-model")), "runtime-model");
    choose("later").unwrap();
    choose("small").unwrap();
    assert_eq!(refuses("later", Some("runtime-model")), "small");
    assert_eq!(refuses("small", None), RUNTIME_DEFAULT_MODEL);
    c.end(&run, "done");
}
#[test]
fn only_a_runtime_that_can_shortens_a_conversation() {
    let c = Conversation::new();
    let compact = |keep, command| c.engine.compact(&c.id, keep, command);
    // The runtime does not say so before it has a session.
    assert!(!c.state().capabilities.compact);
    let refused = compact("", "early").unwrap_err();
    assert!(matches!(refused, CompactError::Runtime(e) if e.is_unsupported()));
    assert!(c.messages().is_empty());
    let run = c.begin("hello");
    // A turn of its own, like every command.
    assert!(matches!(compact("", "busy"), Err(CompactError::Start(_))));
    c.end(&run, "hi");
    assert!(c.state().capabilities.compact);
    for (keep, message) in [
        ("", "/compact"),
        (" the names\nand dates ", "/compact the names\nand dates"),
    ] {
        let run = compact(keep, message).unwrap();
        assert_eq!(compact(keep, message).unwrap().id, run.id);
        c.end(&run, "done");
        let request = c.session.requests.lock().unwrap().pop().unwrap();
        assert_eq!(request.messages.last().unwrap().content, message);
    }
    assert_eq!(c.messages().len(), 6);
}
#[test]
fn a_conversation_lists_the_commands_of_its_session() {
    let c = Conversation::new();
    let names = || {
        let commands = c.engine.runtime_commands(&c.id).unwrap();
        let names = commands.into_iter().map(|command| command.name);
        names.collect::<Vec<_>>()
    };
    // Before its first turn those the runtime is known to have.
    assert_eq!(names(), ["known"]);
    let run = c.begin("begin");
    assert_eq!(names(), ["compact"]);
    c.end(&run, "done");
    assert_eq!(names(), ["compact"]);
}
#[test]
fn only_a_conversation_with_an_open_session_can_be_steered() {
    let (_drive, _workspace, engine, id) = fixture();
    let refuses = |engine: &NativeEngine| {
        for result in [
            engine.deliver(&id, "text", Delivery::Steer, "c1").map(drop),
            engine.interrupt(&id, None).map(drop),
            engine
                .answer(&id, "q", &RuntimeReply::Cancelled {})
                .map(drop),
            engine.set_runtime_model(&id, "small"),
            engine.set_runtime_effort(&id, "low"),
            engine.runtime_commands(&id).map(drop),
        ] {
            assert_eq!(code(result), RuntimeError::UNSUPPORTED);
        }
    };
    engine
        .register_runtime("fixture-runtime", Recorder::new("Fixture", true))
        .unwrap();
    refuses(&engine);
    engine
        .store()
        .update(&id, |detail| {
            detail.configuration.runtime_id = None;
            Ok(())
        })
        .unwrap();
    refuses(&engine);
    let state = engine.runtime_session(&id).unwrap();
    assert_eq!(state.runtime_id, None);
    assert_eq!(state.capabilities, RuntimeCapabilities::default());
}
#[test]
fn a_run_that_cannot_go_on_is_reported_as_interrupted() {
    let events = Arc::new(MemoryEventSink::new());
    let (_drive, _workspace, engine, id) = fixture_with_events("runtime-model", events.clone());
    engine
        .register_runtime(
            "fixture-runtime",
            Arc::new(Recorder {
                name: "Fixture",
                resume: true,
                legacy: false,
                refuse_resume: true,
                refuse_resume_validation: false,
                requests: Mutex::new(vec![]),
            }),
        )
        .unwrap();
    let (run, _) = interrupted_run(&engine, &id, "begin");
    let before = engine.store().get(&id).unwrap().messages.len();
    engine.resume(&run.id).unwrap();
    assert_eq!(wait(&engine, &run.id).status, RunStatus::Interrupted);
    until("no event", || {
        events.events().iter().any(|envelope| {
            matches!(&envelope.event, EventKind::RunInterrupted { run_id, .. } if run_id.as_str() == run.id)
        })
    });
    // The turn was taken back, so nothing is left that an event could name.
    assert_eq!(engine.store().get(&id).unwrap().messages.len(), before);
}
