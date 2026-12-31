//! The tool calls of a runtime in the history and in events.
use super::*;
use RuntimeToolStatus::{Completed, Failed, Requested, Started};
use aidex_providers::Role;

fn progress(call: &str, status: RuntimeToolStatus) -> RuntimeEvent {
    RuntimeEvent::ToolProgress {
        call_id: call.into(),
        tool_name: "bash".into(),
        status,
        summary: "nothing was reported".into(),
    }
}
fn detail(call: &str, part: ToolDetailPart, text: &str, truncated: bool) -> RuntimeEvent {
    RuntimeEvent::ToolDetail {
        call_id: call.into(),
        part,
        text: text.into(),
        truncated,
    }
}
impl Session {
    fn call(&self, call: &str, status: RuntimeToolStatus) {
        self.report(progress(call, status));
    }
    fn arguments(&self, call: &str, arguments: &str) {
        self.report(detail(call, ToolDetailPart::Arguments, arguments, false));
    }
    fn result(&self, call: &str, result: &str) {
        self.report(detail(call, ToolDetailPart::Result, result, false));
    }
}
impl Conversation {
    /// The messages, each with its calls as `name(arguments)` or, for a result,
    /// after the arguments of the call it is for.
    fn story(&self) -> Vec<String> {
        told(&self.engine.store().get(&self.id).unwrap().messages)
    }
    fn events_named(&self, name: &str) -> Vec<Value> {
        let events = self.events.events().into_iter();
        let events = events.filter(|envelope| envelope.event.name() == name);
        events.map(|envelope| json!(envelope.event)).collect()
    }
}
fn told(messages: &[ChatMessage]) -> Vec<String> {
    let calls = messages.iter().flat_map(|message| &message.tool_calls);
    let calls: Vec<_> = calls.collect();
    let told = |message: &ChatMessage| match (message.role, &message.tool_call_id) {
        (Role::Tool, Some(id)) => {
            let call = calls.iter().find(|call| call.id == *id).unwrap();
            format!("{} -> {}", call.arguments, message.content)
        }
        (role, _) => {
            let mut told = format!("{}: {}", role.as_str(), message.content);
            for call in &message.tool_calls {
                told += &format!(" {}({})", call.name, call.arguments);
            }
            told
        }
    };
    messages.iter().map(told).collect()
}

