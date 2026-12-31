//! The `aidexd` executable: detached start, duplicate start, status, stop,
//! restart, and recovery after the daemon process is killed.

use aidexd::endpoint;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

fn aidexd(args: &[&str], root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aidexd"))
        .args(args)
        .arg("--drive")
        .arg(root)
        .output()
        .expect("run aidexd")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn status(root: &Path) -> Value {
    let output = aidexd(&["status"], root);
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_slice(&output.stdout).expect("status JSON")
}

fn kill(pid: u64) {
    let status = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .output()
    } else {
        Command::new("kill").args(["-9", &pid.to_string()]).output()
    }
    .expect("run kill");
    assert!(status.status.success(), "{}", text(&status.stderr));
}

fn wait_unreachable(root: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while aidexd(&["status"], root).status.success() {
        assert!(Instant::now() < deadline, "killed daemon still answers");
        thread::sleep(Duration::from_millis(100));
    }
}

fn wait_ready(root: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !aidexd(&["status"], root).status.success() {
        assert!(Instant::now() < deadline, "the daemon does not answer");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Stop any daemon left running if an assertion fails midway.
struct StopOnDrop<'a>(&'a Path);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        if endpoint::state_path(self.0).exists() {
            let _ = aidexd(&["stop"], self.0);
        }
    }
}

fn init_drive(root: &Path) {
    aidex_drive::init_with(
        root,
        aidex_drive::InitOptions {
            require_removable: false,
        },
    )
    .unwrap();
}

fn temp_drive() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    init_drive(root.path());
    root
}

#[test]
fn detached_daemon_lifecycle_through_the_executable() {
    let root = temp_drive();
    let root = root.path();
    let _cleanup = StopOnDrop(root);

    let started = aidexd(&["start"], root);
    assert!(started.status.success(), "{}", text(&started.stderr));
    assert_eq!(text(&started.stdout).trim(), "ready");
    let first = status(root);
    assert_eq!(first["state"], "ready");
    assert_eq!(first["contract_version"], 2);

    let duplicate = aidexd(&["start"], root);
    assert!(!duplicate.status.success());
    assert!(
        text(&duplicate.stderr).contains("already running"),
        "{}",
        text(&duplicate.stderr)
    );

    let stopped = aidexd(&["stop"], root);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(!endpoint::state_path(root).exists());
    assert!(!aidexd(&["status"], root).status.success());

    // Restart, then simulate a crash and recover the stale endpoint.
    assert!(aidexd(&["start"], root).status.success());
    let pid = status(root)["pid"].as_u64().unwrap();
    assert_ne!(Some(pid), first["pid"].as_u64());
    kill(pid);
    wait_unreachable(root);
    assert!(
        endpoint::state_path(root).exists(),
        "crash leaves the endpoint"
    );
    let recovered = aidexd(&["start"], root);
    assert!(recovered.status.success(), "{}", text(&recovered.stderr));
    assert_ne!(status(root)["pid"].as_u64(), Some(pid));
    assert!(aidexd(&["stop"], root).status.success());
}

/// The folder a process works in, as the system tells it.
fn working_folder(pid: u64) -> PathBuf {
    let pid = Pid::from_u32(u32::try_from(pid).unwrap());
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always),
    );
    let folder = system.process(pid).and_then(|process| process.cwd());
    fs::canonicalize(folder.expect("the folder of the daemon")).unwrap()
}

#[test]
fn the_daemon_works_in_its_own_folder_wherever_it_is_started() {
    let executable = Path::new(env!("CARGO_BIN_EXE_aidexd"));
    let own = fs::canonicalize(executable.parent().unwrap()).unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let root = elsewhere.path().join("drive");
    fs::create_dir(&root).unwrap();
    init_drive(&root);
    // The path of the drive is still read from the folder of the caller.
    let from_elsewhere = |command: &str| {
        let mut aidexd = Command::new(executable);
        aidexd.args([command, "--drive", "drive"]);
        aidexd.current_dir(elsewhere.path());
        aidexd
    };

    let mut foreground = from_elsewhere("run").stdout(Stdio::null()).spawn().unwrap();
    let _cleanup = StopOnDrop(&root);
    wait_ready(&root);
    assert_eq!(working_folder(u64::from(foreground.id())), own);
    assert!(aidexd(&["stop"], &root).status.success());
    assert!(foreground.wait().unwrap().success());

    let started = from_elsewhere("start").output().unwrap();
    assert!(started.status.success(), "{}", text(&started.stderr));
    assert_eq!(working_folder(status(&root)["pid"].as_u64().unwrap()), own);
    assert!(aidexd(&["stop"], &root).status.success());
}

/// Every connection needs three descriptors, so far fewer than the 64 allowed
/// connections exhaust these limits. Accepting itself fails only when none at all
/// is left, which one of three consecutive limits ensures.
#[cfg(target_os = "linux")]
#[test]
fn the_daemon_survives_running_out_of_file_descriptors() {
    for limit in [64, 65, 66] {
        survives_exhaustion(limit);
    }
}

#[cfg(target_os = "linux")]
fn survives_exhaustion(limit: u32) {
    let root = temp_drive();
    let root = root.path();
    let mut daemon = Command::new("sh")
        .args(["-c", "ulimit -n \"$2\" && exec \"$0\" run --drive \"$1\""])
        .arg(env!("CARGO_BIN_EXE_aidexd"))
        .arg(root)
        .arg(limit.to_string())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let _cleanup = StopOnDrop(root);
    wait_ready(root);

    let port = endpoint::read(root).unwrap().port;
    let clients: Vec<_> = (0..40)
        .map(|_| std::net::TcpStream::connect(("127.0.0.1", port)).unwrap())
        .collect();
    thread::sleep(Duration::from_millis(500));
    assert!(daemon.try_wait().unwrap().is_none(), "the daemon exited");
    drop(clients);
    wait_ready(root);
    assert!(aidexd(&["stop"], root).status.success());
    assert!(daemon.wait().unwrap().success());
}
