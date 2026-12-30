//! A fork goes on from the copy its runtime made of the conversation.
use super::*;

impl Conversation {
    /// Fork the conversation, with its configuration changed.
    fn fork(&self, change: impl FnOnce(&mut SessionConfig)) -> SessionDetail {
        let store = self.engine.store();
        let mut configuration = store.get(&self.id).unwrap().configuration;
        change(&mut configuration);
        let request = ForkRequest {
            configuration,
            title: None,
            command_id: None,
        };
        store.fork(&self.id, request).unwrap()
    }
    fn copies(&self, fork: &SessionDetail) -> bool {
        self.engine.fork_runtime(&self.id, &fork.id).unwrap()
    }
    /// The last request the runtime got, for a message that begins a turn.
    fn sent(&self, fork: &SessionDetail, message: &str) -> RuntimeRequest {
        let run = self.engine.start(&fork.id, message, message, None).unwrap();
        until("no turn", || {
            self.session.running.load(Ordering::SeqCst) == 1
        });
        self.end(&run, "done");
        self.session.requests.lock().unwrap().pop().unwrap()
    }
}
fn said(request: &RuntimeRequest) -> Vec<&str> {
    let messages = request.messages.iter();
    messages.map(|message| message.content.as_str()).collect()
}

#[test]
fn a_fork_goes_on_from_the_copy_of_its_runtime() {
    let c = Conversation::new();
    c.end(&c.begin("one"), "first");
    c.end(&c.begin("two"), "second");
    let before = c.engine.store().get(&c.id).unwrap().runtime_ref;
    let fork = c.fork(|_| {});
    assert!(c.copies(&fork));
    // Asked again, it has the copy already.
    assert!(!c.copies(&fork));
    assert_eq!(c.session.asked(), [format!("fork {}", c.id)]);

    // The copy knows all of it.
    let request = c.sent(&fork, "three");
    assert_eq!(request.operation, RuntimeOperation::Resume);
    assert_eq!(request.session_id, fork.id);
    let reference = request.runtime_ref.as_ref().unwrap();
    assert_eq!(reference["native_session_id"], "thread-copy");
    assert_eq!(said(&request), ["three"]);
    // The first conversation goes on as it was.
    let source = c.engine.store().get(&c.id).unwrap();
    assert_eq!(source.runtime_ref, before);
    assert_eq!(source.messages.len(), 4);
    assert_eq!(said(&c.sent(&source, "elsewhere")), ["elsewhere"]);
    assert_eq!(said(&c.sent(&fork, "four")), ["four"]);
}
/// A turn that never began leaves its message for the next one.
#[test]
fn a_fork_whose_first_turn_failed_gives_its_message_again() {
    let c = Conversation::new();
    c.end(&c.begin("one"), "first");
    let fork = c.fork(|_| {});
    assert!(c.copies(&fork));
    let store = c.engine.store();
    let lost = store.begin(&fork.id, "lost", "lost", None).unwrap();
    store
        .update(&fork.id, |s| {
            s.runs[0].status = RunStatus::Failed;
            Ok(())
        })
        .unwrap();
    assert_eq!(store.run(&lost.id).unwrap().message_index, Some(2));
    assert_eq!(said(&c.sent(&fork, "again")), ["lost", "again"]);
}
#[test]
fn a_fork_the_runtime_has_no_copy_for_starts_with_the_text() {
    let c = Conversation::new();
    c.end(&c.begin("one"), "first");
    let starts = |fork: &SessionDetail| {
        assert!(!c.copies(fork));
        let store = c.engine.store();
        assert!(store.get(&fork.id).unwrap().runtime_ref.is_none());
        let request = c.sent(fork, "two");
        assert_eq!(request.operation, RuntimeOperation::Start);
        assert_eq!(said(&request), ["one", "first", "two"]);
    };
    // The runtime is not asked for one it could not use.
    starts(&c.fork(|config| config.instructions = "Be brief.".into()));
    let elsewhere = c.fork(|config| config.workspace_id = Some("other".into()));
    assert!(!c.copies(&elsewhere));
    assert!(!c.copies(&c.fork(|config| config.runtime_id = None)));
    assert!(c.session.asked().is_empty());
    c.session.refuses.store(true, Ordering::SeqCst);
    starts(&c.fork(|_| {}));
    assert_eq!(c.session.asked(), [format!("fork {}", c.id)]);

    // It lacks the messages of a turn that was stopped.
    c.session.refuses.store(false, Ordering::SeqCst);
    let run = c.begin("stopped");
    c.engine.cancel(&run.id).unwrap();
    until("the run is still active", || !c.engine.has_active());
    assert!(!c.copies(&c.fork(|_| {})));
    // And of one that runs.
    assert!(c.session.asked().is_empty());
}