#[test]
fn calls_are_stored_with_their_arguments_and_results() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.text("I look");
    c.session.text(" first.");
    c.session.call("one", Requested);
    c.session.call("one", Started);
    c.session.arguments("one", r#"{"command":"ls"}"#);
    c.session.result("one", "a.txt");
    // Reported again, as some runtimes do.
    c.session.call("one", Completed);
    c.session.call("one", Completed);
    c.session.text("\n\n");
    c.session.text("\n\nThen two at once.");
    c.session.call("two", Started);
    c.session.arguments("two", r#"{"command":"make"}"#);
    c.session.call("three", Started);
    c.session.arguments("three", r#"{"command":"false"}"#);
    c.session.result("three", "exit code 1");
    c.session.call("three", Failed);
    c.session.call("two", Completed);
    // A runtime can use its own id again.
    c.session.call("one", Started);
    c.session.arguments("one", r#"{"command":"pwd"}"#);
    c.session.result("one", "/work");
    c.session.call("one", Completed);
    c.session.text("\n\nDone.");
    c.end(&run, "I look first.\n\nThen two at once.\n\nDone.");

    let story = [
        "user: begin",
        r#"assistant: I look first. bash({"command":"ls"})"#,
        r#"{"command":"ls"} -> a.txt"#,
        r#"assistant: Then two at once. bash({"command":"make"}) bash({"command":"false"})"#,
        r#"{"command":"false"} -> Tool failed: exit code 1"#,
        r#"{"command":"make"} -> nothing was reported"#,
        r#"assistant:  bash({"command":"pwd"})"#,
        r#"{"command":"pwd"} -> /work"#,
        "assistant: Done.",
    ];
    assert_eq!(c.story(), story);
    let run = c.engine.store().run(&run.id).unwrap();
    assert_eq!(told(&run.transcript), story);
    // The turn is one step, and so is each call.
    assert_eq!(run.steps, 5);

    // Each event names the call it is about as the history does.
    let messages = c.engine.store().get(&c.id).unwrap().messages;
    let calls = messages.iter().flat_map(|message| &message.tool_calls);
    let made: Vec<_> = calls.map(|call| call.id.clone()).collect();
    let [ls, make, no, pwd] = &made[..] else {
        panic!("{made:?}")
    };
    for (event, expected) in [
        ("tool.requested", vec![ls, make, no, pwd]),
        ("tool.started", vec![ls, make, no, pwd]),
        ("tool.completed", vec![ls, make, pwd]),
        ("tool.failed", vec![no]),
        ("tool.detail", vec![ls, ls, make, no, no, pwd, pwd]),
    ] {
        let events = c.events_named(event);
        for key in ["call_id", "stored_call_id"] {
            let named: Vec<_> = events
                .iter()
                .map(|e| e["data"][key].as_str().unwrap())
                .collect();
            assert_eq!(named, expected, "{event} {key}");
        }
    }
    let requested = c.events_named("tool.requested");
    assert_eq!(requested[0]["data"]["tool_id"], "bash");
    // What was streamed is what is saved.
    let streamed = c.events_named("agent.run_delta");
    let streamed: String = streamed
        .iter()
        .map(|event| event["data"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(streamed, "I look first.Then two at once.Done.");
}

#[test]
fn a_long_result_is_shortened_in_the_history_and_kept_whole_with_the_run() {
    let c = Conversation::new();
    let run = c.begin("begin");
    let secret = format!("ghp_{}", "FAKE0fake1".repeat(4));
    let long = format!("first {} {secret} last", "x".repeat(100_000));
    for (call, result, truncated) in [
        ("whole", long.as_str(), false),
        ("cut", long.as_str(), true),
        ("huge", &"y".repeat(300 * 1024), false),
        ("short", "done", false),
    ] {
        c.session.call(call, Started);
        c.session
            .report(detail(call, ToolDetailPart::Result, result, truncated));
        c.session.call(call, Completed);
    }
    c.end(&run, "");
    let messages = c.engine.store().get(&c.id).unwrap().messages;
    // The turn said nothing after its last call, so there is no empty reply.
    assert_eq!(messages.last().unwrap().role, Role::Tool);
    let stored: Vec<_> = messages.iter().filter(|m| m.role == Role::Tool).collect();
    let output = |at: usize| {
        let id = stored[at].tool_call_id.as_deref().unwrap();
        c.engine.tool_output(&run.id, id, None).unwrap()
    };
    assert!(stored[0].content.len() < 8 * 1024);
    assert!(stored[0].content.starts_with("first ") && stored[0].content.ends_with(" last"));
    assert!(output(0).complete);
    assert_eq!(output(0).content, long.replace(&secret, "[REDACTED]"));
    // Not all of it reached AiDEX, or it is too much to keep.
    assert!(!output(1).complete && !output(2).complete);
    assert!(output(1).content.len() > 100_000 && output(2).content.len() > 200_000);
    assert_eq!(
        (output(3).content.as_str(), output(3).complete),
        ("done", true)
    );
}

#[test]
fn a_run_keeps_only_so_much_of_its_results() {
    let c = Conversation::new();
    let run = c.begin("begin");
    let earlier = ToolOutputRecord {
        call_id: "earlier".into(),
        output: "z".repeat(2 * 1024 * 1024 - 20_000),
        message_index: None,
        external: true,
    };
    let store = c.engine.store();
    store
        .update(&c.id, |s| {
            s.runs[0].tool_outputs.push(earlier);
            Ok(())
        })
        .unwrap();
    let long = "z".repeat(15_000);
    for call in ["fits", "does not"] {
        c.session.call(call, Started);
        c.session.result(call, &long);
        c.session.call(call, Completed);
    }
    c.end(&run, "done");
    let saved = store.run(&run.id).unwrap();
    assert_eq!(saved.tool_outputs.len(), 2);
    assert_eq!(saved.tool_outputs[1].output, long);
    // The history says of the rest that it is not all.
    let last = saved.transcript.iter().rfind(|m| m.role == Role::Tool);
    let last = last.unwrap().tool_call_id.as_deref().unwrap();
    let output = c.engine.tool_output(&run.id, last, None).unwrap();
    assert!(!output.complete && output.content.contains("bytes left out"));
}

#[test]
fn whole_results_of_calls_that_overlap_are_found() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.call("first", Started);
    c.session.text("Meanwhile");
    for (call, result) in [("second", "s"), ("first", "f")] {
        c.session.call(call, Started);
        c.session.result(call, &result.repeat(10_000));
        c.session.call(call, Completed);
    }
    c.end(&run, "Done.");
    let session = c.engine.store().get(&c.id).unwrap();
    let results = session.messages.iter().enumerate();
    let results = results.filter_map(|(at, m)| Some((at, m.tool_call_id.as_ref()?)));
    let whole = results.map(|(at, id)| {
        let output = c.engine.tool_output(&run.id, id, Some(at)).unwrap();
        assert!(output.complete);
        output.content
    });
    // The first call's reply is before the second's, and its result with it.
    let expected = ["f", "s"].map(|result| result.repeat(10_000));
    assert_eq!(whole.collect::<Vec<_>>(), expected);
}

#[test]
fn a_long_conversation_saves_its_results_once_for_its_run() {
    let c = Conversation::new();
    let long = "z".repeat(7_000);
    for turn in 0..8 {
        let run = c.begin(&format!("turn {turn}"));
        for call in ["one", "two", "three"] {
            c.session.call(call, Started);
            c.session.result(call, &long);
            c.session.call(call, Completed);
        }
        c.end(&run, "Done.");
    }
    let session = c.engine.store().get(&c.id).unwrap();
    // In the conversation and in the run that made the call, and nowhere else.
    let results = json!(session).to_string().matches(&long).count();
    assert_eq!(results, 2 * 8 * 3);
    // The last run knows all of it.
    let last = &session.runs.last().unwrap().id;
    let history = c.engine.store().run_history(last).unwrap();
    assert_eq!(history, session.messages);
}

#[test]
fn a_result_is_as_complete_as_before_when_something_else_answers() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.call("one", Started);
    c.session.result("one", &"x".repeat(20_000));
    c.session.call("one", Completed);
    c.end(&run, "done");
    let store = c.engine.store();
    let output = || {
        let messages = store.get(&c.id).unwrap().messages;
        let result = messages.iter().find_map(|m| m.tool_call_id.clone());
        c.engine
            .tool_output(&run.id, &result.unwrap(), None)
            .unwrap()
    };
    let answers = |runtime: Option<&str>| {
        let set = |s: &mut SessionDetail| {
            s.configuration.runtime_id = runtime.map(Into::into);
            Ok(())
        };
        store.update(&c.id, set).unwrap();
    };
    // Of the runtime's result only the start and the end are left.
    let forget = |s: &mut SessionDetail| {
        s.runs[0].tool_outputs.clear();
        Ok(())
    };
    store.update(&c.id, forget).unwrap();
    for runtime in [Some("fixture-runtime"), None, Some("native")] {
        answers(runtime);
        let output = output();
        assert!(!output.complete && output.content.contains("bytes left out"));
    }
    // AiDEX's own tools store a result whole, however long it is.
    let own = json!({"summary": "x".repeat(20_000)}).to_string();
    let replace = |s: &mut SessionDetail| {
        let result = s.messages.iter_mut().find(|m| m.role == Role::Tool);
        result.unwrap().content = own.clone();
        Ok(())
    };
    store.update(&c.id, replace).unwrap();
    for runtime in [Some("fixture-runtime"), None] {
        answers(runtime);
        assert!(output().complete && output().content == own);
    }
}

#[test]
fn an_approved_call_goes_on_where_it_waited() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.text("I write.");
    c.session.call("one", Started);
    c.session.arguments("one", r#"{"path":"a.txt"}"#);
    c.session.say(Say::Ask("one"));
    wait_for(&c.engine, &run.id, RunStatus::WaitingApproval);
    let waiting = [
        "user: begin",
        r#"assistant: I write. bash({"path":"a.txt"})"#,
    ];
    assert_eq!(c.story(), waiting);
    let session = c.engine.store().get(&c.id).unwrap();
    let approvals = session.approvals;
    // The request names the call as the history does.
    let call = json!(session.messages[1].tool_calls[0].id);
    assert_eq!(approvals[0].arguments["tool_call_id"], call);
    until("nobody is asked", || {
        !c.events_named("approval.created").is_empty()
    });
    let created = &c.events_named("approval.created")[0]["data"];
    assert_eq!(created["stored_call_id"], call);
    let asked = &approvals[0];
    c.engine
        .respond(&asked.id, &asked.fingerprint, true, "decide")
        .unwrap();
    until("the turn does not go on", || {
        c.session.running.load(Ordering::SeqCst) == 1
    });
    c.session.result("one", "written");
    c.session.call("one", Completed);
    c.session.text("\n\nWritten.");
    c.end(&run, "I write.\n\nWritten.");
    let done = [r#"{"path":"a.txt"} -> written"#, "assistant: Written."];
    assert_eq!(c.story(), [&waiting[..], &done[..]].concat());
    let approved = &c.events_named("approval.approved")[0]["data"];
    assert_eq!(approved["stored_call_id"], call);
    // The call is one step before and after its approval.
    let started = c.events_named("tool.started");
    assert_eq!(started.len(), 1);
    assert_eq!(c.engine.store().run(&run.id).unwrap().steps, 3);
}

#[test]
fn a_call_that_never_ended_has_a_result_that_says_so() {
    let unfinished = |story: &[String], text: &str| {
        let result = format!(r#"{{"command":"make"}} -> {text}"#);
        story
            .iter()
            .filter(|line| line.starts_with(&result))
            .count()
    };
    for (end, status) in [
        (Err("runtime_failed"), RunStatus::Failed),
        (Err("cancelled"), RunStatus::Cancelled),
        (Ok("Done."), RunStatus::Completed),
    ] {
        let c = Conversation::new();
        let run = c.begin("begin");
        c.session.call("one", Started);
        c.session.arguments("one", r#"{"command":"make"}"#);
        c.session.text("Meanwhile");
        c.session.say(Say::End(end));
        assert_eq!(wait(&c.engine, &run.id).status, status);
        until("the run is still active", || !c.engine.has_active());
        let story = c.story();
        let text = "Tool execution did not complete successfully.";
        assert_eq!(unfinished(&story, text), 1, "{story:?}");
        let transcript = c.engine.store().run(&run.id).unwrap().transcript;
        assert_eq!(unfinished(&told(&transcript), text), 1);
        let last = end.unwrap_or("Meanwhile");
        assert_eq!(*story.last().unwrap(), format!("assistant: {last}"));
        // The next turn has a place of its own.
        let run = c.begin("next");
        c.session.text("Again.");
        c.end(&run, "Again.");
        assert_eq!(
            c.story()[story.len()..],
            ["user: next", "assistant: Again."]
        );
    }
}

/// A daemon that ends says nothing about its runs any more. The next one reads
/// them as interrupted, with their calls as they were.
#[test]
fn a_call_a_daemon_left_open_ends_before_the_next_message() {
    let c = Conversation::new();
    let left = c.begin("begin");
    c.session.call("one", Started);
    c.session.arguments("one", r#"{"command":"make"}"#);
    let store = c.engine.store();
    until("no call", || c.story().iter().any(|m| m.contains("make")));
    let as_loaded = |session: &mut SessionDetail| {
        let run = session.runs.iter_mut().find(|run| run.id == left.id);
        run.unwrap().status = RunStatus::Interrupted;
        Ok(())
    };
    store.update(&c.id, as_loaded).unwrap();
    c.session.say(Say::End(Err("cancelled")));
    until("the run is still active", || !c.engine.has_active());
    assert_eq!(c.story().len(), 2);

    let run = c.begin("next");
    let asks = |run: &Run| {
        let session = store.get(&c.id).unwrap();
        let run = session.runs.iter().find(|r| r.id == run.id).unwrap();
        session.messages[run.message_index.unwrap()].content.clone()
    };
    assert_eq!(asks(&run), "next");
    c.end(&run, "Done.");
    assert_eq!(asks(&run), "next");
    assert_eq!(asks(&left), "begin");
    let story = c.story();
    assert!(story[2].contains("did not complete"), "{story:?}");
    assert_eq!(story[3..], ["user: next", "assistant: Done."]);
}

#[test]
fn a_message_of_the_user_comes_after_the_calls_before_it() {
    let c = Conversation::new();
    let run = c.begin("begin");
    c.session.call("one", Started);
    c.session.call("one", Completed);
    c.session.report(RuntimeEvent::UserMessage {
        text: "wait".into(),
    });
    c.session.text("Yes.");
    c.session.call("two", Started);
    c.session.call("two", Completed);
    c.session.report(RuntimeEvent::UserMessage {
        text: "go on".into(),
    });
    c.end(&run, "Going on.");
    let story = [
        "user: begin",
        "assistant:  bash({})",
        "{} -> nothing was reported",
        "user: wait",
        "assistant: Yes. bash({})",
        "{} -> nothing was reported",
        "user: go on",
        "assistant: Going on.",
    ];
    assert_eq!(c.story(), story);
    let run = c.engine.store().run(&run.id).unwrap();
    assert_eq!(told(&run.transcript), story);
}

#[test]
fn a_runtime_that_starts_over_reads_what_was_called() {
    let (_d, _ws, e, s) = fixture();
    let call = vec![
        progress("one", Started),
        detail(
            "one",
            ToolDetailPart::Arguments,
            r#"{"command":"ls"}"#,
            false,
        ),
        detail("one", ToolDetailPart::Result, "a.txt", false),
        progress("one", Completed),
    ];
    let events = MemoryEventSink::new();
    let (run, _) = report(&e, &events, &s, call);
    assert_eq!(run.status, RunStatus::Completed);
    let runtime = Recorder::new("Fixture", false);
    e.synchronize_runtimes(vec![runtime.clone()]).unwrap();
    let run = e.start(&s, "and then?", "second", None).unwrap();
    assert_eq!(wait(&e, &run.id).status, RunStatus::Completed);
    let sent: Vec<_> = runtime.requests()[0]
        .messages
        .iter()
        .map(|message| message.content.clone())
        .collect();
    let expected = [
        "prompt",
        r#"[Used the tool bash with {"command":"ls"}]"#,
        "a.txt",
        "done",
        "and then?",
    ];
    assert_eq!(sent, expected);
    // The history itself is unchanged.
    let messages = e.store().get(&s).unwrap().messages;
    assert_eq!(messages[1].content, "");
}
