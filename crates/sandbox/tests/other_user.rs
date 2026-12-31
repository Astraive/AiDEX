//! A stop cannot end a program that runs as another user, as `sudo` starts one, and must
//! say so. These tests need such a program: see `common/other_user.rs`.
#![cfg(unix)]

mod common;
#[path = "common/other_user.rs"]
mod other_user;

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use aidex_sandbox::{
    DEFAULT_TERMINATION_GRACE, EnforcementPlan, ManagedProcess, ProcessRegistry, Sandbox,
    SandboxError, SandboxLevel, StopReason, TerminationReport,
};
use common::{HELPER, eventually, finish, processes_with_marker, request, shell, workspace};
use other_user::{OtherUser, marker};

/// Generous: only a program that hangs reaches it.
const LIMIT: Duration = Duration::from_secs(60);

/// For a stop that cannot succeed, and so takes this long.
const SHORT: Duration = Duration::from_secs(1);

fn with_other_user(test: &str, check: impl FnOnce(&Sandbox, &EnforcementPlan, &OtherUser)) {
    other_user::with_other_user(test, Path::new(HELPER), |helper, user| {
        let sandbox = Sandbox::with_registry(helper, ProcessRegistry::new());
        let workspace = workspace();
        let plan = sandbox
            .negotiate(&request(SandboxLevel::Brokered, &workspace))
            .expect("plan");
        check(&sandbox, &plan, user);
    });
}

/// The other user's program in a tree. It is ended with this value.
struct Stubborn<'a> {
    user: &'a OtherUser,
    marker: String,
}

impl<'a> Stubborn<'a> {
    /// Start a tree with such a program. The tree goes on until its input is closed.
    fn start(
        sandbox: &Sandbox,
        plan: &EnforcementPlan,
        user: &'a OtherUser,
    ) -> (ManagedProcess, Self) {
        Self::run(sandbox, plan, user, |marker| format!("sleep {marker}"))
    }

    /// As [`Self::start`], with a `program` that has the given marker in its command line.
    fn run(
        sandbox: &Sandbox,
        plan: &EnforcementPlan,
        user: &'a OtherUser,
        program: impl Fn(&str) -> String,
    ) -> (ManagedProcess, Self) {
        let marker = marker();
        let command = user.shell(&program(&marker));
        let script = format!("{command} > /dev/null 2>&1 & read line; exit 0");
        let process = sandbox
            .spawn_interactive(plan, shell(plan, &script))
            .expect("spawn");
        let stubborn = Self { user, marker };
        let started = || !stubborn.programs().is_empty();
        assert!(eventually(LIMIT, started), "the other user's program");
        (process, stubborn)
    }

    fn programs(&self) -> Vec<String> {
        self.user.programs(&self.marker)
    }

