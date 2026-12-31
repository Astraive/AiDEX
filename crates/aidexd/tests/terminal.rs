//! Terminals of the user over the daemon: a POSIX shell, or PowerShell on Windows.

mod common;

use aidex_vault::KdfParams;
use aidexd::{
    Client, ClientError, ErrorCode, Subscription, endpoint,
    methods::{
        emergency, events,
        terminal::{
            ATTACH, Attached, CLOSE, Closed, EXITED_NOTIFICATION, Exited, LIST, OPEN,
            OUTPUT_NOTIFICATION, Output, RESIZE, Status, TerminalInfo, TerminalList, WRITE,
        },
        tools, vault, workspace,
    },
};
use common::{eventually, options, start};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};
use tempfile::TempDir;

/// A limit that only says that something hangs.
const PATIENCE: Duration = Duration::from_secs(120);

/// Start a program that runs on beside the shell and write `pid-<number>-`.
const RUN_ON: &str = if cfg!(windows) {
    "'pid-{0}-' -f (Start-Process ping -ArgumentList '-n 6000 127.0.0.1' -WindowStyle Hidden -PassThru).Id"
} else {
    r#"nohup sleep 6000 >/dev/null 2>&1 & printf 'pid-%s-\n' "$!""#
};

/// Write `<word>-1` to `<word>-<count>`, which are not in the line itself.
fn say(word: &str, count: usize) -> String {
    if cfg!(windows) {
        format!("1..{count} | % {{ \"{word}-$_.\" }}")
    } else {
        format!("i=0; while [ $i -lt {count} ]; do i=$((i+1)); echo \"{word}-$i.\"; done")
    }
}

fn connect(root: &Path) -> Client {
    let mut client = Client::connect(root, "test-terminal").unwrap();
    client.set_call_timeout(PATIENCE);
    client
}

/// A client with `folder` as the selected workspace.
fn connect_with_workspace(root: &Path, folder: &Path) -> Client {
    let mut client = connect(root);
    let path = folder.to_str().unwrap();
    client
        .call(workspace::ADD, json!({"path": path, "name": "project"}))
        .unwrap();
    client
        .call(workspace::SELECT, json!({"id_or_name": "project"}))
        .unwrap();
    client
}

fn open(client: &mut Client) -> TerminalInfo {
    let size = json!({"cols": 200, "rows": 40});
    client.call_as(OPEN, size).unwrap()
}

fn enter(client: &mut Client, terminal: &TerminalInfo, line: &str) {
    let input = json!({"terminal_id": terminal.id, "data": format!("{line}\r")});
    client.call(WRITE, input).unwrap();
}

/// What a client keeps to attach again: all output so far and the place after it.
#[derive(Clone, Default)]
struct Screen {
    text: String,
    seq: u64,
}

/// One attached client. It has its own connection, as every stream of the desktop.
struct Reader<'a> {
    stream: Subscription<'a>,
    screen: Screen,
}

impl<'a> Reader<'a> {
    fn attach(connection: &'a mut Client, terminal: &TerminalInfo, screen: Screen) -> Self {
        let params = json!({"terminal_id": terminal.id, "after": screen.seq});
        let stream = connection.subscribe(ATTACH, params).unwrap();
        let attached: Attached = serde_json::from_value(stream.initial().clone()).unwrap();
        assert_eq!(attached.terminal.id, terminal.id);
        assert!(attached.seq >= screen.seq);
        Self { stream, screen }
    }

    /// Read one notification, which must follow the one before without a gap.
    fn read(&mut self) -> Option<Exited> {
        let next = self.stream.next_timeout(PATIENCE).unwrap();
        let next = next.unwrap_or_else(|| panic!("nothing after {:?}", self.screen.text));
        if next.method == EXITED_NOTIFICATION {
            return Some(serde_json::from_value(next.params).unwrap());
        }
        assert_eq!(next.method, OUTPUT_NOTIFICATION);
        let output: Output = serde_json::from_value(next.params).unwrap();
        assert_eq!(output.from, self.screen.seq);
        assert_eq!(output.seq, output.from + output.data.len() as u64);
        self.screen.seq = output.seq;
        self.screen.text.push_str(&output.data);
        None
    }

    fn read_until(&mut self, wanted: &str) {
        while !self.screen.text.contains(wanted) {
            assert_eq!(self.read(), None, "ended: {}", self.screen.text);
        }
    }

