//! What OMP reports beside its text, what it asks the person, and its commands.
use crate::{
    Fixture,
    drive::{KEY, keyed},
    live::{Ended, Turn, talk, wait_until},
    peer,
    trust::WORKSPACE,
};
use aidex_events::{NoticeLevel, QuestionStatus, SubagentStatus, TodoStatus, ToolDetailPart};
use aidex_native_sessions::*;
use aidex_providers::ChatMessage;
use serde_json::{Value, json};
use std::time::Duration;

fn run(omp: &Fixture, message: &str) -> Ended {
    let request = omp.request(message);
    Turn::start(&omp.session(&request), &request).end()
}
/// A request in the workspace a person decides about.
fn decided(mut request: RuntimeRequest) -> RuntimeRequest {
    request.workspace.as_mut().unwrap().workspace_id = WORKSPACE.into();
    request
}
/// The request for the conversation's next message.
pub fn next(omp: &Fixture, run: &str, message: &str, ended: &Ended) -> RuntimeRequest {
    let reference = ended.0.as_ref().unwrap().runtime_ref.clone().unwrap();
    omp.next(run, message, &reference)
}
fn asked(event: &RuntimeEvent) -> bool {
    matches!(
        event,
        RuntimeEvent::Question {
            status: QuestionStatus::Asked,
            ..
        }
    )
}
/// A turn that waits for the answer to a dialog, and the dialog's id.
fn asking(omp: &Fixture, message: &str) -> (SharedRuntimeSession, Turn, String) {
    let request = omp.request(message);
    let session = omp.session(&request);
    assert!(session.capabilities().questions);
    let mut turn = Turn::start(&session, &request);
    turn.until("a question", asked);
    let Some(RuntimeEvent::Question { request_id, .. }) = turn.last() else {
        unreachable!()
    };
    let request_id = request_id.clone();
    (session, turn, request_id)
}
fn answer(id: &str, selected: &[&str], text: Option<&str>) -> RuntimeAnswer {
    RuntimeAnswer {
        id: id.into(),
        selected: selected.iter().map(|label| (*label).into()).collect(),
        text: text.map(str::to_owned),
    }
}
fn notices(events: &[RuntimeEvent]) -> Vec<(NoticeLevel, &str)> {
    let notice = events.iter().filter_map(|event| match event {
        RuntimeEvent::Notice { level, message, .. } => Some((*level, message.as_str())),
        _ => None,
    });
    notice.collect()
}