    /// Whether `message` names each of its programs, and there is one.
    fn is_named_in(&self, message: &str) -> bool {
        let left = self.programs();
        assert!(!left.is_empty(), "it was ended after all");
        left.iter().all(|pid| message.contains(pid))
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

/// A stop does not wait for a program of another user, and that may take a moment to end.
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
    with_other_user(name, |sandbox, plan, user| {
        let (process, stubborn) = Stubborn::start(sandbox, plan, user);
        let registry = sandbox.registry();
        let report = registry.terminate_all_within(StopReason::EmergencyStop, SHORT);
        assert!(!report.is_clean());
        assert!(report.terminated.is_empty(), "{report:?}");
        assert!(report.already_exited.is_empty(), "{report:?}");
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert_eq!(&report.failed[0].id, process.id());
        let message = &report.failed[0].message;
        assert!(message.contains("still running"), "{message}");
        assert!(stubborn.is_named_in(message), "{message}");

        // The program AiDEX started has ended, and a stop still knows what it left.
        finish(&process);
        let message = not_stopped(process.kill_tree());
        assert!(stubborn.is_named_in(&message), "{message}");
        stubborn.end();
        assert!(stopped_soon(&process), "nothing is left");
    });
}

/// It cannot be paused, so a stop never sees a tree that no longer changes.
#[test]
fn a_program_of_another_user_that_starts_others_is_named_too() {
    let name = "a_program_of_another_user_that_starts_others_is_named_too";
    with_other_user(name, |sandbox, plan, user| {
        let (process, stubborn) = Stubborn::run(sandbox, plan, user, |marker| {
            let start = "sleep 0.2 & i=$((i + 1))";
            format!("sh -c 'i=0; while [ $i -lt 20000 ]; do {start}; done; sleep {marker}'")
        });
        let report = sandbox
            .registry()
            .terminate_all_within(StopReason::EmergencyStop, SHORT);
        assert_eq!(report.failed.len(), 1, "{report:?}");
        let message = &report.failed[0].message;
        assert!(message.contains("still running"), "{message}");
        let left = stubborn.programs();
        assert!(left.iter().any(|pid| message.contains(pid)), "{message}");
        assert!(message.len() < 200, "too long for a message: {message}");
        // It was seen as a whole, so the stop knows when all of it has ended.
        stubborn.end();
        assert!(stopped_soon(&process), "nothing is left");
    });
}

#[test]
fn a_stop_knows_what_a_program_left_that_ended_by_itself() {
    let name = "a_stop_knows_what_a_program_left_that_ended_by_itself";
    with_other_user(name, |sandbox, plan, user| {
        let (process, stubborn) = Stubborn::start(sandbox, plan, user);
        process.close_stdin();
        assert!(finish(&process).success());
        let message = not_stopped(process.kill_tree());
        assert!(stubborn.is_named_in(&message), "{message}");
        stubborn.end();
        assert!(stopped_soon(&process), "nothing is left");
    });
}

#[test]
fn a_program_that_cannot_be_stopped_does_not_hold_up_the_others() {
    let name = "a_program_that_cannot_be_stopped_does_not_hold_up_the_others";
    with_other_user(name, |sandbox, plan, user| {
        let (process, stubborn) = Stubborn::start(sandbox, plan, user);
        let others = [(); 3].map(|()| {
            let marker = marker();
            let script = format!("sleep {marker} & sleep {marker}; wait");
            let process = sandbox.spawn(plan, shell(plan, &script)).expect("spawn");
            (process, marker)
        });
        let registry = sandbox.registry();
        // The first one to be stopped is the one that cannot be.
        assert_eq!(registry.len(), 4);
        assert_eq!(&registry.live_ids()[0], process.id());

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

/// Nothing is gained by it, and when several trees are stopped in turn, as for the runs
/// that wait for an approval, the waits would add up.
#[test]
fn a_stop_of_one_tree_does_not_wait_for_a_program_of_another_user() {
    let name = "a_stop_of_one_tree_does_not_wait_for_a_program_of_another_user";
    with_other_user(name, |sandbox, plan, user| {
        let trees = [(); 4].map(|()| Stubborn::start(sandbox, plan, user));
        let started = Instant::now();
        let results = trees.each_ref().map(|(process, _)| process.kill_tree());
        let elapsed = started.elapsed();
        for ((_, stubborn), result) in trees.iter().zip(results) {
            let message = not_stopped(result);
            assert!(stubborn.is_named_in(&message), "{message}");
        }
        assert!(elapsed < DEFAULT_TERMINATION_GRACE, "{elapsed:?}");
    });
}

/// An emergency stop first cancels what runs, and nobody looks how that ends.
#[test]
fn a_report_has_what_a_cancelled_call_left() {
    let name = "a_report_has_what_a_cancelled_call_left";
    with_other_user(name, |sandbox, plan, user| {
        let registry = sandbox.registry();
        let stop = || registry.terminate_all_within(StopReason::EmergencyStop, SHORT);
        let failed = |report: &TerminationReport, stubborn: &Stubborn| {
            assert_eq!(report.failed.len(), 1, "{report:?}");
            assert!(report.terminated.is_empty(), "{report:?}");
            assert!(report.already_exited.is_empty(), "{report:?}");
            let message = &report.failed[0].message;
            assert!(stubborn.is_named_in(message), "{message}");
            report.failed[0].id.clone()
        };
        let (process, stubborn) = Stubborn::start(sandbox, plan, user);
        let id = process.id().clone();
        not_stopped(process.kill_tree());
        finish(&process);
        assert!(registry.is_empty(), "the target has ended");
        assert_eq!(failed(&stop(), &stubborn), id);
        // Nobody can ask the handle any more.
        drop(process);
        assert_eq!(failed(&stop(), &stubborn), id);
        // What is over by now is not a part of the report.
        stubborn.end();
        assert!(eventually(LIMIT, || stubborn.programs().is_empty()));
        let report = stop();
        let all = [report.terminated, report.already_exited].concat();
        assert!(report.failed.is_empty() && all.is_empty(), "{all:?}");

        // The same while the first stop still waits.
        let (process, stubborn) = Stubborn::start(sandbox, plan, user);
        thread::scope(|scope| {
            let first = scope.spawn(|| registry.terminate_all_within(StopReason::Cancelled, LIMIT));
            finish(&process);
            let id = failed(&stop(), &stubborn);
            assert_eq!(&id, process.id());
            assert!(!first.is_finished(), "the first stop does not wait");
            stubborn.end();
            let report = first.join().expect("stop");
            assert_eq!(report.terminated, [id], "{report:?}");
            assert!(report.is_clean(), "{report:?}");
        });
    });
}

/// A mount of `/proc` can hide the programs of other users. Their group still tells that
/// one is left.
#[cfg(target_os = "linux")]
#[test]
fn a_stop_does_not_trust_a_list_without_other_users() {
    let name = "a_stop_does_not_trust_a_list_without_other_users";
    if !other_user::is_rerun() {
        if other_user::own_id() != "0" {
            return other_user::skip(name, "it needs root");
        }
        // Processes of its own, so that the mount changes nothing for the rest.
        let hide = "mount -t proc -o hidepid=2 proc /proc && \"$@\"; exit $?";
        return other_user::rerun(
            name,
            Path::new(HELPER),
            &[
                "unshare", "--mount", "--pid", "--fork", "sh", "-c", hide, "sh",
            ],
        );
    }
    with_other_user(name, |sandbox, plan, user| {
        let (process, stubborn) = Stubborn::start(sandbox, plan, user);
        assert!(processes_with_marker(&stubborn.marker).len() < 2, "hidden");
        let started = Instant::now();
        let message = not_stopped(process.kill_tree());
        assert!(message.contains("hides the programs"), "{message}");
        // The group tells that nothing is left in it that a stop could end.
        assert!(started.elapsed() < DEFAULT_TERMINATION_GRACE, "it waited");
    });
}
