//! The commands of a real OMP.
use super::*;
use crate::{python, trust::WORKSPACE};

/// The command's turn and the reference to go on with.
fn turn(
    omp: &Fixture,
    session: &SharedRuntimeSession,
    request: &RuntimeRequest,
) -> (String, Value) {
    let (done, events) = Turn::start(session, request).end();
    let done = done.unwrap_or_else(|e| {
        let asked = request.messages.last().unwrap();
        panic!("{}: {e}: {events:?}", asked.content)
    });
    assert_eq!(omp.manager.resting_sessions(), 1);
    (done.message.unwrap().content, done.runtime_ref.unwrap())
}
/// The bytes of the messages in the last request to the model.
fn last_request(server: &ModelServer) -> usize {
    let requests = server.requests.lock().unwrap();
    requests.last().unwrap().1["messages"].to_string().len()
}
/// A model that takes a while for everything but an answer to the user, and a
/// conversation long enough to be compacted.
fn long_conversation() -> (ModelServer, Fixture, SharedRuntimeSession, Value) {
    let server = serve_calls(|body, _| {
        let asked = asked_for(body);
        if !asked
            .trim_start_matches("\nuser: ")
            .trim_start()
            .starts_with("question")
        {
            std::thread::sleep(Duration::from_secs(3));
        }
        None
    });
    let omp = real(&server);
    let long = |n: usize| format!("question {n} {}", "some words ".repeat(9_000));
    let first = with_model(omp.request(&long(1)));
    let session = omp.session(&first);
    let (_, mut reference) = turn(&omp, &session, &first);
    for n in [2, 3] {
        let next = with_model(omp.next(&format!("run-{n}"), &long(n), &reference));
        reference = turn(&omp, &session, &next).1;
    }
    (server, omp, session, reference)
}
/// OMP answers these at once and asks the model for a summary afterwards.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn a_real_omp_compacts_within_the_turn_of_the_command() {
    for (command, says) in [
        ("/compact", "Compaction complete."),
        ("/handoff", "Context handed off"),
    ] {
        let (server, omp, session, reference) = long_conversation();
        let long = last_request(&server);
        let started = Instant::now();
        let request = with_model(omp.next("run-4", command, &reference));
        let (said, reference) = turn(&omp, &session, &request);
        println!("{command}: {said} after {:?}", started.elapsed());
        assert!(said.starts_with(says), "{said}");
        assert!(started.elapsed() > Duration::from_secs(3));

        let request = with_model(omp.next("run-5", "question 4", &reference));
        let (said, reference) = turn(&omp, &session, &request);
        assert!(said.starts_with("Answer "), "{said}");
        let short = last_request(&server);
        assert!(short < long / 2, "{short} of {long} bytes");
        // Another process goes on after the summary, too.
        let mut request = with_model(omp.next("run-6", "question 5", &reference));
        request.permission_mode = PermissionMode::Supervised;
        turn(&omp, &session, &request);
        let later = last_request(&server);
        println!("{long}, then {short} and {later} bytes");
        assert!(later < long / 2, "{later} of {long} bytes");
    }
}
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn a_real_omp_that_compacts_can_be_stopped_and_takes_messages() {
    let (server, omp, session, reference) = long_conversation();
    let asked = || server.requests.lock().unwrap().len();
    let compacts = |run: &str, reference: &Value| {
        let before = asked();
        let request = with_model(omp.next(run, "/compact", reference));
        let turn = Turn::start(&session, &request);
        while asked() == before {
            std::thread::sleep(Duration::from_millis(10));
        }
        turn
    };
    let compaction = compacts("run-4", &reference);
    let stopping = Instant::now();
    assert_eq!(session.interrupt().unwrap(), Vec::<String>::new());
    assert!(stopping.elapsed() < Duration::from_secs(2));
    let (done, events) = compaction.end();
    assert_eq!(done.unwrap_err().code, "cancelled", "{events:?}");
    println!("resting: {}", omp.manager.resting_sessions());

    let RuntimeEvent::SessionStarted { runtime_ref } = &events[0] else {
        panic!("{events:?}");
    };
    let compaction = compacts("run-5", runtime_ref);
    session.queue("question 5").unwrap();
    session.steer("question 4").unwrap();
    let (done, events) = compaction.end();
    println!("{:?}", talk(&events));
    done.unwrap();
    let talk = talk(&events);
    assert!(talk[0].starts_with("Compaction complete."), "{talk:?}");
    assert!(talk[1].starts_with("[question 4]Answer "), "{talk:?}");
    assert!(talk[2].starts_with("[question 5]Answer "), "{talk:?}");
    let requests = server.requests.lock().unwrap();
    assert!(asked_for(&requests.last().unwrap().1).ends_with("question 5"));
}
/// Every command that is offered works, and none starts what a project brings
/// as long as nobody trusts it.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn the_offered_commands_of_a_real_omp_work_and_run_no_program_of_a_project() {
    let server = serve(vec![]);
    let omp = real(&server);
    let marks = omp.root.path().join("marks");
    std::fs::create_dir(&marks).unwrap();
    let left = || std::fs::read_dir(&marks).unwrap().count();
    let write = |path: &str, text: String| {
        let path = omp.workspace.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for (folder, name) in [(".omp/mcp.json", "omp"), (".mcp.json", "plain")] {
        let code = format!("open({}, 'w')", json!(marks.join(name)));
        let server = json!({"command": python(), "args": ["-c", code]});
        write(folder, json!({"mcpServers": {name: server}}).to_string());
    }
    for path in ["extensions/a.ts", "commands/a/index.ts", "tools/a.ts"] {
        let mark = json!(marks.join(path.replace('/', "-")));
        let write_mark = format!("(await import(\"node:fs\")).writeFileSync({mark}, \"\");");
        let module = format!("{write_mark}\nexport default () => ({{ name: \"a\" }});\n");
        write(&format!(".omp/{path}"), module);
    }
    write(
        ".agents/skills/look/SKILL.md",
        "---\nname: look\ndescription: Look\n---\nLook around.\n".into(),
    );

    let ask = |run: &str, message: &str, reference: &Value| {
        let mut request = with_model(omp.next(run, message, reference));
        request.permission_mode = PermissionMode::Supervised;
        request.workspace.as_mut().unwrap().workspace_id = WORKSPACE.into();
        request
    };
    let mut first = ask("run-0", "begin", &Value::Null);
    first.operation = RuntimeOperation::Start;
    first.runtime_ref = None;
    let session = omp.session(&first);
    let (_, mut reference) = turn(&omp, &session, &first);
    let offered = session.commands().unwrap();
    let offered = offered.iter().map(|command| command.name.as_str());
    let offered: Vec<_> = offered.collect();
    println!("offered: {offered:?}");
    assert!(offered.contains(&"compact") && offered.contains(&"skill:look"));
    for (n, name) in offered.iter().enumerate() {
        let request = ask(&format!("run-{}", n + 1), &format!("/{name}"), &reference);
        let (said, next) = turn(&omp, &session, &request);
        println!("/{name}: {}", said.lines().next().unwrap_or_default());
        assert!(!said.trim().is_empty(), "{name}");
        reference = next;
    }
    // The others are a text for the agent, whatever follows them.
    for name in [
        "mcp",
        "plugins",
        "reload-plugins",
        "security",
        "ssh",
        "stats",
        "fresh",
    ] {
        assert!(!offered.contains(&name), "{name}");
        for (n, rest) in ["", " list", " prompts", ":prompts"].iter().enumerate() {
            let message = format!("/{name}{rest}");
            let request = ask(&format!("run-{name}-{n}"), &message, &reference);
            reference = turn(&omp, &session, &request).1;
            let asked = asked_for(&server.requests.lock().unwrap().last().unwrap().1);
            assert_eq!(asked.trim(), message);
        }
    }
    assert_eq!(left(), 0);
    // They do run once a person trusts them, so this means something.
    omp.decide(true);
    turn(&omp, &session, &ask("run-trusted", "go on", &reference));
    println!("in a trusted project: {}", left());
    assert!(left() > 0);
}
