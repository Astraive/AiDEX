//! A process of OMP that stays open: what it is told while it works, how it is
//! stopped, and what it may do only after a person allowed it.
use crate::{Fixture, peer};
use aidex_core::CancelToken;
use aidex_native_sessions::*;
use serde_json::{Value, json};
use std::{
    sync::mpsc,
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
#[test]
fn a_process_stays_open_for_the_next_turn() {
    let omp = peer("normal");
    let first = omp.request("hello");
    let (done, events) = Turn::start(&omp.session(&first), &first).end();
    let reference = done.unwrap().runtime_ref.unwrap();
    assert_eq!(talk(&events), ["hello world"]);
    assert_eq!(omp.manager.resting_sessions(), 1);
    let process = omp.launched()["pid"].clone();
    let next = omp.next("run-2", "and now", &reference);
    let (done, events) = Turn::start(&omp.session(&next), &next).end();
    assert_eq!(done.unwrap().message.unwrap().content, "hello world");
    assert!(
        matches!(&events[0], RuntimeEvent::SessionStarted { runtime_ref }
        if runtime_ref["run_id"] == "run-2")
    );
    assert_eq!(omp.launched()["pid"], process);
    let started = std::fs::read_to_string(omp.launched()["start"].as_str().unwrap());
    assert!(started.is_err(), "a folder");
    assert_eq!(omp.manager.release_paused(), 0);
    let until = Instant::now() + Duration::from_secs(5);
    while !omp.manager.process_registry().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(omp.manager.process_registry().is_empty());
}
