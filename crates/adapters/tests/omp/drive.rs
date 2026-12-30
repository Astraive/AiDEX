//! What OMP keeps on the drive, what stays on the host, and how a conversation
//! continues from there.
use crate::{Fixture, peer, start};
use aidex_adapters::*;
use aidex_core::CancelToken;
use aidex_native_sessions::*;
use aidex_providers::ChatMessage;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
/// Every file below `folder`.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            found.extend(files(&entry.path()));
        } else {
            found.push(entry.path());
        }
    }
    found
}
/// The files below `folder` that hold `text`, as it is or as JSON writes it: the
/// separators of a Windows path are doubled there. The lock of a conversation
/// has no text, and Windows lets nobody read it while it is held.
pub fn holding(folder: &Path, text: &str) -> Vec<PathBuf> {
    let json = serde_json::to_string(text).unwrap();
    let forms = [text, json.trim_matches('"')];
    let mut found = files(folder);
    found.retain(|file| !file.ends_with("in-use.lock"));
    found.retain(|file| {
        let bytes = fs::read(file).unwrap();
        forms.iter().any(|form| {
            bytes
                .windows(form.len())
                .any(|part| part == form.as_bytes())
        })
    });
    found
}
/// One way to write `path`, also when it is gone: a host can have its temporary
/// folder behind a link, and Windows two ways to name a drive.
fn real(path: &Path) -> PathBuf {
    let mut folders = path.ancestors();
    let found = folders.find_map(|folder| {
        let rest = path.strip_prefix(folder).unwrap();
        folder.canonicalize().ok().map(|folder| folder.join(rest))
    });
    found.unwrap()
}
impl Fixture {
    /// Run a turn; also returns every reference it reported.
    pub fn follow(
        &self,
        request: &RuntimeRequest,
        cancel: &CancelToken,
    ) -> (Result<RuntimeResponse, RuntimeError>, Vec<Value>) {
        let mut started = vec![];
        let done = self.manager.executors().unwrap().remove(0).execute(
            request,
            &mut |event| {
                if let RuntimeEvent::SessionStarted { runtime_ref } = event {
                    started.push(runtime_ref.clone());
                }
                RuntimeControl::Continue
            },
            cancel,
        );
        (done, started)
    }
    /// The next message of the conversation `reference` names.
    pub fn next(&self, run: &str, message: &str, reference: &Value) -> RuntimeRequest {
        let mut request = self.request(message);
        request.run_id = run.into();
        request.operation = RuntimeOperation::Resume;
        request.runtime_ref = Some(reference.clone());
        request
    }
    pub fn first_turn(&self) -> Value {
        let (done, started) = self.follow(&self.request("hello"), &CancelToken::new());
        let reference = done.unwrap().runtime_ref.unwrap();
        assert_eq!(started.len(), 1);
        for reference in [&started[0], &reference] {
            assert!(is_resumable_reference(reference), "{reference}");
            let text = reference.to_string();
            assert_eq!(aidex_events::redact_text(&text), text);
        }
        reference
    }
    fn runtimes(&self) -> PathBuf {
        self.drive.join("private/runtimes")
    }
    /// The files of saved conversations.
    pub fn conversations(&self) -> Vec<PathBuf> {
        let mut found = files(&self.runtimes());
        found.retain(|file| file.ends_with("aidex.jsonl"));
        found
    }
    /// End this daemon and start one on the drive at another path.
    pub fn moved(self, place: &str) -> Fixture {
        let Fixture {
            root,
            drive,
            manager,
            vault,
            ..
        } = self;
        drop((manager, vault));
        let to = root.path().join(place);
        fs::rename(drive, &to).unwrap();
        start(root, to)
    }
}
/// What the messages of a launch's conversation say.
fn said(launch: &Value) -> Vec<&str> {
    let entries = launch["entries"].as_array().unwrap().iter();
    entries
        .map(|entry| entry["message"]["content"].as_str().unwrap())
        .collect()
}
#[test]
fn what_lasts_is_on_the_drive_and_the_rest_goes_with_the_process() {
    let omp = peer("normal");
    omp.turn().unwrap();
    let launch = omp.launched();
    let place = |name: &str| real(Path::new(launch["env"][name].as_str().unwrap()));
    let runtimes = real(&omp.runtimes());
    for name in ["HOME", "PI_NATIVES_DIR", "XDG_CONFIG_HOME"] {
        assert!(place(name).starts_with(&runtimes), "{name}");
    }
    assert!(place("HOME").is_dir());
    // One private folder of the host held the rest, and it is gone.
    let temporary = place("XDG_STATE_HOME").parent().unwrap().to_owned();
    assert!(!temporary.starts_with(real(omp.root.path())));
    assert!(!temporary.exists());
    for name in ["TMPDIR", "TMP", "TEMP"] {
        assert_eq!(place(name).parent(), Some(&*temporary), "{name}");
    }
    assert_eq!(
        real(Path::new(launch["start"].as_str().unwrap())).parent(),
        Some(&*temporary)
    );
    for (name, value) in [("PI_AUTO_QA", "0"), ("OMP_SKIP_SETUP", "1")] {
        assert_eq!(launch["env"][name], value);
    }
    assert_eq!(omp.manager.temporary_homes(), 0);
}
/// Everything OMP sees of the environment is on a list, so a variable of the
/// daemon that moves OMP's files or holds a credential never arrives.
#[cfg(unix)]
#[test]
fn the_environment_is_made_from_a_list() {
    let omp = peer("normal");
    omp.turn().unwrap();
    let launch = omp.launched();
    let mut names: Vec<_> = launch["env"].as_object().unwrap().keys().collect();
    let host = [
        "PATH",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "TERM",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
        "NO_PROXY",
        "no_proxy",
        "NODE_EXTRA_CA_CERTS",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        // macOS and Python add their own.
        "AIDEX_PROCESS",
        "__CF_USER_TEXT_ENCODING",
    ];
    names.retain(|name| !host.contains(&name.as_str()));
    assert_eq!(
        names,
        [
            "BUN_RUNTIME_TRANSPILER_CACHE_PATH",
            "HOME",
            "OMP_SKIP_SETUP",
            "PI_AUTO_QA",
            "PI_CONFIG_DIR",
            "PI_NATIVES_DIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
        ]
    );
}
#[cfg(unix)]
#[test]
fn only_the_owner_may_enter_omps_folders() {
    use std::os::unix::fs::PermissionsExt;
    let omp = peer("normal");
    omp.turn().unwrap();
    let runtime = fs::read_dir(omp.runtimes()).unwrap().next().unwrap();
    let runtime = runtime.unwrap().path();
    for folder in [omp.runtimes(), runtime.clone(), runtime.join("home")] {
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", folder.display());
    }
    // A link would take OMP's files somewhere else.
    let elsewhere = omp.root.path().join("elsewhere");
    fs::rename(runtime.join("home"), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, runtime.join("home")).unwrap();
    assert_eq!(omp.turn().unwrap_err().code, "state_unavailable");
}
#[test]
fn a_conversation_continues_with_only_the_new_message() {
    let omp = peer("normal");
    assert!(
        omp.manager.executors().unwrap()[0]
            .descriptor()
            .supports_resume
    );
    let reference = omp.first_turn();
    let request = omp.next("run-2", "and now?", &reference);
    let (done, started) = omp.follow(&request, &CancelToken::new());
    let next = done.unwrap().runtime_ref.unwrap();
    let launch = omp.launched();
    assert_eq!(said(&launch), ["\nuser: hello", "hello world"]);
    assert_eq!(launch["conversation"]["id"], reference["native_session_id"]);
    assert_eq!(omp.received().last().unwrap()["message"], "\nand now?");
    // The same conversation at another point.
    assert_eq!(started[0]["snapshot_digest"], reference["snapshot_digest"]);
    assert_eq!(next["snapshot_id"], reference["snapshot_id"]);
    assert_ne!(next["snapshot_digest"], reference["snapshot_digest"]);
    assert_eq!(omp.conversations().len(), 1);
}
#[test]
fn a_conversation_continues_after_the_drive_moved() {
    let omp = peer("normal");
    let reference = omp.first_turn();
    let old = omp.workspace.to_string_lossy().into_owned();
    // A subagent has a conversation of its own, beside the one it belongs to.
    let main = omp.conversations().remove(0);
    let subagent = |main: &Path| main.with_file_name("aidex").join("Looker.jsonl");
    fs::create_dir(main.with_file_name("aidex")).unwrap();
    fs::copy(&main, subagent(&main)).unwrap();
    let omp = omp.moved("another place on ünother host");
    let mut request = omp.next("run-2", "and now?", &reference);
    let place = omp.workspace.to_string_lossy().into_owned();
    assert_ne!(old, place);
    for run in ["run-2", "run-3"] {
        request.run_id = run.into();
        let (done, _) = omp.follow(&request, &CancelToken::new());
        request.runtime_ref = done.unwrap().runtime_ref;
        let launch = omp.launched();
        assert_eq!(launch["conversation"]["cwd"], json!(place));
        assert_eq!(launch["conversation"]["id"], reference["native_session_id"]);
        assert_eq!(said(&launch)[..2], ["\nuser: hello", "hello world"]);
    }
    assert!(holding(&omp.runtimes(), &old).is_empty());
    let subagent = fs::read_to_string(subagent(&omp.conversations()[0])).unwrap();
    let mut lines = subagent.lines();
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(header["cwd"], json!(place));
    assert_eq!(lines.count(), 2);
}
/// The file is only replaced while nobody writes to it.
#[test]
fn a_conversation_another_process_has_open_is_left_alone() {
    let omp = peer("normal");
    let reference = omp.first_turn();
    let omp = omp.moved("elsewhere");
    let file = omp.conversations().remove(0);
    let before = fs::read(&file).unwrap();
    let lock = file.with_file_name("in-use.lock");
    let held = fs::File::options().write(true).open(lock).unwrap();
    fs2::FileExt::try_lock_exclusive(&held).unwrap();
    let request = omp.next("run-2", "and now?", &reference);
    let turn = || omp.follow(&request, &CancelToken::new()).0;
    assert_eq!(turn().unwrap_err().code, "runtime_busy");
    assert!(!omp.manager.forget_snapshot(&reference));
    assert_eq!(fs::read(&file).unwrap(), before);
    drop(held);
    turn().unwrap();
}
/// AiDEX sends the messages of a turn that ended early again, so the next turn
/// starts from the point before it. The turn itself is recovered from what it
/// did.
#[test]
fn a_turn_that_ended_early_is_continued_or_taken_back() {
    let omp = peer("normal");
    let reference = omp.first_turn();
    let mut config = omp.manager.get("omp").unwrap();
    let normal = config.argv.clone();
    *config.argv.last_mut().unwrap() = "silent".into();
    omp.manager.save(config.clone()).unwrap();
    let cut = |run: &str| {
        let cancel = CancelToken::new();
        let request = omp.next(run, "cut short", &reference);
        std::thread::scope(|scope| {
            let turn = scope.spawn(|| omp.follow(&request, &cancel));
            let prompts = || {
                let received = omp.received().into_iter();
                received
                    .filter(|line| line["message"] == "\ncut short")
                    .count()
            };
            let before = prompts();
            while prompts() == before && !turn.is_finished() {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(200));
            cancel.cancel();
            let (done, mut started) = turn.join().unwrap();
            assert_eq!(done.unwrap_err().code, "cancelled");
            started.remove(0)
        })
    };
    let saved = cut("run-2");
    config.argv = normal;
    omp.manager.save(config).unwrap();
    let mut recovered = omp.next("run-2", "cut short", &saved);
    let (done, _) = omp.follow(&recovered, &CancelToken::new());
    done.unwrap();
    let whole = ["\nuser: hello", "hello world", "\ncut short"];
    assert_eq!(said(&omp.launched()), whole);
    recovered.run_id = "run-3".into();
    recovered.messages.push(ChatMessage::user("next"));
    let (done, _) = omp.follow(&recovered, &CancelToken::new());
    done.unwrap();
    assert_eq!(said(&omp.launched()), whole[..2]);
}
#[test]
fn a_conversation_that_is_gone_or_not_the_saved_one_is_refused() {
    let omp = peer("normal");
    let reference = omp.first_turn();
    let received = omp.received().len();
    let refused = |reference: &Value| {
        let request = omp.next("run-2", "and now?", reference);
        let (done, started) = omp.follow(&request, &CancelToken::new());
        assert_eq!(done.unwrap_err().code, "resume_unavailable");
        assert!(started.is_empty());
        // OMP was not started.
        assert_eq!(omp.received().len(), received);
    };
    let mut other = reference.clone();
    other["snapshot_digest"] = json!("0".repeat(64));
    refused(&other);
    let file = omp.conversations().remove(0);
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("hello world", "other words")).unwrap();
    refused(&reference);
    fs::write(&file, text).unwrap();
    let request = omp.next("run-2", "and now?", &reference);
    omp.follow(&request, &CancelToken::new()).0.unwrap();
    fs::remove_file(&file).unwrap();
    let received = omp.received().len();
    let request = omp.next("run-3", "and now?", &reference);
    let (done, _) = omp.follow(&request, &CancelToken::new());
    assert_eq!(done.unwrap_err().code, "resume_unavailable");
    assert_eq!(omp.received().len(), received);
}
#[test]
fn a_conversation_is_deleted_with_what_only_it_uses() {
    let omp = peer("normal");
    let first = omp.first_turn();
    let mut request = omp.request("hello");
    request.session_id = "session-2".into();
    let second = omp.follow(&request, &CancelToken::new()).0.unwrap();
    let second = second.runtime_ref.unwrap();
    let conversations = omp.conversations();
    assert_eq!(conversations.len(), 2);
    let launch = omp.launched();
    let home = PathBuf::from(launch["env"]["HOME"].as_str().unwrap());
    let settings = home.join(launch["env"]["PI_CONFIG_DIR"].as_str().unwrap());
    let images = settings.join("agent/blobs");
    fs::create_dir_all(&images).unwrap();
    let (shared, own) = ("a".repeat(64), "b".repeat(64));
    let names = |file: &Path, image: &str| {
        let entry = json!({"type":"message","message":{"content":format!("blob:sha256:{image}")}});
        let text = fs::read_to_string(file).unwrap();
        fs::write(file, format!("{text}{entry}\n")).unwrap();
    };
    for image in [&shared, &own] {
        fs::write(images.join(image), "image").unwrap();
    }
    for file in &conversations {
        names(file, &shared);
    }
    // Deleting the first one leaves the other's file as the only one.
    assert!(omp.manager.forget_snapshot(&first));
    assert!(!omp.manager.forget_snapshot(&first));
    let left = omp.conversations();
    assert_eq!(left.len(), 1);
    assert!(conversations.contains(&left[0]));
    assert!(images.join(&shared).is_file());
    names(&left[0], &own);
    // Another runtime's name for it deletes nothing.
    let mut foreign = second.clone();
    foreign["runtime_id"] = json!("other");
    assert!(!omp.manager.forget_snapshot(&foreign));
    assert!(omp.manager.forget_snapshot(&second));
    assert_eq!(omp.conversations().len(), 0);
    assert_eq!(files(&images).len(), 0);
    // And everything goes with the runtime.
    omp.manager.remove("omp").unwrap();
    assert_eq!(fs::read_dir(omp.runtimes()).unwrap().count(), 0);
}
#[test]
fn a_start_that_fails_and_a_list_of_models_leave_no_conversation() {
    let omp = peer("elsewhere");
    omp.turn().unwrap_err();
    assert_eq!(omp.conversations().len(), 0);
    let omp = peer("normal");
    omp.manager.models("omp").unwrap();
    assert_eq!(omp.conversations().len(), 0);
}
pub const KEY: &str = "opaqueProviderCredential_7719";
/// An OMP that gets a key from the vault.
pub fn keyed(scenario: &str) -> Fixture {
    let omp = peer(scenario);
    let name = aidex_vault::SecretName::new("fixture-key").unwrap();
    let consumer = aidex_vault::ConsumerScope::process("runtime-omp").unwrap();
    omp.vault
        .put_secret(
            &name,
            aidex_vault::SecretKind::ApiKey,
            aidex_vault::SecretBytes::from(KEY.to_owned()),
            aidex_vault::SecretPolicy::new([consumer]).unwrap(),
        )
        .unwrap();
    let mut config = omp.manager.get("omp").unwrap();
    config.auth = RuntimeAuth::Vault {
        secret_name: "fixture-key".into(),
        env_name: "FIXTURE_API_KEY".into(),
    };
    omp.manager.save(config).unwrap();
    omp
}
#[test]
fn a_key_a_command_printed_does_not_stay_on_the_drive() {
    let omp = keyed("prints_key");
    let reference = omp.first_turn();
    // The peer had the key and wrote it down.
    let launch = omp.workspace.join("omp-launch.json");
    assert_eq!(omp.launched()["env"]["FIXTURE_API_KEY"], KEY);
    fs::remove_file(launch).unwrap();
    for name in ["aidex.jsonl", "0.bash.log", "MEMORY.md", "agent.db"] {
        assert!(
            files(&omp.runtimes())
                .iter()
                .any(|file| file.ends_with(name))
        );
    }
    assert_eq!(holding(&omp.drive, KEY), Vec::<PathBuf>::new());
    // The conversation still continues.
    let request = omp.next("run-2", "and now?", &reference);
    omp.follow(&request, &CancelToken::new()).0.unwrap();
    assert_eq!(
        said(&omp.launched())[1],
        format!("KEY={}", "*".repeat(KEY.len()))
    );
}
/// The host's proxies reach OMP with the password they need. This runs in a
/// process of its own, which has such a proxy.
#[cfg(unix)]
#[test]
fn the_password_of_a_proxy_does_not_stay_on_the_drive() {
    const LOGIN: &str = "developer:p%40ss-word";
    let proxy = format!("http://{LOGIN}@proxy.example:3128");
    if std::env::var("HTTPS_PROXY").as_ref() != Ok(&proxy) {
        let ended = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "drive::the_password_of_a_proxy_does_not_stay_on_the_drive",
                "--exact",
                "--nocapture",
            ])
            .env("HTTPS_PROXY", proxy)
            .status();
        assert!(ended.unwrap().success());
        return;
    }
    let omp = keyed("prints_key");
    omp.first_turn();
    assert_eq!(omp.launched()["env"]["HTTPS_PROXY"], proxy);
    fs::remove_file(omp.workspace.join("omp-launch.json")).unwrap();
    let printed = format!("PROXY={}", proxy.replace(LOGIN, &"*".repeat(LOGIN.len())));
    assert_eq!(holding(&omp.runtimes(), &printed), omp.conversations());
    assert_eq!(holding(&omp.drive, "p%40ss-word"), Vec::<PathBuf>::new());
}
/// OMP keeps its memories with its sockets and logs on Linux and macOS.
#[cfg(unix)]
#[test]
fn memories_come_back_from_the_process_and_go_to_the_next_one() {
    let omp = peer("memory");
    omp.turn().unwrap();
    assert_eq!(omp.launched()["memories"], "");
    omp.turn().unwrap();
    assert_eq!(omp.launched()["memories"], "\nuser: hello\n");
    let kept = files(&omp.runtimes());
    let kept: Vec<_> = kept
        .iter()
        .filter(|file| file.ends_with("MEMORY.md"))
        .collect();
    assert_eq!(kept.len(), 1);
    let text = fs::read_to_string(kept[0]).unwrap();
    assert_eq!(text, "\nuser: hello\n\nuser: hello\n");
}
/// Each process has a copy of the memories, and takes back only what it changed.
#[cfg(unix)]
#[test]
fn conversations_at_the_same_time_lose_no_memories() {
    let omp = peer("memory");
    omp.turn().unwrap();
    let launch = omp.launched();
    let place = |name: &str| Path::new(launch["env"][name].as_str().unwrap()).to_owned();
    let agent = place("HOME").join(place("PI_CONFIG_DIR")).join("agent");
    let project = agent.join("memories/project");
    let note = |number: usize| project.join(format!("notes/{number}.md"));
    fs::create_dir(project.join("notes")).unwrap();
    for number in 0..200 {
        fs::write(note(number), format!("note {number}")).unwrap();
    }
    let before = files(&project).len();
    let (conversations, turns) = (3, 6);
    std::thread::scope(|scope| {
        for conversation in 0..conversations {
            let omp = &omp;
            scope.spawn(move || {
                for turn in 0..turns {
                    let mut request = omp.request("hello");
                    request.session_id = format!("session-{conversation}-{turn}");
                    omp.follow(&request, &CancelToken::new()).0.unwrap();
                }
            });
        }
    });
    for number in 0..200 {
        let text = fs::read_to_string(note(number)).unwrap();
        assert_eq!(text, format!("note {number}"));
    }
    assert_eq!(files(&project).len(), before + conversations * turns);
}
/// A conversation a killed daemon left open is cleaned after the next turn of
/// any conversation, unless another process still has it.
#[test]
fn a_key_a_killed_daemon_left_is_taken_out_later() {
    let omp = keyed("normal");
    omp.first_turn();
    let file = omp.conversations().remove(0);
    let lock = file.with_file_name("in-use.lock");
    assert_eq!(fs::metadata(&lock).unwrap().len(), 0);
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("hello world", KEY)).unwrap();
    fs::write(&lock, "1").unwrap();
    let mut request = omp.request("hello");
    let mut next = |id: &str| {
        request.session_id = id.into();
        omp.follow(&request, &CancelToken::new()).0.unwrap();
        holding(&omp.runtimes(), KEY).len()
    };
    let held = fs::File::options().write(true).open(&lock).unwrap();
    fs2::FileExt::try_lock_exclusive(&held).unwrap();
    assert_eq!(next("session-2"), 1);
    drop(held);
    assert_eq!(next("session-3"), 0);
    assert_eq!(omp.conversations().len(), 3);
    assert_eq!(fs::metadata(&lock).unwrap().len(), 0);
}
/// A daemon in a process of its own, ended by the system in the middle of a
/// turn.
#[cfg(target_os = "linux")]
#[test]
fn a_killed_daemon_leaves_no_omp_and_the_next_start_removes_its_folder() {
    const DRIVE: &str = "AIDEX_TEST_OMP_DRIVE";
    if let Some(drive) = std::env::var_os(DRIVE).map(PathBuf::from) {
        // Its own folder is beside the drive, since nothing here removes it.
        let root = tempfile::tempdir_in(drive.parent().unwrap()).unwrap();
        let omp = start(root, drive);
        let _ = omp.turn();
        return;
    }
    let omp = peer("silent");
    let mut daemon = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "drive::a_killed_daemon_leaves_no_omp_and_the_next_start_removes_its_folder",
            "--exact",
        ])
        .env(DRIVE, &omp.drive)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let prompted = || {
        fs::read_to_string(omp.workspace.join("omp-received.jsonl"))
            .is_ok_and(|received| received.contains("\"prompt\""))
    };
    while !prompted() {
        assert!(daemon.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(20));
    }
    let launch = omp.launched();
    let process = PathBuf::from(format!("/proc/{}", launch["pid"]));
    let state = PathBuf::from(launch["env"]["XDG_STATE_HOME"].as_str().unwrap());
    let temporary = state.ancestors().nth(2).unwrap();
    assert!(process.exists() && state.exists());
    daemon.kill().unwrap();
    daemon.wait().unwrap();
    // A process the system still has to collect has no command line.
    let gone = || fs::read(process.join("cmdline")).map_or(true, |line| line.is_empty());
    for _ in 0..100 {
        if gone() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(gone());
    assert!(state.exists());
    let Fixture { root, drive, .. } = omp;
    let next = start(root, drive);
    assert!(!temporary.exists());
    // It continues where the killed one was: the conversation is not held.
    assert_eq!(next.conversations().len(), 1);
    let runtimes = next.runtimes();
    assert_eq!(holding(&runtimes, "user: hello").len(), 1);
}
