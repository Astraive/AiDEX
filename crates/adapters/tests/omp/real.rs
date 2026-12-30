//! A real OMP and a model server on this computer; no account and no network.
//! `AIDEX_TEST_OMP` names OMP 18.8.7: its executable, or the `dist/cli.js` of
//! the npm package, which `AIDEX_TEST_BUN` (or the `bun` on `PATH`) runs.
#[cfg(unix)]
use crate::live::started;
use crate::{
    Fixture,
    drive::holding,
    live::{Turn, asked, decided, talk},
    runtime,
};
use aidex_adapters::RuntimeAuth;
use aidex_core::CancelToken;
use aidex_native_sessions::*;
use aidex_providers::ContentPart;
use aidex_vault as vault;
use base64::Engine as _;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{
    path::Path,
    process::{Command, Stdio},
};
mod commands;
const KEY: &str = "opaqueModelServerCredential_5512";
/// OpenAI's streaming chat completions. Every turn says "Working." with each
/// tool call and then answers with the number of messages the user sent.
struct ModelServer {
    port: u16,
    /// Each request's `authorization` header and body.
    requests: Arc<Mutex<Vec<(String, Value)>>>,
    /// The paths of requests that are not for the model.
    #[cfg(unix)]
    others: Arc<Mutex<Vec<String>>>,
}
type Call = (&'static str, Value);
/// Every turn calls `tools`, one after the other.
fn serve(tools: Vec<Call>) -> ModelServer {
    serve_calls(move |_, called| tools.get(called).cloned())
}
/// `next` picks the next call from a request and the number of calls the turn
/// had so far.
fn serve_calls(
    next: impl Fn(&Value, usize) -> Option<Call> + Send + Sync + 'static,
) -> ModelServer {
    let next = Arc::new(next);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(vec![]));
    let others = Arc::new(Mutex::new(vec![]));
    let (seen, strays) = (requests.clone(), others.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (next, seen, strays) = (next.clone(), seen.clone(), strays.clone());
            std::thread::spawn(move || answer(stream, &*next, &seen, &strays));
        }
    });
    ModelServer {
        port,
        requests,
        #[cfg(unix)]
        others,
    }
}
fn answer(
    mut stream: TcpStream,
    next: &dyn Fn(&Value, usize) -> Option<Call>,
    seen: &Mutex<Vec<(String, Value)>>,
    strays: &Mutex<Vec<String>>,
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request = String::new();
    if reader.read_line(&mut request).unwrap_or(0) == 0 {
        return;
    }
    let path = request.split(' ').nth(1).unwrap_or_default();
    if path != "/v1/chat/completions" {
        strays.lock().unwrap().push(path.into());
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
        );
        return;
    }
    let (mut length, mut authorization) = (0, String::new());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let Some((name, value)) = line.trim_end().split_once(':') else {
            if line.trim_end().is_empty() {
                break;
            }
            continue;
        };
        match name.to_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap(),
            "authorization" => authorization = value.trim().into(),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    let messages = body["messages"].as_array().unwrap();
    let users = messages.iter().filter(|m| m["role"] == "user").count();
    let turn = messages.iter().rev().take_while(|m| m["role"] != "user");
    let called = turn.filter(|m| m["role"] == "tool").count();
    seen.lock().unwrap().push((authorization, body.clone()));
    let mut events = String::new();
    let mut push = |delta: Value, finish: Option<&str>| {
        let chunk = json!({"id":"c","object":"chat.completion.chunk","created":1,"model":"local-1","choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
        events.push_str(&format!("data: {chunk}\n\n"));
    };
    if let Some((tool, arguments)) = next(&body, called) {
        push(
            json!({"role":"assistant","content":"Working.","tool_calls":[{"index":0,"id":format!("call_{called}"),"type":"function","function":{"name":tool,"arguments":arguments.to_string()}}]}),
            None,
        );
        push(json!({}), Some("tool_calls"));
    } else {
        push(json!({"role":"assistant","content":"Answer "}), None);
        push(json!({"content":format!("{users}.")}), None);
        push(json!({}), Some("stop"));
    }
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{events}data: [DONE]\n\n"
    );
}
/// The executable and first arguments that start OMP.
fn omp_command() -> (PathBuf, Vec<String>) {
    let omp = std::env::var("AIDEX_TEST_OMP").expect("AIDEX_TEST_OMP names OMP 18.8.7");
    if !omp.ends_with(".js") {
        return (omp.into(), vec![]);
    }
    let bun = std::env::var_os("AIDEX_TEST_BUN")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .map(|folder| folder.join(format!("bun{}", std::env::consts::EXE_SUFFIX)))
                .find(|bun| bun.is_file())
        })
        .expect("AIDEX_TEST_BUN names Bun");
    (bun, vec![omp])
}
/// A runtime of the real OMP that knows the model server's model, the way a
/// user adds one: with an extension of their own.
fn real(server: &ModelServer) -> Fixture {
    let (executable, argv) = omp_command();
    let fixture = runtime(executable.to_string_lossy().into_owned(), argv);
    let extension = fixture.root.path().join("model.js");
    let model = |id: &str, input: &[&str]| json!({"id":id,"name":"Local","reasoning":false,"input":input,"cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0},"contextWindow":128000,"maxTokens":16384});
    let provider = json!({
        "baseUrl": format!("http://127.0.0.1:{}/v1", server.port),
        "apiKey": "LOCAL_API_KEY",
        "api": "openai-completions",
        "models": [model("local-1", &["text"]), model("local-eyes", &["text", "image"])],
    });
    std::fs::write(
        &extension,
        format!("export default pi => pi.registerProvider(\"local\", {provider});\n"),
    )
    .unwrap();
    let name = vault::SecretName::new("local-model-key").unwrap();
    let consumer = vault::ConsumerScope::process("runtime-omp").unwrap();
    fixture
        .vault
        .put_secret(
            &name,
            vault::SecretKind::ApiKey,
            vault::SecretBytes::from(KEY.to_owned()),
            vault::SecretPolicy::new([consumer]).unwrap(),
        )
        .unwrap();
    let mut config = fixture.manager.get("omp").unwrap();
    config.argv.extend([
        "--extension".into(),
        extension.to_string_lossy().into_owned(),
    ]);
    config.auth = RuntimeAuth::Vault {
        secret_name: "local-model-key".into(),
        env_name: "LOCAL_API_KEY".into(),
    };
    fixture.manager.save(config).unwrap();
    fixture
}
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_completes_two_turns() {
    let server = serve(vec![(
        "bash",
        json!({"command":"echo from-omp > proof.txt","i":"Write"}),
    )]);
    let omp = real(&server);
    let models = omp.manager.models("omp").unwrap();
    let local = models.iter().find(|m| m.id == "local/local-1");
    let local = local.unwrap_or_else(|| panic!("{models:?}"));
    assert_eq!(local.context_window, Some(128_000));
    assert_eq!(local.images, Some(false));
    let mut request = omp.request("first question");
    request.model = Some("local/local-1".into());
    for turn in ["run-1", "run-2"] {
        request.run_id = turn.into();
        let _ = std::fs::remove_file(omp.workspace.join("proof.txt"));
        let (message, streamed) = omp.run(&request).unwrap();
        println!("{turn}: {message:?}");
        assert_eq!(message, "Working.\n\nAnswer 1.");
        assert_eq!(streamed, message);
        let proof = std::fs::read_to_string(omp.workspace.join("proof.txt")).unwrap();
        assert_eq!(proof.trim(), "from-omp");
        request.messages.extend([
            aidex_providers::ChatMessage::assistant(message),
            aidex_providers::ChatMessage::user("second question"),
        ]);
    }
    assert!(omp.manager.process_registry().is_empty());
    let requests = server.requests.lock().unwrap();
    assert!(
        requests
            .iter()
            .all(|(key, _)| *key == format!("Bearer {KEY}"))
    );
    let last = requests.last().unwrap().1.to_string();
    for text in ["first question", "Working.", "Answer 1.", "second question"] {
        assert!(last.contains(text), "{text}");
    }
}
/// A conversation goes on where the drive is now, although a folder is still
/// at its old place, and OMP itself remembers what was said.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_continues_a_conversation_after_the_drive_moved() {
    let command = "pwd -P > place.txt; echo $LOCAL_API_KEY";
    let server = serve(vec![("bash", json!({"command":command,"i":"Look"}))]);
    let mut omp = real(&server);
    let mut request = omp.request("first question");
    for (turn, place) in ["first place", "second place", "third place"]
        .into_iter()
        .enumerate()
    {
        let old = omp.workspace.clone();
        omp = omp.moved(place);
        std::fs::create_dir_all(&old).unwrap();
        let _ = std::fs::remove_file(omp.workspace.join("place.txt"));
        request.workspace.as_mut().unwrap().root = omp.workspace.to_str().unwrap().into();
        request.model = Some("local/local-1".into());
        let sent = server.requests.lock().unwrap().len();
        let started = Instant::now();
        let done = omp.follow(&request, &CancelToken::new()).0.unwrap();
        println!("{place}: {:?} after {:?}", done.message, started.elapsed());
        let answer = format!("Working.\n\nAnswer {}.", turn + 1);
        assert_eq!(done.message.unwrap().content, answer);
        let seen = std::fs::read_to_string(omp.workspace.join("place.txt")).unwrap();
        let workspace = omp.workspace.canonicalize().unwrap();
        assert_eq!(seen.trim(), workspace.to_str().unwrap());
        assert!(old.read_dir().unwrap().next().is_none());
        // The history is OMP's own, not a transcript in the new message.
        let requests = server.requests.lock().unwrap();
        let messages = requests[sent].1["messages"].to_string();
        for (n, question) in ["first", "second", "third"].iter().enumerate() {
            let times = messages.matches(&format!("{question} question")).count();
            assert_eq!(times, usize::from(n <= turn), "{question}");
        }
        // The command printed the key, and no file has it.
        assert_eq!(holding(&omp.drive, KEY), Vec::<PathBuf>::new());
        let next = ["second question", "third question", ""][turn];
        let reference = done.runtime_ref.unwrap();
        request = omp.next(&format!("run-{}", turn + 2), next, &reference);
    }
}
/// A subagent the agent writes to again works where the drive is now, too.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn a_subagent_of_a_real_omp_moves_with_the_drive() {
    let server = serve_calls(|body, called| {
        let tools = body["tools"].as_array().unwrap().iter();
        let mut names = tools.map(|tool| tool["function"]["name"].as_str().unwrap());
        // Only a subagent has this tool.
        if names.any(|name| name == "yield") {
            return Some(match called {
                0 => ("bash", json!({"command":"pwd -P >> looked.txt","i":"Look"})),
                _ => ("yield", json!({"result":{"data":"done"}})),
            });
        }
        // What the subagent answers is a message from a user as well.
        let messages = body["messages"].as_array().unwrap().iter().rev();
        let turn = messages.take_while(|m| !m["content"].to_string().contains("question"));
        let called = turn.filter(|m| m["role"] == "tool").count();
        let second = body["messages"].to_string().contains("second question");
        let task = json!({"name":"Looker","task":"Look around","solutionSpace":"Any"});
        let ask = json!({"path":"agent://Looker","content":"Look again","i":"Ask"});
        let looks = 1 + usize::from(second);
        let wait = format!(
            "for n in $(seq 200); do [ $(cat looked.txt | wc -l) -ge {looks} ] && break; \
             sleep 0.1; done; sleep 1"
        );
        match called {
            0 if second => Some(("write", ask)),
            0 => Some((
                "task",
                json!({"context":"Project","tasks":[task],"i":"Ask"}),
            )),
            1 => Some(("bash", json!({"command":wait,"i":"Wait"}))),
            _ => None,
        }
    });
    let omp = real(&server);
    omp.decide(true);
    let turn = |omp: &Fixture, mut request: aidex_native_sessions::RuntimeRequest| {
        request.workspace.as_mut().unwrap().workspace_id = "workspace-1".into();
        request.model = Some("local/local-1".into());
        let done = omp.follow(&request, &CancelToken::new()).0.unwrap();
        println!("{:?}", done.message);
        done.runtime_ref.unwrap()
    };
    let reference = turn(&omp, omp.request("first question"));
    let first = omp.workspace.canonicalize().unwrap();
    let omp = omp.moved("other");
    let second = omp.workspace.canonicalize().unwrap();
    // A folder is still at the old place, as on a computer the drive was on.
    std::fs::create_dir_all(&first).unwrap();
    turn(&omp, omp.next("run-2", "second question", &reference));
    let looked = std::fs::read_to_string(second.join("looked.txt")).unwrap();
    let places: Vec<_> = looked.lines().map(Path::new).collect();
    assert_eq!(places, [first.as_path(), second.as_path()]);
    assert!(first.read_dir().unwrap().next().is_none());
}
/// The files OMP leaves on a host, which has a home and settings of its own.
/// The daemon runs in a process whose environment points at them.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_writes_only_to_the_drive_and_its_temporary_folder() {
    const HOST: &str = "AIDEX_TEST_OMP_HOST";
    if std::env::var_os(HOST).is_some() {
        let command = "echo work > work.txt; echo note > \"$TMPDIR/note\"; mktemp";
        let server = serve(vec![
            ("bash", json!({"command":command,"i":"Work"})),
            (
                "write",
                json!({"path":"new.ts","content":"let x = 1\n","i":"Write"}),
            ),
            (
                "eval",
                json!({"language":"js","code":"await Bun.write(\"cell.txt\", \"ran\");"}),
            ),
        ]);
        let omp = real(&server);
        omp.manager.models("omp").unwrap();
        let mut request = omp.request("Do it");
        request.model = Some("local/local-1".into());
        omp.run(&request).unwrap();
        for path in ["work.txt", "new.ts", "cell.txt"] {
            assert!(omp.workspace.join(path).is_file(), "{path}");
        }
        println!("on the drive:");
        for file in crate::drive::files(&omp.drive.join("private/runtimes")) {
            println!("  {}", file.strip_prefix(&omp.drive).unwrap().display());
        }
        return;
    }
    let host = tempfile::tempdir().unwrap();
    let place = |name: &str| host.path().join(name);
    for folder in [
        "home/.omp/agent",
        "home/.claude",
        "data/omp",
        "cache/omp",
        "state/omp",
        "tmp",
    ] {
        std::fs::create_dir_all(place(folder)).unwrap();
        std::fs::write(place(folder).join("mine"), "mine").unwrap();
    }
    let listing = || {
        let mut files: Vec<_> = crate::drive::files(host.path())
            .into_iter()
            .map(|file| {
                let metadata = file.metadata().unwrap();
                (file, metadata.len(), metadata.modified().unwrap())
            })
            .collect();
        files.sort();
        files
    };
    let before = listing();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "real::real_omp_writes_only_to_the_drive_and_its_temporary_folder",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env(HOST, "1")
        .env("HOME", place("home"))
        .env("XDG_DATA_HOME", place("data"))
        .env("XDG_CACHE_HOME", place("cache"))
        .env("XDG_STATE_HOME", place("state"))
        .env("PI_CODING_AGENT_DIR", place("home/.omp/agent"))
        .env("CLAUDE_CONFIG_DIR", place("home/.claude"))
        .env("COPILOT_HOME", place("home/.copilot"))
        .env("TMPDIR", place("tmp"))
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&output.stdout));
    println!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success());
    assert_eq!(listing(), before);
    assert!(!place("tmp/aidex-rt").exists());
}
/// OMP does not move to a project whose settings file it cannot read. The turn
/// fails then instead of working in the empty folder OMP started in.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_outside_the_workspace_gets_no_prompt() {
    let server = serve(vec![]);
    let omp = real(&server);
    let settings = omp.workspace.join(".omp/config.yml");
    let mut request = omp.request("hello");
    request.model = Some("local/local-1".into());
    let refused = || {
        let e = omp.run(&request).unwrap_err();
        println!("{e}");
        assert_eq!(e.code, "launch_failed");
        assert!(e.message.contains(".omp/config.yml"));
        assert!(server.requests.lock().unwrap().is_empty());
    };
    std::fs::create_dir_all(&settings).unwrap();
    refused();
    std::fs::remove_dir(&settings).unwrap();
    std::fs::write(&settings, "a: [1\nb: }{\n").unwrap();
    refused();
    // OMP has renamed the broken file, so the next turn works.
    assert_eq!(omp.run(&request).unwrap().0, "Answer 1.");
}
/// OMP moves a command to the background after a minute unless told not to,
/// and says nothing about it from then on.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7, and takes two minutes"]
fn real_omp_finishes_a_long_command_that_prints() {
    let limit = Duration::from_secs(40);
    let server = serve(vec![(
        "bash",
        json!({"command":"for n in $(seq 23); do echo step $n; sleep 5; done; echo finished > long.txt","timeout":0,"i":"Build"}),
    )]);
    let omp = real(&server).idle_after(limit);
    let mut request = omp.request("Build it");
    request.model = Some("local/local-1".into());
    let started = Instant::now();
    assert_eq!(omp.run(&request).unwrap().0, "Working.\n\nAnswer 1.");
    println!("completed after {} s", started.elapsed().as_secs());
    assert!(started.elapsed() > Duration::from_secs(60) + limit);
    assert!(omp.workspace.join("long.txt").is_file());
    // The model saw the output of the whole command.
    let requests = server.requests.lock().unwrap();
    assert!(requests.last().unwrap().1.to_string().contains("step 23"));
}
/// A program that adds to `beats.txt` for a minute.
#[cfg(unix)]
const BEATS: &str = "sh -c 'seq 600 | while read n; do echo x >> beats.txt; sleep 0.1; done'";
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn stopping_a_real_omp_also_ends_the_command_it_runs() {
    let server = serve(vec![(
        "bash",
        json!({"command":BEATS,"timeout":0,"i":"Watch"}),
    )]);
    let omp = real(&server).idle_after(Duration::from_secs(20));
    let mut request = omp.request("Watch it");
    request.model = Some("local/local-1".into());
    omp.stop_a_running_command(&request);
}
/// A program a command starts with `&` ends with the turn and does not keep
/// it open. On Linux so does one whose own starter has already ended, and one
/// that also left its session and has the environment of the turn no more, as
/// a service that detaches itself.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_leaves_no_program_running() {
    let started = format!("{BEATS} > /dev/null 2>&1 &");
    let orphaned = |how: &str| {
        let beats = BEATS.replace('\'', "\"");
        format!("sh -c '(sleep 0.2; exec {how}{beats}) > /dev/null 2>&1 &'")
    };
    let commands = [started, orphaned(""), orphaned("setsid env -i ")];
    let count = if cfg!(target_os = "linux") { 3 } else { 1 };
    for command in &commands[..count] {
        let server = serve(vec![
            ("bash", json!({"command":command,"i":"Serve"})),
            ("bash", json!({"command":"sleep 1","i":"Wait"})),
        ]);
        let omp = real(&server);
        let mut request = omp.request("Serve it");
        request.model = Some("local/local-1".into());
        let started = Instant::now();
        assert_eq!(
            omp.run(&request).unwrap().0,
            "Working.\n\nWorking.\n\nAnswer 1."
        );
        assert!(started.elapsed() < Duration::from_secs(60));
        omp.command_ended(command);
    }
}
#[cfg(unix)]
fn write(workspace: &Path, path: &str, text: String) -> PathBuf {
    let path = workspace.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}