    fn read_to_the_end(&mut self) -> Exited {
        loop {
            if let Some(exited) = self.read() {
                return exited;
            }
        }
    }

    /// The number a [`RUN_ON`] wrote.
    fn program(&mut self) -> u32 {
        loop {
            let mut written = self.screen.text.split("pid-").skip(1);
            let number = written.find_map(|rest| rest.split_once('-')?.0.parse().ok());
            match number {
                Some(pid) => return pid,
                None => assert_eq!(self.read(), None, "ended: {}", self.screen.text),
            }
        }
    }
}

/// Open a terminal and start a program in it that runs on.
fn open_with_program<'a>(viewer: &'a mut Client, client: &mut Client) -> (Reader<'a>, u32) {
    let terminal = open(client);
    let mut reader = Reader::attach(viewer, &terminal, Screen::default());
    enter(client, &terminal, RUN_ON);
    let program = reader.program();
    assert!(is_running(program));
    (reader, program)
}

fn is_running(pid: u32) -> bool {
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    system.process(pid).is_some_and(|process| {
        !matches!(
            process.status(),
            ProcessStatus::Zombie | ProcessStatus::Dead
        )
    })
}

/// Windows ends the programs of a closed job in its own time, others are waited for.
fn assert_ended(pid: u32) {
    if cfg!(windows) {
        eventually("a program of a terminal to end", || !is_running(pid));
    }
    assert!(!is_running(pid));
}

#[track_caller]
fn assert_refused(refused: Result<Value, ClientError>, kind: ErrorCode, reason: Option<&str>) {
    let refused = refused.unwrap_err();
    assert_eq!(refused.rpc_kind(), Some(kind), "{refused}");
    let ClientError::Rpc { data, .. } = refused else {
        panic!("not refused by the daemon: {refused}");
    };
    assert_eq!(data.unwrap_or_default()["reason"].as_str(), reason);
}

#[test]
fn a_client_attaches_again_without_loss_or_duplicates() {
    let root = common::temp_drive();
    let folder = tempfile::tempdir().unwrap();
    let daemon = start(root.path(), options(), |_| {});
    let mut client = connect_with_workspace(root.path(), folder.path());
    let terminal = open(&mut client);
    assert_eq!((terminal.cols, terminal.rows), (200, 40));

    enter(&mut client, &terminal, &say("before", 300));
    let screen = {
        let mut viewer = connect(root.path());
        let mut reader = Reader::attach(&mut viewer, &terminal, Screen::default());
        reader.read_until("before-1.");
        reader.screen
    };
    // The connection of the stream is gone while the shell writes on.
    enter(&mut client, &terminal, &say("meanwhile", 300));
    enter(&mut client, &terminal, &say("ä-€-😀", 300));
    let mut viewer = connect(root.path());
    let mut reader = Reader::attach(&mut viewer, &terminal, screen);
    reader.read_until("ä-€-😀-300.");

    let mut other = connect(root.path());
    let mut fresh = Reader::attach(&mut other, &terminal, Screen::default());
    while fresh.screen.seq < reader.screen.seq {
        fresh.read();
    }
    let seen = &reader.screen.text;
    assert_eq!(&fresh.screen.text[..seen.len()], seen);
    if cfg!(unix) {
        for word in ["before", "meanwhile", "ä-€-😀"] {
            let start = format!("{word}-");
            let said = seen.split(&start).skip(1);
            let said = said.filter_map(|rest| rest.split_once('.')?.0.parse().ok());
            assert_eq!(
                said.collect::<Vec<u32>>(),
                (1..=300).collect::<Vec<u32>>(),
                "{word}"
            );
        }
    }

    let ahead = json!({"terminal_id": terminal.id, "after": u64::MAX});
    let refused = client.call(ATTACH, ahead);
    assert_refused(
        refused,
        ErrorCode::InvalidArgument,
        Some("invalid_sequence"),
    );

    let size = json!({"terminal_id": terminal.id, "cols": 90, "rows": 20});
    let resized: TerminalInfo = client.call_as(RESIZE, size).unwrap();
    assert_eq!((resized.cols, resized.rows), (90, 20));
    let closing = json!({"terminal_id": terminal.id});
    let closed: Closed = client.call_as(CLOSE, closing.clone()).unwrap();
    assert_eq!(closed.terminal_id, terminal.id);
    fresh.read_to_the_end();
    let refused = client.call(CLOSE, closing);
    assert_refused(refused, ErrorCode::NotFound, Some("terminal_not_found"));
    daemon.stop();
    daemon.wait().unwrap();
}

