//! A stop cannot end a program that runs as another user, as `sudo` starts one, and must
//! say so. These tests need such a program. As root on Linux they run themselves again as
//! an unprivileged user, next to a copy of `setpriv` that belongs to a second one. On a CI
//! machine they use `sudo`. Anywhere else they only say that they were skipped.
#![cfg(unix)]

mod common;

use std::{
    os::unix::fs::{PermissionsExt, chown},
    path::Path,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

use aidex_sandbox::{
    DEFAULT_TERMINATION_GRACE, EnforcementPlan, ManagedProcess, ProcessRegistry, Sandbox,
    SandboxError, SandboxLevel, StopReason,
};
use common::{HELPER, eventually, finish, processes_with_marker, request, shell, workspace};
use nix::unistd::getuid;

/// Set for a test that root runs again as [`UNPRIVILEGED`]: the folder made by `rerun`.
const RERUN: &str = "AIDEX_TEST_OTHER_USER";
const UNPRIVILEGED: u32 = 65534;
const OTHER: u32 = 65533;

/// Generous: only a program that hangs reaches it.
const LIMIT: Duration = Duration::from_secs(60);

/// A number of seconds for `sleep` that nothing else uses.
fn marker() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(10);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}{index}", 1_000_000 + std::process::id())
}

/// Runs commands as a user whose programs this one may not signal.
struct OtherUser {
    command: Vec<String>,
    id: String,
}

impl OtherUser {
    fn new(command: &[&str]) -> Option<Self> {
        let mut user = Self {
            command: command.iter().map(ToString::to_string).collect(),
            id: String::new(),
        };
        user.id = user.run(&["id", "-u"]).trim().to_owned();
        (!user.id.is_empty() && user.id != getuid().to_string()).then_some(user)
    }

    fn run(&self, args: &[&str]) -> String {
        let output = Command::new(&self.command[0])
            .args(&self.command[1..])
            .args(args)
            .output();
        output.map_or_else(
            |_| String::new(),
            |output| String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    }

    /// The other user's programs whose command line contains `marker`.
    fn programs(&self, marker: &str) -> Vec<String> {
        self.run(&["ps", "-axww", "-o", "pid=", "-o", "ruid=", "-o", "args="])
            .lines()
            .filter(|line| line.contains(marker))
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next()?.to_owned();
                (fields.next()? == self.id).then_some(pid)
            })
            .collect()
    }

    fn end(&self, marker: &str) {
        for pid in self.programs(marker) {
            self.run(&["kill", "-9", &pid]);
        }
    }
}

/// A tree with a program of the other user, which is ended with this value.
struct Stubborn<'a> {
    process: ManagedProcess,
    user: &'a OtherUser,
    marker: String,
}

impl<'a> Stubborn<'a> {
    /// The tree goes on until its input is closed.
    fn start(sandbox: &Sandbox, plan: &EnforcementPlan, user: &'a OtherUser) -> Self {
        Self::run(sandbox, plan, user, |marker| format!("sleep {marker}"))
    }

    /// As [`Self::start`], with a `program` that has the given marker in its command line.
    fn run(
        sandbox: &Sandbox,
        plan: &EnforcementPlan,
        user: &'a OtherUser,
        program: impl Fn(&str) -> String,
    ) -> Self {
        let marker = marker();
        let command = user.command.join("' '");
        let program = program(&marker);
        let script = format!("'{command}' {program} > /dev/null 2>&1 & read line; exit 0");
        let process = sandbox
            .spawn_interactive(plan, shell(plan, &script))
            .expect("spawn");
        let stubborn = Self {
            process,
            user,
            marker,
        };
        let started = || !user.programs(&stubborn.marker).is_empty();
        assert!(eventually(LIMIT, started), "the other user's program");
        stubborn
    }

    fn end(&self) {
        self.user.end(&self.marker);
    }
}

impl Drop for Stubborn<'_> {
    fn drop(&mut self) {
        self.end();
    }
}

/// Run `check` with another user, or say why that is not possible here.
fn with_other_user(test: &str, check: impl FnOnce(&Sandbox, &OtherUser)) {
    let sandbox = |helper: &Path| Sandbox::with_registry(helper, ProcessRegistry::new());
    if let Some(folder) = std::env::var_os(RERUN) {
        let folder = Path::new(&folder);
        let command = folder.join("other");
        let user = OtherUser::new(&[command.to_str().expect("path"), &format!("--reuid={OTHER}")]);
        check(&sandbox(&folder.join("helper")), &user.expect("other user"));
    } else if getuid().is_root() {
        rerun(test, &[]);
    } else if std::env::var_os("CI").is_some()
        && let Some(user) = OtherUser::new(&["sudo", "-n"])
    {
        check(&sandbox(Path::new(HELPER)), &user);
    } else {
        eprintln!("skipped {test}: it needs root, or a CI machine with sudo");
    }
}