#[test]
fn a_turn_reports_all_that_omp_does() {
    let omp = peer("live");
    let (done, events) = run(&omp, "rich");
    assert_eq!(done.unwrap().message.unwrap().content, "did rich");
    let thoughts = events.iter().filter_map(|event| match event {
        RuntimeEvent::ThinkingDelta { text } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(
        thoughts.collect::<String>(),
        "First thought.\n\nSecond.",
        "{events:?}"
    );

    // Each call starts, and has its result before it ends.
    let calls = events.iter().filter_map(|event| match event {
        RuntimeEvent::ToolProgress {
            tool_name, status, ..
        } => Some(format!("{tool_name} {status:?}")),
        RuntimeEvent::ToolDetail { part, text, .. } => Some(match part {
            ToolDetailPart::Arguments => {
                let arguments: Value = serde_json::from_str(text).unwrap();
                format!("< {arguments}")
            }
            _ => format!("{part:?} {text:?}"),
        }),
        _ => None,
    });
    assert_eq!(
        calls.collect::<Vec<_>>(),
        [
            "bash Started",
            r#"< {"command":"make"}"#,
            r#"Output "one\n""#,
            r#"Result "one\ntwo\n\nexit 0""#,
            "bash Completed",
            "read Started",
            r#"< {"path":"no.txt"}"#,
            r#"Result "File not found""#,
            "read Failed",
            "look Started",
            "< {}",
            r#"Result "[image]""#,
            "look Completed",
            "todo Started",
            r#"< {"op":"init"}"#,
            r#"Result "Todos""#,
            "todo Completed",
        ]
    );

    let todos = events.iter().find_map(|event| match event {
        RuntimeEvent::Todos { phases } => Some(phases),
        _ => None,
    });
    let todos = todos.unwrap();
    assert_eq!(todos[0].name, "Build");
    let items: Vec<_> = todos[0]
        .items
        .iter()
        .map(|i| (&*i.text, i.status))
        .collect();
    assert_eq!(
        items,
        [
            ("Compile", TodoStatus::Completed),
            ("Test", TodoStatus::InProgress),
            ("Ship", TodoStatus::Blocked),
        ]
    );

    let agents = events.iter().filter_map(|event| match event {
        RuntimeEvent::Subagent {
            id,
            name,
            status,
            description,
            current_tool,
            tool_calls,
            tokens,
        } => {
            assert_eq!((id.as_str(), name.as_str()), ("0-Look", "explore"));
            assert_eq!(description.as_deref(), Some("Look around"));
            Some((*status, current_tool.as_deref(), *tool_calls, *tokens))
        }
        _ => None,
    });
    assert_eq!(
        agents.collect::<Vec<_>>(),
        [
            (SubagentStatus::Running, None, None, None),
            (SubagentStatus::Running, Some("grep"), Some(1), Some(50)),
            (SubagentStatus::Running, None, Some(2), Some(90)),
            (SubagentStatus::Cancelled, None, Some(2), Some(90)),
        ]
    );

    let usage = events.iter().rev().find_map(|event| match event {
        RuntimeEvent::Usage { usage } => Some(*usage),
        _ => None,
    });
    let usage = usage.unwrap();
    assert_eq!(usage.input_tokens, Some(200));
    assert_eq!(usage.output_tokens, Some(40));
    assert_eq!(usage.cache_read_tokens, Some(2000));
    assert_eq!(usage.cost_micro_usd, Some(25_000));
    assert_eq!(usage.context_tokens, Some(1300));
    assert_eq!(usage.context_window, Some(128_000));

    let notices = notices(&events);
    assert_eq!(notices.len(), 6, "{notices:?}");
    assert_eq!(notices[4], (NoticeLevel::Warning, "A setting is old"));
    assert_eq!(notices[5], (NoticeLevel::Info, "Saved"));
    assert!(notices[2].1.contains("2 s (attempt 1 of 3)"));
    assert!(notices[3].1.contains("fixture-provider/small"));
    assert!(!notices.iter().any(|(_, text)| text.contains("private")));
}
/// A command can print the key OMP has from the vault.
#[test]
fn a_key_from_the_vault_is_in_nothing_a_turn_reports() {
    let omp = keyed("live");
    let (done, events) = run(&omp, "tells");
    let shown = "the key is [REDACTED]";
    let said = format!("{shown}did tells");
    assert_eq!(done.unwrap().message.unwrap().content, said);
    let told = serde_json::to_string(&events).unwrap();
    assert!(!told.contains(KEY), "{told}");
    // Reasoning, arguments, output, result, a notice and the text.
    assert_eq!(told.matches(shown).count(), 6, "{told}");
}
/// A model writes a few letters at a time.
#[test]
fn a_key_that_comes_in_parts_is_not_shown_either() {
    let omp = keyed("live");
    let (done, events) = run(&omp, "spells");
    // The end only looks like the start of one.
    let start = &KEY[..4];
    let shown = format!("it is [REDACTED] and {start}");
    let twice = format!("{shown}{shown}");
    assert_eq!(done.unwrap().message.unwrap().content, twice);
    let mut said = vec![String::new()];
    let mut thought = String::new();
    for event in &events {
        match event {
            RuntimeEvent::TextDelta { text } => said.last_mut().unwrap().push_str(text),
            RuntimeEvent::ThinkingDelta { text } => thought.push_str(text),
            RuntimeEvent::ToolProgress {
                status: RuntimeToolStatus::Started,
                ..
            } => said.push(String::new()),
            _ => {}
        }
    }
    // What was said before a call is there when it starts.
    assert_eq!(said, [shown.as_str(), &shown]);
    assert_eq!(thought, shown);
}
/// OMP is updated on its own, and a part of it can be somebody else's.
#[test]
fn what_nobody_knows_never_ends_a_turn() {
    let omp = peer("live");
    let (done, events) = run(&omp, "strange");
    assert_eq!(done.unwrap().message.unwrap().content, "did strange");
    assert_eq!(events.iter().filter(|event| asked(event)).count(), 0);
    let unanswered = notices(&events)
        .into_iter()
        .filter(|(_, text)| text.contains("cannot show"));
    assert_eq!(unanswered.count(), 4);
    assert_eq!(omp.manager.resting_sessions(), 1);
}
#[test]
fn the_agents_questions_reach_the_person_and_take_an_answer() {
    let omp = peer("live");
    let (session, turn, id) = asking(&omp, "ask");
    let Some(RuntimeEvent::Question { questions, .. }) = turn.last() else {
        unreachable!()
    };
    let texts: Vec<_> = questions.iter().map(|q| q.text.as_str()).collect();
    assert_eq!(texts, ["Which colors?", "Which size?"]);
    // An answer that does not fit leaves the question open.
    let wrong = RuntimeReply::Answers {
        answers: vec![answer("1", &["Green"], None), answer("2", &["Small"], None)],
    };
    let refused = session.respond(&id, &wrong).unwrap_err();
    assert_eq!(refused.code, "invalid_request");
    let other = session.respond("other", &RuntimeReply::Cancelled {});
    assert_eq!(other.unwrap_err().code, "question_closed");
    let fits = RuntimeReply::Answers {
        answers: vec![
            answer("1", &["Red", "Blue"], None),
            answer("2", &[], Some("Medium")),
        ],
    };
    session.respond(&id, &fits).unwrap();
    let twice = session.respond(&id, &fits).unwrap_err();
    assert_eq!(twice.code, "question_closed");
    let (done, _) = turn.end();
    let answered: Value = serde_json::from_str(&done.unwrap().message.unwrap().content).unwrap();
    assert_eq!(
        answered,
        json!({"answers":[
            {"id":"color","selectedOptions":["Red","Blue"]},
            {"id":"size","selectedOptions":[],"customInput":"Medium"},
        ]})
    );
}
#[test]
fn other_dialogs_take_an_answer_or_none() {
    for (method, given, expected) in [
        (
            "select",
            answer("1", &["Two"], None),
            json!({"value":"Two"}),
        ),
        (
            "confirm",
            answer("1", &["Yes"], None),
            json!({"confirmed":true}),
        ),
        (
            "confirm",
            answer("1", &["No"], None),
            json!({"confirmed":false}),
        ),
        (
            "input",
            answer("1", &[], Some("Ada")),
            json!({"value":"Ada"}),
        ),
        (
            "editor",
            answer("1", &[], Some("final")),
            json!({"value":"final"}),
        ),
    ] {
        let omp = peer("live");
        let (session, turn, id) = asking(&omp, method);
        let reply = RuntimeReply::Answers {
            answers: vec![given],
        };
        session.respond(&id, &reply).unwrap();
        let (done, _) = turn.end();
        let said = done.unwrap().message.unwrap().content;
        assert_eq!(serde_json::from_str::<Value>(&said).unwrap(), expected);
    }
    // An extension goes on without one.
    let omp = peer("live");
    let (session, turn, id) = asking(&omp, "confirm");
    session.respond(&id, &RuntimeReply::Cancelled {}).unwrap();
    let said = turn.end().0.unwrap().message.unwrap().content;
    assert_eq!(said, r#"{"cancelled": true}"#);
}
#[test]
fn a_dismissed_question_of_the_agent_ends_the_turn_and_keeps_the_process() {
    let omp = peer("live");
    let (session, mut turn, id) = asking(&omp, "ask");
    session.queue("later").unwrap();
    turn.until(
        "the message",
        |event| matches!(event, RuntimeEvent::Queue { queued, .. } if queued.len() == 1),
    );
    session.respond(&id, &RuntimeReply::Cancelled {}).unwrap();
    let (done, events) = turn.end();
    assert_eq!(done.unwrap_err().code, "cancelled");
    // The person learns about the message that is left.
    let lost = matches!(events.last(), Some(RuntimeEvent::Notice { message, .. }) if message.contains("later"));
    let emptied = events
        .iter()
        .rev()
        .any(|event| matches!(event, RuntimeEvent::Queue { queued, .. } if queued.is_empty()));
    assert!(lost || emptied, "{events:?}");
    assert_eq!(omp.manager.resting_sessions(), 1);
}
#[test]
fn a_question_omp_withdraws_or_the_turn_leaves_is_closed() {
    let omp = peer("live");
    let (done, events) = run(&omp, "takes back");
    done.unwrap();
    let states = events.iter().filter_map(|event| match event {
        RuntimeEvent::Question {
            request_id, status, ..
        } => Some((request_id.as_str(), *status)),
        _ => None,
    });
    let states: Vec<_> = states.collect();
    let (id, _) = states[0];
    assert_eq!(
        states,
        [(id, QuestionStatus::Asked), (id, QuestionStatus::Cancelled)]
    );

    let omp = peer("live");
    let (session, turn, id) = asking(&omp, "ask");
    session.interrupt().unwrap();
    assert_eq!(turn.end().0.unwrap_err().code, "cancelled");
    let late = session.respond(&id, &RuntimeReply::Cancelled {});
    assert_eq!(late.unwrap_err().code, "question_closed");
}
#[test]
fn a_question_nobody_answers_ends_the_turn_and_says_so() {
    let omp = peer("live").idle_after(Duration::from_secs(2));
    let (_, turn, _) = asking(&omp, "ask");
    let failed = turn.end().0.unwrap_err();
    assert_eq!(failed.code, "idle_timeout");
    assert!(failed.message.contains("nobody answered"), "{failed:?}");
}
/// Nobody could answer there.
#[test]
fn a_run_without_an_open_session_asks_nothing() {
    let omp = peer("live");
    let runtime = omp.manager.executors().unwrap().remove(0);
    let mut events = vec![];
    let done = runtime.execute(
        &omp.request("select"),
        &mut |event| {
            events.push(event.clone());
            RuntimeControl::Continue
        },
        &aidex_core::CancelToken::new(),
    );
    let said = done.unwrap().message.unwrap().content;
    assert_eq!(said, r#"{"cancelled": true}"#);
    assert!(!events.iter().any(asked));
    let commands = omp.received().into_iter();
    let types: Vec<_> = commands.map(|line| line["type"].clone()).collect();
    assert!(!types.contains(&json!("set_ask_dialog")), "{types:?}");
    // Only in the other mode the agent has a tool to ask with.
    let args = omp.launched()["args"].to_string();
    assert!(!args.contains("rpc-ui"), "{args}");
    run(&omp, "hello").0.unwrap();
    let args = omp.launched()["args"].to_string();
    assert!(args.contains(r#""--mode","rpc-ui""#), "{args}");
}
#[test]
fn commands_are_listed_and_run() {
    let omp = peer("live");
    omp.decide(true);
    let request = decided(omp.request("hello"));
    let session = omp.session(&request);
    assert!(session.capabilities().commands);
    // Nothing is known of them before a first turn.
    assert_eq!(session.commands().unwrap(), []);
    let first = Turn::start(&session, &request).end();
    let commands = session.commands().unwrap();
    let names: Vec<_> = commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["context", "compact", "jobs", "review", "check"]);
    assert_eq!(commands[1].aliases, ["shorten"]);
    assert_eq!(commands[1].input_hint.as_deref(), Some("[focus]"));
    // Another conversation shows OMP's own until it has a turn. Its workspace is
    // not trusted, so it gets no programs.
    let mut other = omp.request("hello");
    other.session_id = "session-2".into();
    let another = omp.session(&other);
    assert_eq!(another.commands().unwrap(), commands[..3]);
    assert_eq!(
        omp.manager.executors().unwrap()[0].commands(),
        commands[..3]
    );
    Turn::start(&another, &other).end().0.unwrap();
    assert_eq!(another.commands().unwrap(), commands[..4]);

    let mut command = decided(next(&omp, "run-2", "/context all", &first));
    command.instructions = "Be brief.".into();
    let second = Turn::start(&session, &command).end();
    assert_eq!(talk(&second.1), ["Context: 12%\nof 128000"]);
    assert_eq!(
        omp.received()
            .iter()
            .filter(|l| l["type"] == "prompt")
            .count(),
        3
    );
    let sent = omp.received().into_iter().rfind(|l| l["type"] == "prompt");
    assert_eq!(sent.unwrap()["message"], "/context all");
    // One that is a text for the agent.
    let review = decided(next(&omp, "run-3", "/review now", &second));
    let third = Turn::start(&session, &review).end();
    assert_eq!(talk(&third.1), ["did /review"]);
    // One AiDEX has a control for, and no command at all.
    for (run, message) in [("run-4", "/model small"), ("run-5", "/home/me")] {
        let mut text = decided(next(&omp, run, message, &third));
        text.instructions = "Be brief.".into();
        text.runtime_ref = third.0.as_ref().unwrap().runtime_ref.clone();
        Turn::start(&session, &text).end().0.unwrap();
        let sent = omp.received().into_iter().rfind(|l| l["type"] == "prompt");
        assert_eq!(sent.unwrap()["message"], format!("Be brief.\n{message}"));
    }
}
/// What OMP does itself is no message, so the conversation can still be empty.
#[test]
fn a_conversation_can_begin_with_a_command() {
    let omp = peer("live");
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let request = omp.request("/compact it");
    let session = omp.session(&request);
    let first = Turn::start(&session, &request).end();
    assert_eq!(talk(&first.1), ["Compaction complete."]);
    let second = Turn::start(&session, &next(&omp, "run-2", "hello", &first)).end();
    assert_eq!(talk(&second.1), ["did hello"]);
}
/// Begin `/compact`, and go on while OMP is at it.
fn compacting(omp: &Fixture, session: &SharedRuntimeSession) -> Turn {
    let first = run(omp, "hello");
    let looks = || {
        let received = omp.received().into_iter();
        received.filter(|line| line["type"] == "get_state").count()
    };
    let before = looks();
    let turn = Turn::start(session, &next(omp, "run-2", "/compact", &first));
    // AiDEX looks once as the turn begins.
    wait_until("AiDEX asked twice whether it is over", || {
        looks() >= before + 3
    });
    turn
}
#[test]
fn a_command_omp_goes_on_with_keeps_its_turn_open() {
    let omp = peer("live");
    let session = omp.session(&omp.request("hello"));
    let turn = compacting(&omp, &session);
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let second = turn.end();
    assert_eq!(talk(&second.1), ["Compaction complete."]);
    // The next reply is its own, and another process goes on after the work.
    let mut third = next(&omp, "run-3", "again", &second);
    third.permission_mode = PermissionMode::Supervised;
    let process = omp.launched()["pid"].clone();
    let third = Turn::start(&session, &third).end();
    assert_eq!(talk(&third.1), ["did again"]);
    let launched = omp.launched();
    assert_ne!(launched["pid"], process);
    let last = launched["entries"].as_array().unwrap().last().unwrap();
    assert_eq!(last["message"]["content"], "summary");
}
/// OMP would not say that it takes a message up while it is at it.
#[test]
fn a_message_waits_until_omp_is_done_with_a_command() {
    let omp = peer("live");
    let session = omp.session(&omp.request("hello"));
    let mut turn = compacting(&omp, &session);
    session.queue("later").unwrap();
    session.steer("now").unwrap();
    turn.until("both messages wait", |event| {
        matches!(event, RuntimeEvent::Queue { steering, queued }
            if steering == &["now"] && queued == &["later"])
    });
    let types: Vec<_> = omp.received().iter().map(|l| l["type"].clone()).collect();
    assert!(!types.contains(&json!("steer")), "{types:?}");
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let (done, events) = turn.end();
    assert_eq!(
        talk(&events),
        ["Compaction complete.", "[now]did now", "[later]did later"]
    );
    done.unwrap();
}
#[test]
fn a_command_omp_goes_on_with_can_be_stopped() {
    let omp = peer("live");
    let session = omp.session(&omp.request("hello"));
    let turn = compacting(&omp, &session);
    session.queue("later").unwrap();
    assert_eq!(session.interrupt().unwrap(), ["later"]);
    let (done, events) = turn.end();
    assert_eq!(done.unwrap_err().code, "cancelled");
    assert_eq!(talk(&events), [""]);
    assert_eq!(omp.manager.resting_sessions(), 1);
}
/// OMP runs nothing in a text that also tells it what it missed.
#[test]
fn a_command_after_a_turn_omp_does_not_know_is_a_text_and_says_so() {
    let omp = peer("live");
    let first = run(&omp, "hello");
    let mut request = next(&omp, "run-3", "/context", &first);
    request.messages = vec![
        ChatMessage::user("lost"),
        ChatMessage::assistant("half"),
        ChatMessage::user("/context"),
    ];
    let (done, events) = Turn::start(&omp.session(&request), &request).end();
    done.unwrap();
    let notices = notices(&events);
    assert!(notices[0].1.contains("Send it again"), "{notices:?}");
}
#[test]
fn a_thinking_level_omp_changes_itself_is_the_one_in_use() {
    let omp = peer("live");
    let request = omp.request("rich");
    let session = omp.session(&request);
    Turn::start(&session, &request).end().0.unwrap();
    assert_eq!(session.effort().as_deref(), Some("high"));
}
/// Another version of OMP is started too.
#[test]
fn what_the_omp_in_use_does_not_know_is_refused_and_not_offered_again() {
    let omp = peer("live-old");
    let request = omp.request("work");
    let session = omp.session(&request);
    let can = || {
        let can = session.capabilities();
        (can.steer, can.queue, can.set_model, can.efforts.len())
    };
    let mut turn = Turn::start(&session, &request);
    turn.until("a call", |event| {
        matches!(event, RuntimeEvent::ToolProgress { .. })
    });
    assert_eq!(can(), (true, true, true, 3));
    for given in [
        session.steer("one"),
        session.queue("two"),
        session.set_model("fixture-provider/small"),
        session.set_effort("high"),
        session.steer("again"),
    ] {
        let refused = given.unwrap_err();
        assert!(refused.is_unsupported(), "{refused:?}");
        assert!(refused.message.contains("another version"), "{refused:?}");
    }
    assert_eq!(can(), (false, false, false, 0));
    std::fs::write(omp.workspace.join("go.txt"), "").unwrap();
    let (done, events) = turn.end();
    assert_eq!(done.unwrap().message.unwrap().content, "did work");
    assert!(notices(&events).is_empty(), "{events:?}");
    // It is not asked twice.
    let asked = omp.received().into_iter();
    assert_eq!(asked.filter(|line| line["type"] == "steer").count(), 1);
}