#[test]
fn a_terminal_opens_only_in_a_workspace_that_is_registered() {
    let root = common::temp_drive();
    let folder = tempfile::tempdir().unwrap();
    let _daemon = start(root.path(), options(), |_| {});
    let mut client = connect(root.path());
    let size = json!({"cols": 80, "rows": 24});
    assert_refused(client.call(OPEN, size), ErrorCode::InvalidParams, None);
    let path = folder.path().to_str().unwrap();
    let unknown = json!({"workspace_id": path, "cols": 80, "rows": 24});
    let refused = client.call(OPEN, unknown.clone()).unwrap_err();
    assert_eq!(refused.rpc_kind(), Some(ErrorCode::NotFound));

    client.call(workspace::ADD, json!({"path": path})).unwrap();
    let too_small = json!({"workspace_id": path, "cols": 0, "rows": 24});
    let refused = client.call(OPEN, too_small);
    assert_refused(refused, ErrorCode::InvalidArgument, Some("invalid_size"));
    let listed: TerminalList = client.call_as(LIST, Value::Null).unwrap();
    assert_eq!(listed.terminals, []);
}

#[test]
fn an_emergency_stop_ends_terminals_and_opens_none() {
    let root = common::temp_drive();
    let folder = tempfile::tempdir().unwrap();
    let _daemon = start(root.path(), options(), |_| {});
    let mut client = connect_with_workspace(root.path(), folder.path());
    let mut viewer = connect(root.path());
    let (mut reader, program) = open_with_program(&mut viewer, &mut client);

    let report: emergency::EmergencyReport = client.call_as(emergency::STOP, json!({})).unwrap();
    assert_eq!(report.terminated_processes, 1);
    assert_eq!(report.failed_terminations, 0);
    assert_ended(program);
    reader.read_to_the_end();
    let listed: TerminalList = client.call_as(LIST, Value::Null).unwrap();
    let statuses: Vec<Status> = listed.terminals.iter().map(|one| one.status).collect();
    assert_eq!(statuses, [Status::Exited]);

    let refused = client.call(OPEN, json!({"cols": 80, "rows": 24}));
    assert_refused(refused, ErrorCode::PolicyDenied, Some("emergency_stop"));
    client.call(emergency::RESUME, json!({})).unwrap();
    assert_eq!(open(&mut client).status, Status::Running);
}

#[test]
fn terminals_end_when_the_daemon_stops() {
    let root = common::temp_drive();
    let folder = tempfile::tempdir().unwrap();
    let daemon = start(root.path(), options(), |_| {});
    let mut client = connect_with_workspace(root.path(), folder.path());
    let mut viewer = connect(root.path());
    let (_, program) = open_with_program(&mut viewer, &mut client);
    daemon.stop();
    daemon.wait().unwrap();
    assert_ended(program);
}

#[test]
fn terminals_end_when_the_drive_is_removed() {
    let root = common::temp_drive();
    let folder = tempfile::tempdir().unwrap();
    let removed = Arc::new(AtomicBool::new(false));
    let probe = Arc::clone(&removed);
    let mut options = options();
    options.drive_present = Some(Arc::new(move |_| !probe.load(Ordering::SeqCst)));
    let daemon = start(root.path(), options, |_| {});
    let mut client = connect_with_workspace(root.path(), folder.path());
    let mut viewer = connect(root.path());
    let (_, program) = open_with_program(&mut viewer, &mut client);
    removed.store(true, Ordering::SeqCst);
    daemon.wait().unwrap();
    assert_ended(program);
}