/// Copy a program, in a process of its own: a program that another test starts meanwhile
/// would inherit the open copy, and nothing can run a file that is open for writing.
fn copy(from: &Path, to: &Path) -> bool {
    let output = Command::new("cp").arg(from).arg(to).output();
    output.is_ok_and(|output| output.status.success())
}

/// Run `test` again, through `wrapper`, as a user without rights.
fn rerun(test: &str, wrapper: &[&str]) {
    let folder = tempfile::tempdir().expect("tempdir");
    let path = |name| folder.path().join(name);
    let mode = |name, mode| {
        std::fs::set_permissions(path(name), PermissionsExt::from_mode(mode)).expect("mode");
    };
    mode("", 0o755);
    let test_program = std::env::current_exe().expect("test");
    assert!(copy(&test_program, &path("test")), "copy test");
    assert!(copy(Path::new(HELPER), &path("helper")), "copy helper");
    std::fs::create_dir(path("tmp")).expect("tmp");
    chown(path("tmp"), Some(UNPRIVILEGED), Some(UNPRIVILEGED)).expect("chown tmp");
    if !copy(Path::new("/usr/bin/setpriv"), &path("other")) {
        return eprintln!("skipped {test}: this system has no setpriv");
    }
    chown(path("other"), Some(OTHER), Some(OTHER)).expect("chown other");
    mode("other", 0o4755);

    let (user, group) = (
        format!("--reuid={UNPRIVILEGED}"),
        format!("--regid={UNPRIVILEGED}"),
    );
    let drop_rights = ["/usr/bin/setpriv", &user, &group, "--clear-groups"];
    let run = |command: &[&str]| {
        let line = [wrapper, &drop_rights, command].concat();
        Command::new(line[0])
            .args(&line[1..])
            .env(RERUN, folder.path())
            .env("TMPDIR", path("tmp"))
            .output()
            .expect("run as another user")
    };
    let other = path("other");
    let reuid = format!("--reuid={OTHER}");
    let probe = run(&[other.to_str().expect("path"), &reuid, "id", "-u"]);
    if String::from_utf8_lossy(&probe.stdout).trim() != OTHER.to_string() {
        let reason = String::from_utf8_lossy(&probe.stderr);
        return eprintln!("skipped {test}: no program may change its user here: {reason}");
    }
    let output = run(&[
        path("test").to_str().expect("path"),
        "--exact",
        test,
        "--nocapture",
    ]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A stop looks once for what an earlier one has already waited for, and that may take a
/// moment to end.
fn stopped_soon(process: &ManagedProcess) -> bool {
    eventually(LIMIT, || process.kill_tree().is_ok())
}

fn not_stopped(result: Result<(), SandboxError>) -> String {
    match result {
        Err(error @ SandboxError::NotStopped(_)) => error.to_string(),
        other => panic!("expected a stop that failed, got {other:?}"),
    }
}

#[test]
fn a_stop_names_a_program_of_another_user_that_goes_on() {
    let name = "a_stop_names_a_program_of_another_user_that_goes_on";
    with_other_user(name, |sandbox, user| {
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        let stubborn = Stubborn::start(sandbox, &plan, user);
        let process = &stubborn.process;
        let registry = sandbox.registry();
        let report =
            registry.terminate_all_within(StopReason::EmergencyStop, Duration::from_secs(1));
        assert!(!report.is_clean());
        assert!(report.terminated.is_empty(), "{report:?}");
        assert!(report.already_exited.is_empty(), "{report:?}");
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert_eq!(&report.failed[0].id, process.id());
        let left = user.programs(&stubborn.marker);
        assert!(!left.is_empty(), "it was ended after all");
        let message = &report.failed[0].message;
        assert!(message.contains("still running"), "{message}");
        assert!(left.iter().all(|pid| message.contains(pid)), "{message}");

        // The program AiDEX started has ended, and a stop still knows what it left.
        finish(process);
        let message = not_stopped(process.kill_tree());
        assert!(left.iter().all(|pid| message.contains(pid)), "{message}");
        stubborn.end();
        assert!(stopped_soon(process), "nothing is left");
    });
}

/// It cannot be paused, so a stop never sees a tree that no longer changes.
#[test]
fn a_program_of_another_user_that_starts_others_is_named_too() {
    let name = "a_program_of_another_user_that_starts_others_is_named_too";
    with_other_user(name, |sandbox, user| {
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        let stubborn = Stubborn::run(sandbox, &plan, user, |marker| {
            let start = "sleep 0.2 & i=$((i + 1))";
            format!("sh -c 'i=0; while [ $i -lt 20000 ]; do {start}; done; sleep {marker}'")
        });
        let report = sandbox
            .registry()
            .terminate_all_within(StopReason::EmergencyStop, Duration::from_secs(1));
        assert_eq!(report.failed.len(), 1, "{report:?}");
        let message = &report.failed[0].message;
        assert!(message.contains("still running"), "{message}");
        let left = user.programs(&stubborn.marker);
        assert!(left.iter().any(|pid| message.contains(pid)), "{message}");
        assert!(message.len() < 200, "too long for a message: {message}");
        // It was seen as a whole, so the stop knows when all of it has ended.
        stubborn.end();
        assert!(stopped_soon(&stubborn.process), "nothing is left");
    });
}

#[test]
fn a_stop_knows_what_a_program_left_that_ended_by_itself() {
    let name = "a_stop_knows_what_a_program_left_that_ended_by_itself";
    with_other_user(name, |sandbox, user| {
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        let stubborn = Stubborn::start(sandbox, &plan, user);
        let process = &stubborn.process;
        process.close_stdin();
        assert!(finish(process).success());
        let left = user.programs(&stubborn.marker);
        let message = not_stopped(process.kill_tree());
        assert!(left.iter().all(|pid| message.contains(pid)), "{message}");
        stubborn.end();
        assert!(stopped_soon(process), "nothing is left");
    });
}

#[test]
fn a_program_that_cannot_be_stopped_does_not_hold_up_the_others() {
    let name = "a_program_that_cannot_be_stopped_does_not_hold_up_the_others";
    with_other_user(name, |sandbox, user| {
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        let stubborn = Stubborn::start(sandbox, &plan, user);
        let others = [(); 3].map(|()| {
            let marker = marker();
            let script = format!("sleep {marker} & sleep {marker}; wait");
            let process = sandbox.spawn(&plan, shell(&plan, &script)).expect("spawn");
            (process, marker)
        });
        let registry = sandbox.registry();
        // The first one to be stopped is the one that cannot be.
        assert_eq!(registry.len(), 4);
        assert_eq!(&registry.live_ids()[0], stubborn.process.id());

        thread::scope(|scope| {
            let stop =
                scope.spawn(|| registry.terminate_all_within(StopReason::EmergencyStop, LIMIT * 5));
            let ended = others
                .each_ref()
                .map(|(_, marker)| eventually(LIMIT, || processes_with_marker(marker).is_empty()));
            let waits = !stop.is_finished();
            stubborn.end();
            let report = stop.join().expect("stop");
            assert_eq!(ended, [true; 3], "they wait for the first");
            assert!(waits, "the stop does not wait for the first");
            assert!(report.is_clean(), "{report:?}");
            assert_eq!(report.terminated.len(), 4, "{report:?}");
        });
    });
}

/// As when a vault is locked: all trees are stopped, and then each once more.
#[test]
fn several_trees_that_cannot_be_stopped_share_one_wait() {
    let name = "several_trees_that_cannot_be_stopped_share_one_wait";
    with_other_user(name, |sandbox, user| {
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        let stubborn = [(); 4].map(|()| Stubborn::start(sandbox, &plan, user));
        let marker = marker();
        let script = format!("sleep {marker} & sleep {marker}; wait");
        let other = sandbox.spawn(&plan, shell(&plan, &script)).expect("spawn");

        let started = Instant::now();
        let trees = stubborn.iter().map(|stubborn| &stubborn.process);
        let mut first = ManagedProcess::kill_trees(trees.chain([&other]));
        let second = stubborn.each_ref().map(|s| s.process.kill_tree());
        let elapsed = started.elapsed();
        assert_eq!(first.pop(), Some(Ok(())));
        assert!(processes_with_marker(&marker).is_empty());
        assert_eq!(first.len(), stubborn.len());
        for (stubborn, results) in stubborn.iter().zip(first.into_iter().zip(second)) {
            let left = user.programs(&stubborn.marker);
            for message in [results.0, results.1].map(not_stopped) {
                assert!(left.iter().all(|pid| message.contains(pid)), "{message}");
            }
        }
        // In turn, the first round alone takes four times as long as one tree may take.
        assert!(elapsed < DEFAULT_TERMINATION_GRACE * 4, "{elapsed:?}");
    });
}

/// A mount of `/proc` can hide the programs of other users. Their group still tells that
/// one is left.
#[cfg(target_os = "linux")]
#[test]
fn a_stop_does_not_trust_a_list_without_other_users() {
    let name = "a_stop_does_not_trust_a_list_without_other_users";
    if std::env::var_os(RERUN).is_none() {
        if !getuid().is_root() {
            return eprintln!("skipped {name}: it needs root");
        }
        // Processes of its own, so that the mount changes nothing for the rest.
        let hide = "mount -t proc -o hidepid=2 proc /proc && \"$@\"; exit $?";
        return rerun(
            name,
            &[
                "unshare", "--mount", "--pid", "--fork", "sh", "-c", hide, "sh",
            ],
        );
    }
    with_other_user(name, |sandbox, user| {
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        let stubborn = Stubborn::start(sandbox, &plan, user);
        assert!(processes_with_marker(&stubborn.marker).len() < 2, "hidden");
        let message = not_stopped(stubborn.process.kill_tree());
        assert!(message.contains("hides the programs"), "{message}");
    });
}
