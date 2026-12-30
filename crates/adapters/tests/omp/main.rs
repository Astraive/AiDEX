//! OMP through its own RPC protocol, against `peer.py` replaying the start of
//! a recorded session, and (ignored by default) against a real OMP.
mod bundled;
mod details;
mod drive;
mod live;
mod real;
mod trust;
use aidex_adapters::*;
use aidex_auth::AuthService;
use aidex_core::CancelToken;
use aidex_native_sessions::*;
use aidex_sandbox::{Sandbox, StopReason};
use aidex_vault::{SecretString, VaultService, VaultServiceConfig};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
struct Fixture {
    /// A folder of this host, with the drive and what is not on it.
    root: tempfile::TempDir,
    drive: PathBuf,
    workspace: PathBuf,
    vault: Arc<VaultService>,
    /// The gate that going offline, a vault lock and an emergency stop close.
    open: Arc<AtomicBool>,
    manager: RuntimeManager,
}
/// A runtime of `executable` and `argv`, and an empty workspace.
fn runtime(executable: String, argv: Vec<String>) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let drive = root.path().join("drive");
    std::fs::create_dir_all(drive.join("workspace")).unwrap();
    let fixture = start(root, drive);
    fixture
        .manager
        .save(RuntimeConfig {
            id: "omp".into(),
            driver: Driver::Omp,
            executable,
            argv,
            profile: None,
            enabled: true,
            auth: RuntimeAuth::None,
        })
        .unwrap();
    fixture
}
/// What a daemon has open on `drive`, whose vault is made if it has none.
fn start(root: tempfile::TempDir, drive: PathBuf) -> Fixture {
    let first = !drive.join("vault").exists();
    let vault = Arc::new(
        VaultService::open(
            drive.join("vault"),
            VaultServiceConfig {
                kdf: aidex_vault::KdfParams::new(8, 1, 1).unwrap(),
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let password = SecretString::from("omp-fixture-strong-password".to_owned());
    if first {
        vault.init(&password, false).unwrap();
    } else {
        vault.unlock(&password).unwrap();
    }
    let open = Arc::new(AtomicBool::new(true));
    let gate = open.clone();
    let manager = RuntimeManager::open(
        drive.clone(),
        vault.clone(),
        Arc::new(AuthService::new(vault.clone()).unwrap()),
        Sandbox::new(aidex_sandbox::default_helper_path()),
        Arc::new(move || gate.load(Ordering::SeqCst)),
    )
    .unwrap();
    Fixture {
        workspace: drive.join("workspace"),
        root,
        drive,
        vault,
        open,
        manager,
    }
}
fn python() -> String {
    std::env::var("AIDEX_TEST_PYTHON").unwrap_or_else(|_| {
        if cfg!(windows) {
            "python.exe".into()
        } else {
            "/usr/bin/python3".into()
        }
    })
}
fn peer(scenario: &str) -> Fixture {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/peer.py");
    runtime(
        python(),
        vec![
            "-u".into(),
            script.to_string_lossy().into_owned(),
            "omp".into(),
            scenario.into(),
        ],
    )
}
impl Fixture {
    fn idle_after(mut self, limit: Duration) -> Self {
        self.manager = self.manager.with_idle_limit(limit);
        self
    }
    fn request(&self, message: &str) -> RuntimeRequest {
        RuntimeRequest {
            session_id: "session-1".into(),
            run_id: "run-1".into(),
            parent_run_id: None,
            operation: RuntimeOperation::Start,
            mode: Mode::Agent,
            workspace: Some(RuntimeWorkspace {
                workspace_id: "workspace".into(),
                root: self.workspace.to_string_lossy().into_owned(),
            }),
            permission_mode: PermissionMode::FullAccess,
            instructions: String::new(),
            model: None,
            messages: vec![aidex_providers::ChatMessage::user(message)],
            max_steps: 16,
            max_tokens: 4096,
            runtime_ref: None,
            approvals: vec![],
        }
    }
    /// Run a turn: its final message and the text streamed on the way.
    fn run(&self, request: &RuntimeRequest) -> Result<(String, String), RuntimeError> {
        self.run_until(request, &CancelToken::new())
    }
    fn run_until(
        &self,
        request: &RuntimeRequest,
        cancel: &CancelToken,
    ) -> Result<(String, String), RuntimeError> {
        let mut streamed = String::new();
        let done = self.manager.executors().unwrap().remove(0).execute(
            request,
            &mut |event| {
                if let RuntimeEvent::TextDelta { text } = event {
                    streamed.push_str(text);
                }
                RuntimeControl::Continue
            },
            cancel,
        )?;
        assert_eq!(done.status, RuntimeStatus::Completed);
        Ok((done.message.unwrap().content, streamed))
    }
    fn turn(&self) -> Result<String, RuntimeError> {
        self.run(&self.request("hello")).map(|(message, streamed)| {
            assert_eq!(message, streamed);
            message
        })
    }
    /// How much the command of the turn has written; it adds something all the
    /// time.
    fn beats(&self) -> u64 {
        std::fs::metadata(self.workspace.join("beats.txt")).map_or(0, |file| file.len())
    }
    /// Check that the command ran and has ended.
    fn command_ended(&self, how: &str) {
        std::thread::sleep(Duration::from_millis(300));
        let beats = self.beats();
        assert!(beats > 0, "{how}");
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(self.beats(), beats, "{how}");
    }
    /// Run a turn with a command that only ends when it is stopped, and stop
    /// the turn in each way there is.
    fn stop_a_running_command(&self, request: &RuntimeRequest) {
        for how in ["cancel", "closed gate", "emergency stop", "idle limit"] {
            let _ = std::fs::remove_file(self.workspace.join("beats.txt"));
            self.open.store(true, Ordering::SeqCst);
            let cancel = CancelToken::new();
            let ended = std::thread::scope(|scope| {
                let turn = scope.spawn(|| self.run_until(request, &cancel));
                while self.beats() == 0 && !turn.is_finished() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                match how {
                    "cancel" => cancel.cancel(),
                    "closed gate" => self.open.store(false, Ordering::SeqCst),
                    // What the daemon does to every vendor process.
                    "emergency stop" => {
                        let processes = self.manager.process_registry();
                        let report = processes.terminate_all(StopReason::EmergencyStop);
                        assert_eq!(report.terminated.len(), 1, "{report:?}");
                    }
                    _ => {}
                }
                turn.join().unwrap()
            });
            let e = ended.unwrap_err();
            println!("{how}: {e}");
            match how {
                "cancel" => assert_eq!(e.code, "cancelled"),
                "idle limit" => assert_eq!(e.code, "idle_timeout"),
                // What the end of the process looks like would say nothing.
                "closed gate" => {
                    assert_eq!(e.code, "offline_refused");
                    assert!(e.message.contains("paused"), "{e}");
                }
                _ => {
                    assert_eq!(e.code, "offline_refused");
                    assert!(e.message.contains("emergency stop"), "{e}");
                }
            }
            self.command_ended(how);
            assert!(self.manager.process_registry().is_empty(), "{how}");
        }
    }
    /// How the peer was started last.
    fn launched(&self) -> Value {
        let launch = std::fs::read(self.workspace.join("omp-launch.json")).unwrap();
        serde_json::from_slice(&launch).unwrap()
    }
    /// Every line the peer read.
    fn received(&self) -> Vec<Value> {
        std::fs::read_to_string(self.workspace.join("omp-received.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}
#[test]
fn a_recorded_start_and_a_turn_get_only_omp_commands() {
    let omp = peer("normal");
    assert_eq!(omp.turn().unwrap(), "hello world");
    let received = omp.received();
    assert_eq!(received[0]["type"], "negotiate_protocol");
    assert_eq!(received[0]["protocolVersion"], 2);
    assert_eq!(received[1]["type"], "set_event_filter");
    assert_eq!(received[1]["messageUpdates"], "delta");
    for line in received {
        assert!(line.get("jsonrpc").is_none(), "{line}");
        assert!(
            matches!(
                line["type"].as_str(),
                Some(
                    "negotiate_protocol"
                        | "set_event_filter"
                        | "set_subagent_subscription"
                        | "get_state"
                        | "switch_session"
                        | "prompt"
                )
            ),
            "{line}"
        );
    }
}
#[test]
fn stopping_a_turn_also_ends_the_command_it_runs() {
    let omp = peer("command").idle_after(Duration::from_secs(5));
    omp.stop_a_running_command(&omp.request("hello"));
}
#[test]
fn a_finished_turn_leaves_no_program_running() {
    let omp = peer("leftover");
    assert_eq!(omp.turn().unwrap(), "hello world");
    omp.command_ended("finished");
}
/// macOS does not tell who started a program once its starter has ended.
#[cfg(not(target_os = "macos"))]
#[test]
fn an_omp_that_ends_by_itself_leaves_no_command_running() {
    let omp = peer("crash");
    assert_eq!(omp.turn().unwrap_err().code, "process_closed");
    omp.command_ended("crash");
}
#[test]
fn a_projects_extensions_stay_off() {
    let omp = peer("normal");
    omp.turn().unwrap();
    let launch = omp.launched();
    let args: Vec<_> = launch["args"].as_array().unwrap().iter().collect();
    for flag in ["--no-extensions", "--no-lsp"] {
        assert!(args.iter().any(|arg| *arg == flag), "{flag}");
    }
    assert_eq!(
        launch["settings"],
        json!({
            "disabledProviders": ["native", "claude", "codex", "gemini", "opencode", "cursor"],
            "mcp": {"enableProjectConfig": false},
            "debug": {"enabled": false},
            "task": {"maxRecursionDepth": 0},
            "async": {"enabled": false},
            "bash": {"autoBackground": {"enabled": false}},
            "launch": {"enabled": false},
            "lsp": {"shared": false},
            "startup": {"setupWizard": false},
            "ask": {"notify": "off"},
            "marketplace": {"autoUpdate": "off"},
        })
    );
    // OMP starts in an empty folder of the launch, never in the project, and
    // only the conversation it continues names the project.
    assert_eq!(launch["start_files"], json!([]));
    assert_eq!(
        launch["conversation"]["cwd"],
        json!(omp.workspace.to_string_lossy())
    );
    assert!(
        !args
            .iter()
            .any(|arg| **arg == launch["conversation"]["cwd"])
    );
}
/// OMP loads plugins from a project's folder of the same name as the one with
/// its own settings. No project can know that name, and one that has it all the
/// same is not opened.
#[test]
fn a_project_cannot_pose_as_omps_own_settings() {
    let omp = peer("normal");
    let name = || {
        omp.turn().unwrap();
        omp.launched()["env"]["PI_CONFIG_DIR"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first = name();
    assert_eq!(first, name());
    assert_eq!(first.len(), ".omp-".len() + 16);
    let other = peer("normal");
    other.turn().unwrap();
    assert_ne!(other.launched()["env"]["PI_CONFIG_DIR"], json!(first));
    std::fs::create_dir(omp.workspace.join(&first)).unwrap();
    let received = omp.received().len();
    let e = omp.turn().unwrap_err();
    assert_eq!(e.code, "launch_failed");
    assert!(e.message.contains(&first), "{e}");
    assert_eq!(omp.received().len(), received);
}
#[test]
fn an_omp_that_is_not_in_the_workspace_gets_no_prompt() {
    let omp = peer("elsewhere");
    assert_eq!(omp.turn().unwrap_err().code, "launch_failed");
    assert!(omp.received().iter().all(|line| line["type"] != "prompt"));
    assert!(omp.manager.process_registry().is_empty());
}
#[test]
fn a_settings_file_omp_cannot_read_is_named_as_the_problem() {
    let e = peer("settings").turn().unwrap_err();
    assert_eq!(e.code, "launch_failed");
    assert!(e.message.contains(".omp/config.yml"), "{e}");
}
#[test]
fn an_omp_without_protocol_version_2_completes_turns_too() {
    assert_eq!(peer("version_1").turn().unwrap(), "hello world");
}
#[test]
fn chunked_frames_are_read_whole() {
    let omp = peer("chunks");
    assert_eq!(omp.turn().unwrap(), "hello world");
    let model = omp.manager.models("omp").unwrap().remove(0);
    assert_eq!(model.id, "fixture-provider/fixture");
    assert_eq!(model.context_window, Some(128_000));
    assert_eq!((model.images, model.reasoning), (Some(true), Some(false)));
    assert_eq!(
        peer("cut_chunks").turn().unwrap_err().code,
        "protocol_error"
    );
}
#[test]
fn dialogs_before_and_during_a_turn_are_dismissed() {
    let omp = peer("dialog");
    assert_eq!(omp.turn().unwrap(), "hello world");
    let dismissed: Vec<_> = omp
        .received()
        .into_iter()
        .filter(|line| line["type"] == "extension_ui_response")
        .collect();
    // OMP's state is read twice before the turn.
    assert_eq!(dismissed.len(), 3);
    assert!(dismissed.iter().all(|line| line["cancelled"] == true));
}
#[test]
fn a_message_omp_answers_itself_ends_the_turn() {
    assert_eq!(peer("local").turn().unwrap(), "Session: fixture");
}
#[test]
fn a_reply_background_work_adds_to_is_kept_whole() {
    assert_eq!(peer("background").turn().unwrap(), "hello\n\nmore news");
}
#[test]
fn a_failed_prompt_ends_the_turn_with_a_closed_error() {
    for (scenario, code) in [
        ("refused", "auth_required"),
        ("401", "auth_required"),
        ("529", "runtime_failed"),
        ("aborted", "runtime_failed"),
    ] {
        let omp = peer(scenario);
        let e = omp.turn().unwrap_err();
        assert_eq!(e.code, code, "{scenario}");
        assert!(!e.message.contains("private"), "{scenario}");
        // The failed launch left nothing running.
        assert!(omp.manager.process_registry().is_empty(), "{scenario}");
    }
}
#[test]
fn a_model_omp_does_not_know_is_named_as_the_problem() {
    let omp = peer("normal");
    let mut request = omp.request("hello");
    request.model = Some("other/model".into());
    assert_eq!(omp.run(&request).unwrap_err().code, "model_invalid");
    assert!(omp.received().iter().all(|line| line["type"] != "prompt"));
    request.model = Some(omp.manager.models("omp").unwrap()[0].id.clone());
    assert_eq!(omp.run(&request).unwrap().0, "hello world");
    assert_eq!(
        omp.received().last().unwrap(),
        &json!({"type":"prompt","id":"aidex-8","message":"\nuser: hello"})
    );
}
#[test]
fn a_run_lasts_as_long_as_it_shows_activity() {
    let limit = Duration::from_secs(5);
    let omp = peer("active-11").idle_after(limit);
    let started = Instant::now();
    assert_eq!(omp.turn().unwrap(), "hello world");
    assert!(started.elapsed() > 2 * limit);
}
#[test]
fn a_silent_run_ends_with_its_own_error() {
    let omp = peer("silent").idle_after(Duration::from_secs(5));
    let started = Instant::now();
    assert_eq!(omp.turn().unwrap_err().code, "idle_timeout");
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(omp.manager.process_registry().is_empty());
}
#[test]
fn a_complete_reply_survives_silent_background_work() {
    let omp = peer("server").idle_after(Duration::from_secs(5));
    // The user is told that this work was cut off.
    assert_eq!(
        omp.turn().unwrap(),
        "hello world\n\nWork was still running in the background. \
         It sent nothing for too long, so AiDEX stopped it."
    );
    assert!(omp.manager.process_registry().is_empty());
}
/// The limit in use, against the five minutes every run once ended at.
#[test]
#[ignore = "takes more than five minutes"]
fn a_run_of_more_than_five_minutes_completes() {
    let omp = peer("active-320");
    let started = Instant::now();
    assert_eq!(omp.turn().unwrap(), "hello world");
    println!("completed after {} s", started.elapsed().as_secs());
    assert!(started.elapsed() > Duration::from_secs(320));
}