#[test]
fn agents_have_no_tool_for_terminals() {
    let root = common::temp_drive();
    let _daemon = start(root.path(), options(), |_| {});
    let listed = connect(root.path()).call(tools::LIST, Value::Null).unwrap();
    let tools = listed["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().filter_map(|t| t["id"].as_str()).collect();
    assert!(names.contains(&"shell.exec"), "{names:?}");
    assert!(!names.iter().any(|name| name.contains("terminal")));
}

/// The daemon as its own program, with an environment and an output of its own.
struct Program {
    daemon: Child,
    root: TempDir,
}

impl Program {
    fn start(root: TempDir, environment: &[(&str, &str)]) -> Self {
        let daemon = Command::new(env!("CARGO_BIN_EXE_aidexd"))
            .arg("run")
            .arg("--drive")
            .arg(root.path())
            .envs(environment.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let program = Self { daemon, root };
        eventually("the daemon to answer", || {
            Client::connect(program.root.path(), "test-terminal").is_ok()
        });
        program
    }

    /// Stop it and return everything it printed.
    fn stop(mut self) -> (TempDir, String) {
        connect(self.root.path())
            .call("daemon.stop", Value::Null)
            .unwrap();
        let mut printed = String::new();
        let (mut out, mut err) = (self.daemon.stdout.take(), self.daemon.stderr.take());
        out.as_mut().unwrap().read_to_string(&mut printed).unwrap();
        err.as_mut().unwrap().read_to_string(&mut printed).unwrap();
        assert!(self.daemon.wait().unwrap().success(), "{printed}");
        let root = std::mem::replace(&mut self.root, tempfile::tempdir().unwrap());
        (root, printed)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // It has ended already unless the test failed.
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap());
    entries
        .flat_map(|entry| match entry.file_type().unwrap().is_dir() {
            true => files(&entry.path()),
            false => vec![entry.path()],
        })
        .collect()
}

fn files_with(folder: &Path, text: &str) -> Vec<PathBuf> {
    let holds = |path: &PathBuf| {
        let bytes = fs::read(path).unwrap();
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    };
    files(folder).into_iter().filter(holds).collect()
}

#[test]
fn a_terminal_has_no_secret_and_leaves_no_trace_on_the_drive() {
    const PASSPHRASE: &str = "fixture passphrase";
    const STORED: &str = "stored-fixture-value";
    const INHERITED: &str = "inherited-fixture-value";
    let root = common::temp_drive();
    let folder = tempfile::tempdir().unwrap();
    // A vault that opens quickly.
    let daemon = start(root.path(), options(), |daemon| {
        let kdf = KdfParams::new(8, 1, 1).unwrap();
        daemon.services().vault().set_kdf_params(kdf);
    });
    let mut client = connect_with_workspace(root.path(), folder.path());
    let passphrase = json!({"passphrase": PASSPHRASE});
    client.call(vault::INIT, passphrase.clone()).unwrap();
    let secret = json!({"name": "key", "value": STORED, "consumers": ["process:web"]});
    client.call(vault::SECRET_SET, secret).unwrap();
    drop(client);
    daemon.stop();
    daemon.wait().unwrap();

    let program = Program::start(
        root,
        &[
            ("AIDEX_FIXTURE", INHERITED),
            ("FIXTURE_API_KEY", INHERITED),
            ("FIXTURE_TOKEN", INHERITED),
            ("FIXTURE_NOTE", "passed-on"),
        ],
    );
    let root = program.root.path();
    let mut client = connect(root);
    client.call(vault::UNLOCK, passphrase).unwrap();
    let capability = endpoint::read(root).unwrap().token.expose().to_owned();
    let terminal = open(&mut client);
    let mut viewer = connect(root);
    let mut reader = Reader::attach(&mut viewer, &terminal, Screen::default());
    enter(
        &mut client,
        &terminal,
        match cfg!(windows) {
            true => "Get-ChildItem Env: | % { $_.Name + '=' + $_.Value }",
            false => "env",
        },
    );
    enter(&mut client, &terminal, &say("written", 5));
    reader.read_until("written-5.");
    let written = &reader.screen.text;
    assert!(written.contains("FIXTURE_NOTE=passed-on"));
    for secret in [STORED, INHERITED, PASSPHRASE, &capability] {
        assert!(!written.contains(secret), "{written}");
    }
    let ours = written.matches("AIDEX").count();
    assert_eq!(ours, 1, "{written}");
    assert!(written.contains(&format!("AIDEX_TERMINAL={}", terminal.id)));

    let recorded = client.call(events::REPLAY, json!({})).unwrap().to_string();
    assert!(recorded.contains("vault."), "{recorded}");
    for trace in ["written-", terminal.id.as_str()] {
        assert!(!recorded.contains(trace), "{recorded}");
    }
    drop(reader);
    drop((client, viewer));
    let (root, printed) = program.stop();
    for trace in ["written-", "passed-on", terminal.id.as_str()] {
        assert!(!printed.contains(trace), "{printed}");
        assert_eq!(files_with(root.path(), trace), <[PathBuf; 0]>::default());
    }
    assert!(!files_with(root.path(), "vault.unlocked").is_empty());
}
