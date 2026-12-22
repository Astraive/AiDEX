//! A real OMP and a model server on this computer; no account and no network.
//! `AIDEX_TEST_OMP` names OMP 18.8.7: its executable, or the `dist/cli.js` of
//! the npm package, which `AIDEX_TEST_BUN` (or the `bun` on `PATH`) runs.
use crate::{Fixture, runtime};
use aidex_adapters::RuntimeAuth;
use aidex_vault as vault;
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
const KEY: &str = "opaqueModelServerCredential_5512";
/// OpenAI's streaming chat completions. Every turn says "Working." and calls
/// the next of `tools`, one after the other, and then answers with the number
/// of messages the user sent.
struct ModelServer {
    port: u16,
    /// Each request's `authorization` header and body.
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}
fn serve(tools: Vec<(&'static str, Value)>) -> ModelServer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(vec![]));
    let seen = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tools, seen) = (tools.clone(), seen.clone());
            std::thread::spawn(move || answer(stream, &tools, &seen));
        }
    });
    ModelServer { port, requests }
}
fn answer(mut stream: TcpStream, tools: &[(&str, Value)], seen: &Mutex<Vec<(String, Value)>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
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
    let role = |name: &str| messages.iter().filter(|m| m["role"] == name).count();
    let (users, called) = (role("user"), role("tool"));
    seen.lock().unwrap().push((authorization, body.clone()));
    let mut events = String::new();
    let mut push = |delta: Value, finish: Option<&str>| {
        let chunk = json!({"id":"c","object":"chat.completion.chunk","created":1,"model":"local-1","choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
        events.push_str(&format!("data: {chunk}\n\n"));
    };
    if let Some((tool, arguments)) = tools.get(called) {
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
fn omp() -> (PathBuf, Vec<String>) {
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
    let (executable, argv) = omp();
    let fixture = runtime(executable.to_string_lossy().into_owned(), argv);
    let extension = fixture.root.path().join("model.js");
    let provider = json!({
        "baseUrl": format!("http://127.0.0.1:{}/v1", server.port),
        "apiKey": "LOCAL_API_KEY",
        "api": "openai-completions",
        "models": [{"id":"local-1","name":"Local","reasoning":false,"input":["text"],"cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0},"contextWindow":128000,"maxTokens":16384}],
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
    assert!(models.iter().any(|m| m.id == "local/local-1"), "{models:?}");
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
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs AIDEX_TEST_OMP, an installed OMP 18.8.7"]
fn real_omp_leaves_no_program_running() {
    let command = "sh -c 'echo $$ > pid.txt; exec sleep 300' > /dev/null 2>&1 &";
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
    // It did not keep the finished turn open either.
    assert!(started.elapsed() < Duration::from_secs(60));
    let pid = std::fs::read_to_string(omp.workspace.join("pid.txt")).unwrap();
    let pid: u32 = pid.trim().parse().unwrap();
    let program = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    assert!(!program.starts_with(b"sleep"), "{pid} still runs");
}
/// A project that brings something to run in each place OMP and Claude Code
/// look. Whatever runs leaves a file named after it in `marks`.
#[cfg(unix)]
fn project(workspace: &Path, marks: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let write = |path: &str, text: String| {
        let path = workspace.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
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
        let mark = marks.join(name);
        let path = write(
            &format!("bin/{name}"),
            format!("#!/bin/sh\ntouch '{}'\n{then}\n", mark.display()),
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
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
    let left = || {
        let mut names: Vec<_> = std::fs::read_dir(&marks)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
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
    println!("left behind through AiDEX: {:?}", left());
    assert!(left().is_empty(), "{:?}", left());
    // The same project does run its files in an OMP started without AiDEX, so
    // the empty folder above means something.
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
    println!("left behind by OMP alone: {:?}", left());
    assert!(ended);
    for name in ["omp-extension", "omp-tool", "claude-hook", "mcp-json"] {
        assert!(left().iter().any(|mark| mark == name), "{name}");
    }
}