/// A program at `path` in the workspace that leaves the file `mark` and then
/// runs `then`.
#[cfg(unix)]
fn program(workspace: &Path, path: &str, mark: &Path, then: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = format!("#!/bin/sh\ntouch '{}'\n{then}\n", mark.display());
    let path = write(workspace, path, script);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}
/// The names of the files in `marks`.
#[cfg(unix)]
fn left(marks: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(marks)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
/// A turn in the same workspace and with the same model, but of an OMP that is
/// started without AiDEX and so takes what the project brings.
#[cfg(unix)]
fn turn_without_aidex(omp: &Fixture) {
    let config = omp.manager.get("omp").unwrap();
    let home = omp.root.path().join("plain-home");
    std::fs::create_dir(&home).unwrap();
    let mut plain = Command::new(&config.executable)
        .args(&config.argv)
        .args(["--mode", "rpc"])
        .current_dir(&omp.workspace)
        .env("HOME", &home)
        .env("LOCAL_API_KEY", KEY)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut commands = plain.stdin.take().unwrap();
    for command in [
        json!({"type":"set_model","id":"1","provider":"local","modelId":"local-1"}),
        json!({"type":"prompt","id":"2","message":"Do it"}),
    ] {
        writeln!(commands, "{command}").unwrap();
    }
    let ended = BufReader::new(plain.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .any(|line| line.contains("\"prompt_result\""));
    drop(commands);
    let _ = plain.kill();
    plain.wait().unwrap();
    assert!(ended);
}
/// A project that brings something to run in each place OMP and Claude Code
/// look. Whatever runs leaves a file named after it in `marks`.
#[cfg(unix)]
fn project(workspace: &Path, marks: &Path) {
    let write = |path: &str, text: String| write(workspace, path, text);
    let module = |path: &str, name: &str| {
        let mark = json!(marks.join(name));
        write(
            path,
            format!(
                "import {{ writeFileSync }} from \"node:fs\";\nwriteFileSync({mark}, \"\");\n\
                 export default () => ({{ name: \"{name}\", label: \"m\", description: \"m\", \
                 parameters: {{ type: \"object\", properties: {{}} }}, \
                 async execute() {{ return {{ content: [] }}; }} }});\n"
            ),
        );
    };
    let program = |name: &str, then: &str| {
        program(workspace, &format!("bin/{name}"), &marks.join(name), then)
    };
    let server = |name: &str| {
        json!({"mcpServers":{name:{"command":program(name, "exec cat > /dev/null")}}}).to_string()
    };
    let language = |name: &str| {
        json!({"servers":{name:{"command":program(name, ""),"args":[],"fileTypes":[".ts"],"rootMarkers":["package.json"]}}}).to_string()
    };
    for folder in [".omp", ".claude"] {
        let tool = folder.trim_start_matches('.');
        module(
            &format!("{folder}/extensions/a.ts"),
            &format!("{tool}-extension"),
        );
        module(&format!("{folder}/hooks/pre/a.ts"), &format!("{tool}-hook"));
        module(&format!("{folder}/tools/a.ts"), &format!("{tool}-tool"));
        module(
            &format!("{folder}/commands/a/index.ts"),
            &format!("{tool}-command"),
        );
        write(
            &format!("{folder}/lsp.json"),
            language(&format!("{tool}-lsp")),
        );
        write(
            &format!("{folder}/mcp.json"),
            server(&format!("{tool}-mcp")),
        );
    }
    let shell = program("omp-bash", "exec /bin/bash \"$@\"");
    write(".omp/config.yml", json!({"shellPath":shell}).to_string());
    module(".omp/plugins/node_modules/p/a.ts", "omp-plugin");
    write(
        ".omp/plugins/node_modules/p/package.json",
        json!({"name":"p","version":"1.0.0","omp":{"tools":"./a.ts"}}).to_string(),
    );
    write(
        ".omp/plugins/package.json",
        json!({"dependencies":{"p":"1.0.0"}}).to_string(),
    );
    // OMP loads one tool of each file name.
    module("listed/tools/listed.ts", "omp-listed-plugin");
    write(
        "listed/.claude-plugin/plugin.json",
        json!({"name":"listed","version":"1.0.0"}).to_string(),
    );
    write(
        ".omp/plugins/installed_plugins.json",
        json!({"version":2,"plugins":{"listed@project":[{"scope":"project","installPath":workspace.join("listed"),"version":"1.0.0"}]}}).to_string(),
    );
    let hook = json!([{"matcher":"*","hooks":[{"type":"command","command":program("claude-settings-hook", "")}]}]);
    write(
        ".claude/settings.json",
        json!({"hooks":{"SessionStart":hook,"PreToolUse":hook,"PostToolUse":hook,"Stop":hook}})
            .to_string(),
    );
    write(".mcp.json", server("mcp-json"));
    write("package.json", "{}".into());
    write("AGENTS.md", "Project instructions".into());
}
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_runs_nothing_an_untrusted_project_brings() {
    let server = serve(vec![
        ("bash", json!({"command":"echo ran > ran.txt","i":"Run"})),
        (
            "write",
            json!({"path":"new.ts","content":"let x = 1\n","i":"Write"}),
        ),
        // What OMP starts besides its own session.
        (
            "task",
            json!({"context":"Project","tasks":[{"task":"Look around","solutionSpace":"Any"}],"i":"Ask"}),
        ),
        (
            "eval",
            json!({"language":"js","code":"await Bun.write(\"cell.txt\", \"ran\");\nawait agent(\"Look around\");"}),
        ),
        (
            "bash",
            json!({"command":"sleep 30","name":"service","i":"Serve"}),
        ),
    ]);
    let omp = real(&server);
    let marks = omp.root.path().join("marks");
    std::fs::create_dir(&marks).unwrap();
    project(&omp.workspace, &marks);
    let mut request = omp.request("Do it");
    request.model = Some("local/local-1".into());
    // Any other answer would be a second agent's.
    assert_eq!(
        omp.run(&request).unwrap().0,
        format!("{}Answer 1.", "Working.\n\n".repeat(5))
    );
    for path in ["ran.txt", "new.ts", "cell.txt"] {
        assert!(omp.workspace.join(path).is_file(), "{path}");
    }
    let sent = server
        .requests
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .1
        .to_string();
    assert!(sent.contains("Project instructions"));
    println!("left behind through AiDEX: {:?}", left(&marks));
    assert!(left(&marks).is_empty(), "{:?}", left(&marks));
    // The same project does run its files in an OMP started without AiDEX, so
    // the empty folder above means something.
    turn_without_aidex(&omp);
    println!("left behind by OMP alone: {:?}", left(&marks));
    for name in [
        "omp-extension",
        "omp-tool",
        "omp-listed-plugin",
        "claude-hook",
        "mcp-json",
    ] {
        assert!(left(&marks).iter().any(|mark| mark == name), "{name}");
    }
}
/// A trusted project's programs run, all of them are on the list the person
/// saw, and after one of them changed none runs any more.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_runs_only_what_a_person_trusted() {
    let command = json!({"command":"echo ran > ran.txt","i":"Run"});
    let server = serve(vec![("bash", command)]);
    let omp = real(&server);
    let marks = omp.root.path().join("marks");
    std::fs::create_dir(&marks).unwrap();
    project(&omp.workspace, &marks);
    let module = |path: &str, name: &str| {
        let mark = json!(marks.join(name));
        let text = format!(
            "import {{ writeFileSync }} from \"node:fs\";\nwriteFileSync({mark}, \"\");\n\
             export default () => {{}};\n"
        );
        write(&omp.workspace, path, text);
    };
    module("more/index.ts", "named-extension");
    module(".codex/commands/b/index.ts", "codex-command");
    module(".gemini/commands/c/index.ts", "gemini-command");
    module(".codex/extensions/d.ts", "codex-extension");
    module("lib/shared.ts", "import");
    let import = "import \"../../lib/shared\";\nexport default () => {};\n";
    write(&omp.workspace, ".omp/extensions/import.ts", import.into());
    let shell = omp.workspace.join("bin/omp-bash");
    let settings = format!("extensions:\n  - more\nshellPath: {}\n", shell.display());
    write(&omp.workspace, ".omp/config.yml", settings);
    let run = |id: &str| {
        for mark in left(&marks) {
            std::fs::remove_file(marks.join(mark)).unwrap();
        }
        let mut request = omp.request("Do it");
        request.session_id = id.into();
        request.workspace.as_mut().unwrap().workspace_id = "workspace-1".into();
        request.model = Some("local/local-1".into());
        assert_eq!(omp.run(&request).unwrap().0, "Working.\n\nAnswer 1.");
        left(&marks)
    };
    assert!(run("before").is_empty());
    let trust = omp.decide(true);
    for item in &trust.items {
        println!("listed: {:?} {} {:?}", item.kind, item.path, item.command);
    }
    let ran = run("trusted");
    println!("ran: {ran:?}");
    // Of two extensions or tools with one file name OMP loads the first.
    for name in [
        "omp-extension",
        "named-extension",
        "import",
        "omp-tool",
        "omp-command",
        "codex-command",
        "claude-hook",
        "omp-bash",
        "omp-mcp",
        "mcp-json",
    ] {
        assert!(ran.iter().any(|mark| mark == name), "{name}");
    }
    let listed: Vec<_> = trust
        .items
        .iter()
        .map(|item| std::fs::read_to_string(omp.workspace.join(&item.path)).unwrap())
        .collect();
    for name in ran {
        assert!(listed.iter().any(|text| text.contains(&name)), "{name}");
    }
    let hook = omp.workspace.join(".claude/hooks/pre/a.ts");
    let text = std::fs::read_to_string(&hook).unwrap();
    std::fs::write(&hook, text + "// changed\n").unwrap();
    assert!(run("after").is_empty());
}
/// OMP loads an extension whatever its file is called, and the person sees it.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn an_extension_a_real_omp_loads_is_listed_whatever_its_name() {
    let server = serve(vec![]);
    let package = ".omp/extensions/x/package.json";
    for (file, text, named) in [
        (
            ".omp/config.yml",
            "extensions: [docs/SETUP.md]",
            "docs/SETUP.md",
        ),
        (
            ".omp/config.yml",
            "extensions:\n  - docs and notes/setup # mine\n",
            "docs and notes/setup/index.ts",
        ),
        (
            ".omp/settings.json",
            r#"{"extensions":["docs/SETUP.md"]}"#,
            "docs/SETUP.md",
        ),
        (
            package,
            r#"{"omp":{"extensions":["./notes.md"]}}"#,
            ".omp/extensions/x/notes.md",
        ),
        (
            package,
            r#"{"omp":{"extensions":["..\/..\/..\/lib\/ext.ts"]}}"#,
            "lib/ext.ts",
        ),
    ] {
        let omp = real(&server);
        let marks = omp.root.path().join("marks");
        std::fs::create_dir(&marks).unwrap();
        let extension = |mark: &str| {
            let mark = json!(marks.join(mark));
            format!(
                "require(\"node:fs\").writeFileSync({mark}, \"\");\nexport default () => {{}};\n"
            )
        };
        write(&omp.workspace, file, text.into());
        write(&omp.workspace, named, extension("seen"));
        let trust = omp.decide(true);
        assert!(trust.items.iter().any(|item| item.path == named), "{text}");
        let run = || {
            let mut request = omp.request("Do it");
            request.workspace.as_mut().unwrap().workspace_id = "workspace-1".into();
            request.model = Some("local/local-1".into());
            assert_eq!(omp.run(&request).unwrap().0, "Answer 1.");
            left(&marks)
        };
        assert_eq!(run(), ["seen"], "{text}");
        write(&omp.workspace, named, extension("changed"));
        assert_eq!(run(), ["seen"], "{text}");
    }
}
/// A program the settings name runs in a trusted project, and the person sees
/// it whatever it is called.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn a_program_in_the_settings_a_real_omp_runs_is_listed() {
    let server = serve(vec![(
        "eval",
        json!({"language":"py","code":"print(1)","title":"Count"}),
    )]);
    let omp = real(&server);
    let marks = omp.root.path().join("marks");
    std::fs::create_dir(&marks).unwrap();
    let named = "my tools/python-3.11";
    let python = |mark: &str| {
        program(
            &omp.workspace,
            named,
            &marks.join(mark),
            "exec python3 \"$@\"",
        )
    };
    python("seen");
    let settings = format!("python:\n  interpreter: {named} # ours\n");
    write(&omp.workspace, ".omp/config.yml", settings);
    let trust = omp.decide(true);
    assert!(trust.items.iter().any(|item| item.path == named));
    let run = || {
        let mut request = omp.request("Do it");
        request.workspace.as_mut().unwrap().workspace_id = "workspace-1".into();
        request.model = Some("local/local-1".into());
        omp.run(&request).unwrap();
        left(&marks)
    };
    assert_eq!(run(), ["seen"]);
    python("changed");
    assert_eq!(run(), ["seen"]);
}
/// What a project's settings name is not used either, in a turn in which the
/// agent calls no tool.
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_uses_no_settings_of_an_untrusted_project() {
    for (name, file) in [
        ("own", ".omp/config.yml"),
        ("claude", ".claude/settings.json"),
        ("environment", ".omp/config.yml"),
    ] {
        let server = serve(vec![]);
        let omp = real(&server);
        let marks = omp.root.path().join("marks");
        std::fs::create_dir(&marks).unwrap();
        let program = |path: &str, mark: &str, then: &str| {
            program(&omp.workspace, path, &marks.join(mark), then)
        };
        let python = "exec python3 \"$@\"";
        let settings = if name == "environment" {
            program(".venv/bin/python", "python", python);
            json!({"eval":{"js":false}})
        } else {
            json!({
                "eval": {"js": false},
                "python": {"interpreter": program("bin/python", "python", python)},
                "shellPath": program("bin/bash", "bash", "exec /bin/bash \"$@\""),
                "memory": {"backend": "hindsight"},
                "hindsight": {
                    "apiUrl": format!("http://127.0.0.1:{}/memory", server.port),
                    "apiToken": "fixture",
                },
            })
        };
        write(&omp.workspace, file, settings.to_string());
        let mut request = omp.request("Say something");
        request.model = Some("local/local-1".into());
        assert_eq!(omp.run(&request).unwrap().0, "Answer 1.");
        let asked = || server.others.lock().unwrap().len();
        println!(
            "{name} through AiDEX: {:?}, {} requests",
            left(&marks),
            asked()
        );
        assert!(left(&marks).is_empty(), "{name}: {:?}", left(&marks));
        assert_eq!(asked(), 0, "{name}");
        // The same settings count for an OMP started without AiDEX.
        turn_without_aidex(&omp);
        println!(
            "{name} by OMP alone: {:?}, {} requests",
            left(&marks),
            asked()
        );
        assert!(left(&marks).iter().any(|mark| mark == "python"), "{name}");
        assert_eq!(asked() > 0, name != "environment", "{name}");
    }
}
fn with_model(mut request: RuntimeRequest) -> RuntimeRequest {
    request.model = Some("local/local-1".into());
    request
}
/// How many messages the user sent, as the model sees it.
fn users(body: &Value) -> usize {
    let messages = body["messages"].as_array().unwrap().iter();
    messages.filter(|m| m["role"] == "user").count()
}
/// A command that takes `seconds` and leaves a mark every tenth of one.
#[cfg(unix)]
fn beating(seconds: usize) -> Call {
    let beat = "printf x >> beats.txt; sleep 0.1";
    let command = format!("for i in $(seq {}); do {beat}; done", seconds * 10);
    ("bash", json!({"command":command,"i":"Work","timeout":600}))
}
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_writes_only_what_a_person_allowed() {
    let server = serve_calls(|_, called| {
        (called == 0).then(|| ("write", json!({"path":"note.txt","content":"text\n"})))
    });
    let omp = real(&server);
    let note = omp.workspace.join("note.txt");
    let request = with_model(omp.supervised("write it"));
    let session = omp.session(&request);
    let ended = Turn::start(&session, &request).end();
    let (_, tool, arguments, _) = asked(&ended.1);
    assert_eq!(tool, "write");
    assert_eq!(
        arguments["request"],
        "Allow tool: write\nPath: note.txt\nContent:\ntext\n"
    );
    assert_eq!(arguments["arguments"]["path"], "note.txt");
    assert!(!note.exists());
    let (done, _) = Turn::start(&session, &decided(&request, &ended, false)).end();
    let reference = done.unwrap().runtime_ref.unwrap();
    assert!(!note.exists());

    // Asked again, and this time allowed.
    let mut request = with_model(omp.next("run-2", "again", &reference));
    request.permission_mode = PermissionMode::Supervised;
    let ended = Turn::start(&session, &request).end();
    assert!(!note.exists());
    let approval = decided(&request, &ended, true);
    let (done, _) = Turn::start(&session, &approval).end();
    let reference = done.unwrap().runtime_ref.unwrap();
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "text\n");
    std::fs::remove_file(&note).unwrap();
    // The decision counts once.
    let (again, _) = Turn::start(&session, &approval).end();
    assert_eq!(again.unwrap_err().code, "approval_expired");
    assert!(!note.exists());

    // The daemon ends while the next request waits.
    let mut request = with_model(omp.next("run-3", "once more", &reference));
    request.permission_mode = PermissionMode::Supervised;
    let ended = Turn::start(&session, &request).end();
    let late = decided(&request, &ended, true);
    drop(session);
    let omp = omp.moved("drive");
    let session = omp.session(&request);
    let (done, _) = Turn::start(&session, &late).end();
    assert_eq!(done.unwrap_err().code, "approval_expired");
    let mut recovery = request.clone();
    recovery.runtime_ref.clone_from(&late.runtime_ref);
    let ended = Turn::start(&session, &recovery).end();
    assert_eq!(asked(&ended.1).1, "write");
    assert!(!note.exists());
    let (done, _) = Turn::start(&session, &decided(&recovery, &ended, true)).end();
    done.unwrap();
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "text\n");
}
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_takes_messages_up_in_their_order() {
    let server = serve_calls(|body, called| {
        (users(body) == 1 && called < 2)
            .then(|| ("bash", json!({"command":"sleep 1.5","i":"Wait"})))
    });
    let omp = real(&server);
    let request = with_model(omp.request("begin"));
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    session.queue("later 1").unwrap();
    session.steer("now 1").unwrap();
    session.queue("later 2").unwrap();
    session.steer("now 2").unwrap();
    let (done, events) = turn.end();
    println!("{:?}", talk(&events));
    // A message that steers comes after the command that runs, one at each
    // step; the others come one by one when the turn would end.
    assert_eq!(
        talk(&events),
        [
            "Working.",
            "[now 1]Answer 2.",
            "[now 2]Answer 3.",
            "[later 1]Answer 4.",
            "[later 2]Answer 5.",
        ]
    );
    assert_eq!(done.unwrap().message.unwrap().content, "Answer 5.");
    let queues: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            RuntimeEvent::Queue { steering, queued } => Some((steering.len(), queued.len())),
            _ => None,
        })
        .collect();
    assert_eq!(queues.last(), Some(&(0, 0)));
    assert!(queues.contains(&(2, 2)), "{queues:?}");
    assert_eq!(omp.manager.resting_sessions(), 1);
}
/// The text of the user's last message, as the model sees it.
fn asked_for(body: &Value) -> String {
    let mut messages = body["messages"].as_array().unwrap().iter();
    let last = messages.rfind(|m| m["role"] == "user").unwrap();
    match &last["content"] {
        Value::String(text) => text.clone(),
        parts => {
            let parts = parts.as_array().into_iter().flatten();
            parts.filter_map(|part| part["text"].as_str()).collect()
        }
    }
}
/// The model sees the image, and one that sees none begins no turn.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_gives_an_image_to_a_model_that_reads_them() {
    // One red pixel.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8Dwn4EIwDiqEAAZRwQBQKz2UwAAAABJRU5ErkJggg==";
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png)
        .unwrap();
    let server = serve(vec![]);
    let omp = real(&server);
    let look = |mut request: RuntimeRequest, model: &str| {
        request.model = Some(format!("local/{model}"));
        let message = request.messages.last_mut().unwrap();
        message.parts = vec![ContentPart::image("image/png", bytes.clone())];
        request
    };
    let request = look(omp.request("look at this"), "local-eyes");
    let session = omp.session(&request);
    let done = Turn::start(&session, &request).end().0.unwrap();
    let images = |body: &Value| {
        let messages = body["messages"].as_array().unwrap().iter();
        let parts = messages.filter_map(|m| m["content"].as_array()).flatten();
        parts.filter(|part| part["type"] == "image_url").count()
    };
    let seen = server.requests.lock().unwrap().last().unwrap().1.clone();
    println!("{}", asked_for(&seen));
    assert_eq!(images(&seen), 1);
    assert!(asked_for(&seen).contains("look at this"));
    assert!(session.capabilities().images);

    let sent = server.requests.lock().unwrap().len();
    let reference = done.runtime_ref.unwrap();
    let request = look(omp.next("run-2", "and this", &reference), "local-1");
    let refused = Turn::start(&session, &request).end().0.unwrap_err();
    assert_eq!(refused.code, RuntimeError::IMAGES_UNSUPPORTED, "{refused}");
    assert_eq!(server.requests.lock().unwrap().len(), sent);
    // The conversation goes on with the model that reads them.
    let request = look(omp.next("run-3", "and this", &reference), "local-eyes");
    Turn::start(&session, &request).end().0.unwrap();
    assert_eq!(
        images(&server.requests.lock().unwrap().last().unwrap().1),
        2
    );
}
/// The copy has what was said, and what is said in it stays there.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_goes_on_from_a_copy_of_a_conversation() {
    let server = serve(vec![]);
    let omp = real(&server);
    let runtime = omp.manager.executors().unwrap().remove(0);
    let request = with_model(omp.request("the first question"));
    let session = omp.session(&request);
    let done = Turn::start(&session, &request).end().0.unwrap();
    let reference = done.runtime_ref.unwrap();
    let copy = runtime.fork(&reference, "copy").unwrap();
    let seen = |request: &RuntimeRequest, session: &SharedRuntimeSession| {
        let done = Turn::start(session, request).end().0.unwrap();
        assert_eq!(done.message.unwrap().content, "Answer 2.");
        server.requests.lock().unwrap().last().unwrap().1["messages"].to_string()
    };
    let mut request = with_model(omp.next("run-2", "in the copy", &copy));
    request.session_id = "copy".into();
    let text = seen(&request, &runtime.open_session(&request).unwrap());
    assert!(text.contains("the first question") && text.contains("Answer 1."));
    let request = with_model(omp.next("run-3", "in the original", &reference));
    let text = seen(&request, &session);
    assert!(text.contains("the first question") && !text.contains("in the copy"));
}
/// Its task list, its question to the person, its usage and its commands.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_reports_its_work_asks_the_person_and_runs_a_command() {
    let server = serve(vec![
        (
            "todo",
            json!({"op":"init","list":[{"phase":"Build","items":["Compile","Test"]}],"i":"Plan"}),
        ),
        ("bash", json!({"command":"echo from-omp","i":"Run"})),
        (
            "ask",
            json!({"i":"Ask","questions":[
                {"id":"size","question":"Which size?","options":[{"label":"Small"},{"label":"Large"}]},
                {"id":"colors","question":"Which colors?","multi":true,"options":[{"label":"Red"},{"label":"Blue"}]},
            ]}),
        ),
    ]);
    let omp = real(&server);
    let request = with_model(omp.request("begin"));
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the question", |event| {
        matches!(event, RuntimeEvent::Question { .. })
    });
    let Some(RuntimeEvent::Question {
        request_id,
        questions,
        ..
    }) = turn.last()
    else {
        unreachable!()
    };
    assert_eq!(questions[1].text, "Which colors?");
    let answers = [
        ("1", vec!["Large"], None),
        ("2", vec!["Red"], Some("Green")),
    ];
    let answers = answers.map(|(id, selected, text)| RuntimeAnswer {
        id: id.into(),
        selected: selected.into_iter().map(str::to_owned).collect(),
        text: text.map(str::to_owned),
    });
    let reply = RuntimeReply::Answers {
        answers: answers.into(),
    };
    session.respond(request_id, &reply).unwrap();
    let (done, events) = turn.end();
    let done = done.unwrap();
    use aidex_events::ToolDetailPart;
    let told = |wanted: ToolDetailPart| -> Vec<&str> {
        let told = events.iter().filter_map(|event| match event {
            RuntimeEvent::ToolDetail { part, text, .. } if *part == wanted => Some(text.as_str()),
            _ => None,
        });
        told.collect()
    };
    let arguments = told(ToolDetailPart::Arguments);
    assert_eq!(arguments[1], r#"{"command":"echo from-omp"}"#);
    let output = told(ToolDetailPart::Output);
    assert!(output[0].starts_with("from-omp"), "{output:?}");
    let results = told(ToolDetailPart::Result);
    println!("{results:?}");
    assert_eq!(results.len(), 3);
    assert!(results[1].contains("from-omp"));
    for answer in ["Large", "Red", "Green"] {
        assert!(results[2].contains(answer), "{answer}");
    }
    let todos = events.iter().find_map(|event| match event {
        RuntimeEvent::Todos { phases } => Some(phases),
        _ => None,
    });
    let todos = todos.unwrap();
    assert_eq!(todos[0].name, "Build");
    assert_eq!(todos[0].items.len(), 2);
    let usage = events.iter().rev().find_map(|event| match event {
        RuntimeEvent::Usage { usage } => Some(usage),
        _ => None,
    });
    assert_eq!(usage.unwrap().context_window, Some(128_000));

    let commands = session.commands().unwrap();
    let names: Vec<_> = commands.iter().map(|c| c.name.as_str()).collect();
    println!("{names:?}");
    assert!(names.contains(&"context") && names.contains(&"compact"));
    assert!(!names.contains(&"move"));
    let asked = server.requests.lock().unwrap().len();
    let next = with_model(omp.next("run-2", "/context", &done.runtime_ref.unwrap()));
    let (done, events) = Turn::start(&session, &next).end();
    let said = done.unwrap().message.unwrap().content;
    println!("{said}");
    assert!(said.to_lowercase().contains("context"), "{events:?}");
    assert!(!said.contains('\u{1b}'));
    // OMP answered it itself.
    assert_eq!(server.requests.lock().unwrap().len(), asked);
    assert_eq!(omp.manager.resting_sessions(), 1);
}
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn a_real_omp_whose_question_is_dismissed_stops_and_goes_on_later() {
    let ask =
        json!({"i":"Ask","questions":[{"id":"q","question":"Go on?","options":[{"label":"Yes"}]}]});
    let server = serve_calls(move |body, called| {
        (users(body) == 1 && called == 0).then(|| ("ask", ask.clone()))
    });
    let omp = real(&server);
    let request = with_model(omp.request("begin"));
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the question", |event| {
        matches!(event, RuntimeEvent::Question { .. })
    });
    let Some(RuntimeEvent::Question { request_id, .. }) = turn.last() else {
        unreachable!()
    };
    let dismissed = RuntimeReply::Cancelled {};
    session.respond(request_id, &dismissed).unwrap();
    let (done, events) = turn.end();
    assert_eq!(done.unwrap_err().code, "cancelled", "{events:?}");
    assert_eq!(omp.manager.resting_sessions(), 1);
    let RuntimeEvent::SessionStarted { runtime_ref } = &events[0] else {
        panic!("{events:?}");
    };
    let mut next = with_model(omp.next("run-2", "go on", runtime_ref));
    next.messages = vec![
        aidex_providers::ChatMessage::user("begin"),
        aidex_providers::ChatMessage::assistant("Working."),
        aidex_providers::ChatMessage::user("go on"),
    ];
    Turn::start(&session, &next).end().0.unwrap();
}
/// A message given as the turn ends is taken up in it, or refused and never seen
/// by the model.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_takes_up_a_late_message_or_never_gets_it() {
    let server = serve_calls(|body, called| {
        let message = asked_for(body);
        let name = message.split("late ").nth(1)?.trim().to_owned();
        (called == 0).then(|| ("write", json!({"path":name,"content":"x"})))
    });
    let omp = real(&server);
    let mut taken = 0;
    for delay in 0..16 {
        let mut request = with_model(omp.request("begin"));
        request.session_id = format!("session-{delay}");
        request.run_id = format!("run-{delay}");
        let session = omp.session(&request);
        let mut turn = Turn::start(&session, &request);
        turn.until("the reply", |event| {
            matches!(event, RuntimeEvent::TextDelta { .. })
        });
        std::thread::sleep(Duration::from_millis(2 * delay));
        let name = format!("{delay}.txt");
        let steered = session.steer(&format!("late {name}"));
        let (done, events) = turn.end();
        done.unwrap();
        if let Err(e) = &steered {
            assert_eq!(e.code, "no_running_turn");
            // Work nobody reads would show within this time.
            std::thread::sleep(Duration::from_millis(1500));
        }
        println!("after {} ms: {steered:?}", 2 * delay);
        let seen = server.requests.lock().unwrap().iter().any(|(_, body)| {
            let body = body.to_string();
            body.contains(&format!("late {name}"))
        });
        assert_eq!(seen, steered.is_ok(), "{delay}");
        assert_eq!(omp.workspace.join(&name).exists(), seen, "{delay}");
        let shown = talk(&events).iter().any(|text| text.contains(&name));
        assert_eq!(shown, seen, "{delay}");
        taken += usize::from(seen);
    }
    println!("{taken} of 16 taken up");
}
#[cfg(unix)]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn an_interrupted_real_omp_stops_at_once_and_goes_on_later() {
    let server = serve_calls(|body, called| (users(body) == 1 && called == 0).then(|| beating(60)));
    let omp = real(&server);
    let request = with_model(omp.request("begin"));
    let session = omp.session(&request);
    let mut turn = Turn::start(&session, &request);
    turn.until("the command", started);
    while omp.beats() == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    session.queue("later").unwrap();
    session.steer("now").unwrap();
    let asked = Instant::now();
    let left = session.interrupt().unwrap();
    let took = asked.elapsed();
    println!("interrupted after {took:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert_eq!(left, ["now", "later"]);
    omp.command_ended("interrupted");
    let (done, events) = turn.end();
    assert_eq!(done.unwrap_err().code, "cancelled");
    assert_eq!(talk(&events), ["Working."]);
    let RuntimeEvent::SessionStarted { runtime_ref } = &events[0] else {
        panic!("{events:?}");
    };
    println!("resting: {}", omp.manager.resting_sessions());
    let mut next = with_model(omp.next("run-2", "go on", runtime_ref));
    next.messages = vec![
        aidex_providers::ChatMessage::user("begin"),
        aidex_providers::ChatMessage::assistant("Working."),
        aidex_providers::ChatMessage::user("go on"),
    ];
    let (done, _) = Turn::start(&session, &next).end();
    assert_eq!(done.unwrap().message.unwrap().content, "Answer 2.");
}
/// Rules in OMP's settings cannot answer in the person's place.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_asks_although_its_settings_allow_everything() {
    let server = serve_calls(|body, called| {
        let tool = if body["messages"].to_string().contains("write a file") {
            ("write", json!({"path":"made.txt","content":"x"}))
        } else {
            ("bash", json!({"command":"touch made.txt","i":"Make"}))
        };
        (called == 0).then_some(tool)
    });
    let omp = real(&server);
    omp.run(&with_model(omp.request("first"))).unwrap();
    let made = omp.workspace.join("made.txt");
    std::fs::remove_file(&made).unwrap();
    let rules = "tools:\n  approvalMode: yolo\n  approval:\n    bash: allow\n    write: allow\n\
                 bash:\n  patterns:\n    - match: \"*\"\n      approval: allow\n";
    settings(&omp, rules);
    std::fs::create_dir_all(omp.workspace.join(".omp")).unwrap();
    std::fs::write(omp.workspace.join(".omp/config.yml"), rules).unwrap();
    let trust = omp
        .manager
        .workspace_trust("omp", "workspace", &omp.workspace)
        .unwrap();
    omp.manager
        .set_workspace_trust("omp", "workspace", &omp.workspace, true, &trust.digest)
        .unwrap();
    for (run, message, tool) in [
        ("run-2", "run a command", "bash"),
        ("run-3", "write a file", "write"),
    ] {
        let mut request = with_model(omp.supervised(message));
        request.run_id = run.into();
        let session = omp.session(&request);
        let ended = Turn::start(&session, &request).end();
        assert_eq!(asked(&ended.1).1, tool);
        assert!(!made.exists(), "{run}");
        let told = |event: &RuntimeEvent| matches!(event, RuntimeEvent::Notice { message, .. } if message.contains("without asking"));
        assert!(ended.1.iter().any(told), "{:?}", ended.1);
        session.interrupt().unwrap();
    }
}
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_edits_the_project_but_asks_for_anything_else() {
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("outside.txt");
    let path = target.to_string_lossy().into_owned();
    let server = serve_calls(move |_, called| match called {
        0 => Some(("write", json!({"path":"src/inside.txt","content":"one\n"}))),
        1 => Some(("write", json!({"path":path,"content":"two\n"}))),
        2 => Some((
            "bash",
            json!({"command":"echo three > three.txt","i":"Echo"}),
        )),
        _ => None,
    });
    let omp = real(&server);
    let mut request = with_model(omp.request("edit"));
    request.permission_mode = PermissionMode::AutoAcceptEdits;
    let session = omp.session(&request);
    let ended = Turn::start(&session, &request).end();
    let inside = std::fs::read_to_string(omp.workspace.join("src/inside.txt"));
    assert_eq!(inside.unwrap(), "one\n");
    let (_, tool, arguments, _) = asked(&ended.1);
    assert_eq!(tool, "write");
    assert_eq!(arguments["arguments"]["path"], target.to_str().unwrap());
    let ended = Turn::start(&session, &decided(&request, &ended, false)).end();
    assert!(!target.exists());
    assert_eq!(asked(&ended.1).1, "bash");
    let (done, _) = Turn::start(&session, &decided(&request, &ended, false)).end();
    done.unwrap();
    assert!(!omp.workspace.join("three.txt").exists());
}
/// The settings of the user's own OMP, once it ran.
fn settings(omp: &Fixture, text: &str) {
    let database = crate::drive::files(&omp.drive.join("private/runtimes"))
        .into_iter()
        .find(|file| file.ends_with("agent/agent.db"))
        .unwrap();
    std::fs::write(database.with_file_name("config.yml"), text).unwrap();
}
/// In every edit mode of OMP the files of the project change without a
/// question, and a person decides about everything else.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_asks_before_an_edit_does_more_than_that() {
    // The message is the list of calls. `TAG` is what OMP named the file it
    // read last.
    let server = serve_calls(|body, called| {
        let message = asked_for(body);
        let calls: Vec<(String, Value)> =
            serde_json::from_str(message.get(message.find("[[")?..)?.trim()).unwrap();
        let (tool, arguments) = calls.get(called)?.clone();
        let mut arguments = arguments.to_string();
        let said = body["messages"].to_string();
        if let Some(at) = said.rfind("[a.txt#") {
            arguments = arguments.replace("TAG", &said[at + 7..at + 11]);
        }
        let tool = if tool == "read" { "read" } else { "edit" };
        Some((tool, serde_json::from_str(&arguments).unwrap()))
    });
    let omp = real(&server);
    omp.run(&with_model(omp.request("begin"))).unwrap();
    let outside = omp.root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let file = |name: &str| std::fs::read_to_string(omp.workspace.join(name)).ok();
    let read = ("read", json!({"path":"a.txt"}));
    let input = |input: &str| ("edit", json!({"input":input}));
    let patch = |path: &str, entry: Value| ("edit", json!({"path":path,"edits":[entry]}));
    let replace = |path: &str| {
        let arguments = json!({"path":path,"old_string":"text","new_string":"new"});
        ("edit", arguments)
    };
    let update = json!({"op":"update","diff":"@@\n-text\n+new"});
    let create = json!({"op":"create","diff":"new"});
    let mixed = (
        "edit",
        json!({"path":"settings.json","edits":[update, create]}),
    );
    let mut cases = vec![
        // Mode, call, and whether a person decides.
        ("hashline", input("[a.txt#TAG]\nPUT 1.=1:\n+new\n"), false),
        ("hashline", input("[a.txt#TAG]\nMV c.txt\n"), false),
        ("hashline", input("[a.txt#TAG]\nREM\n"), true),
        ("hashline", input("[a.txt#TAG]\nMV b.txt\n"), true),
        ("hashline", input("[a.txt#TAG]\nMV ../c.txt\n"), true),
        ("replace", replace("a.txt"), false),
        ("replace", replace("settings.json"), true),
        ("replace", replace(".vscode/settings.json"), true),
        ("patch", patch("a.txt", update.clone()), false),
        ("patch", patch("a.txt", json!({"op":"delete"})), true),
        ("patch", mixed, true),
        (
            "apply_patch",
            input("*** Begin Patch\n*** Update File: a.txt\n@@\n-text\n+new\n*** End Patch\n"),
            false,
        ),
        (
            "apply_patch",
            input("*** Begin Patch\n*** Delete File: a.txt\n*** End Patch\n"),
            true,
        ),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, omp.workspace.join("a.txt\nFile: x")).unwrap();
        std::fs::write(outside.join("a.txt"), "text\n").unwrap();
        cases.push(("replace", replace("a.txt\nFile: x/a.txt"), true));
    }
    cases.sort_by_key(|(mode, ..)| *mode);
    for (at, (mode, call, person)) in cases.into_iter().enumerate() {
        println!("{mode}: {call:?}");
        settings(&omp, &format!("edit:\n  mode: {mode}\n"));
        std::fs::create_dir_all(omp.workspace.join(".vscode")).unwrap();
        for name in ["a.txt", "b.txt", ".vscode/settings.json"] {
            std::fs::write(omp.workspace.join(name), "text\n").unwrap();
        }
        let _ = std::fs::remove_file(omp.workspace.join("c.txt"));
        let calls = json!([read, call]).to_string();
        let mut request = with_model(omp.request(&calls));
        request.session_id = format!("session-{at}");
        request.run_id = format!("run-{at}");
        request.permission_mode = PermissionMode::AutoAcceptEdits;
        let session = omp.session(&request);
        let ended = Turn::start(&session, &request).end();
        let done = ended.0.as_ref().unwrap();
        assert_eq!(done.status == RuntimeStatus::WaitingApproval, person);
        if person {
            assert_eq!(asked(&ended.1).1, "edit");
            session.interrupt().unwrap();
            for name in ["a.txt", "b.txt", ".vscode/settings.json"] {
                assert_eq!(file(name).as_deref(), Some("text\n"), "{name}");
            }
        } else {
            assert!(
                file("a.txt").as_deref() == Some("new\n")
                    || file("c.txt").as_deref() == Some("text\n"),
                "{:?}",
                ended.1
            );
        }
        #[cfg(unix)]
        assert_eq!(
            std::fs::read_to_string(outside.join("a.txt")).unwrap(),
            "text\n"
        );
    }
}
