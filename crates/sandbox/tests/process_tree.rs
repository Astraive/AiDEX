//! Process-tree termination: grandchildren die on kill, drop, timeout, registry stop,
//! and when the launched program exits.

mod common;

use std::time::Duration;

use aidex_sandbox::{
    EnforcementPlan, KillReason, ManagedProcess, ProcessRegistry, ResourceLimits, Sandbox,
    SandboxError, SandboxLevel, StopReason,
};
use common::{
    HELPER, eventually, finish, marker_gone, processes_with_marker, request, sandbox, shell,
    workspace,
};

/// A per-test number that appears in the command line of every process in the tree.
fn marker(index: u64) -> String {
    (5_000_000 + u64::from(std::process::id() % 100_000) * 100 + index).to_string()
}

/// A shell with one background and one foreground long-running grandchild.
fn grandchildren(plan: &EnforcementPlan, marker: &str) -> aidex_sandbox::CommandSpec {
    if cfg!(windows) {
        shell(
            plan,
            &format!("start /b ping -n {marker} 127.0.0.1 >nul & ping -n {marker} 127.0.0.1 >nul"),
        )
    } else {
        shell(plan, &format!("sleep {marker} & sleep {marker}; wait"))
    }
}

/// Spawn the tree and wait until the shell and both grandchildren are running.
fn spawn_tree(sandbox: &Sandbox, plan: &EnforcementPlan, marker: &str) -> ManagedProcess {
    let process = sandbox
        .spawn(plan, grandchildren(plan, marker))
        .expect("spawn");
    assert!(
        eventually(Duration::from_secs(20), || processes_with_marker(marker)
            .len()
            >= 3),
        "tree did not start: {:?}",
        processes_with_marker(marker)
    );
    process
}

#[test]
fn kill_tree_terminates_grandchildren() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let marker = marker(1);
    let process = spawn_tree(&sandbox, &plan, &marker);
    let tree = processes_with_marker(&marker);
    process.kill_tree().expect("kill");
    let status = finish(&process);
    assert_eq!(status.killed_by, Some(KillReason::Requested));
    assert!(!status.success());
    assert!(
        marker_gone(&marker),
        "survivors: {:?}",
        processes_with_marker(&marker)
    );
    assert!(tree.iter().all(|pid| !common::alive(*pid)));
}

#[test]
fn dropping_the_handle_terminates_the_tree() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let marker = marker(2);
    let process = spawn_tree(&sandbox, &plan, &marker);
    drop(process);
    assert!(
        marker_gone(&marker),
        "survivors: {:?}",
        processes_with_marker(&marker)
    );
}

#[test]
fn wall_timeout_terminates_the_tree() {
    let workspace = workspace();
    let sandbox = sandbox();
    let request = request(SandboxLevel::Brokered, &workspace).with_limits(ResourceLimits {
        wall_timeout: Some(Duration::from_secs(5)),
        ..ResourceLimits::default()
    });
    let plan = sandbox.negotiate(&request).expect("plan");
    let marker = marker(3);
    let process = spawn_tree(&sandbox, &plan, &marker);
    let status = finish(&process);
    assert_eq!(status.killed_by, Some(KillReason::WallTimeout));
    assert!(status.elapsed >= Duration::from_secs(5), "{status:?}");
    assert!(status.elapsed < Duration::from_secs(40), "{status:?}");
    assert!(
        marker_gone(&marker),
        "survivors: {:?}",
        processes_with_marker(&marker)
    );
}

#[test]
fn registry_terminate_all_stops_every_tree() {
    let workspace = workspace();
    let registry = ProcessRegistry::new();
    let sandbox = Sandbox::with_registry(HELPER, registry.clone());
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let (first_marker, second_marker) = (marker(4), marker(5));
    let first = spawn_tree(&sandbox, &plan, &first_marker);
    let second = spawn_tree(&sandbox, &plan, &second_marker);
    assert_eq!(registry.len(), 2);

    let report = registry.terminate_all(StopReason::EmergencyStop);
    assert!(report.is_clean(), "{report:?}");
    assert_eq!(report.terminated.len(), 2, "{report:?}");
    assert!(report.terminated.contains(first.id()));
    assert!(report.terminated.contains(second.id()));
    for process in [&first, &second] {
        assert_eq!(
            finish(process).killed_by,
            Some(KillReason::Stopped(StopReason::EmergencyStop))
        );
    }
    assert!(marker_gone(&first_marker));
    assert!(marker_gone(&second_marker));
    assert!(registry.is_empty());
}

/// A cancelled call and an emergency stop end the same programs at the same moment.
#[test]
fn stops_that_overlap_count_each_tree_once() {
    let workspace = workspace();
    let registry = ProcessRegistry::new();
    let sandbox = Sandbox::with_registry(HELPER, registry.clone());
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let markers = [16, 17, 18, 19].map(marker);
    let trees = markers
        .each_ref()
        .map(|marker| spawn_tree(&sandbox, &plan, marker));
    // Six stops at once are slow where each has to run `ps`.
    let limit = Duration::from_secs(60);
    let (first, second) = std::thread::scope(|scope| {
        let stop = || registry.terminate_all_within(StopReason::EmergencyStop, limit);
        let stops = [scope.spawn(stop), scope.spawn(stop)];
        for tree in &trees {
            scope.spawn(|| assert!(eventually(limit, || tree.kill_tree().is_ok())));
        }
        let [first, second] = stops.map(|stop| stop.join().expect("stop"));
        (first, second)
    });
    for report in [first, second] {
        // One that a call ended before the stop began is not in its report.
        assert!(report.is_clean(), "{report:?}");
        assert!(report.already_exited.is_empty(), "{report:?}");
        let mut counted = report.terminated.clone();
        counted.sort();
        counted.dedup();
        assert_eq!(counted.len(), report.terminated.len(), "{report:?}");
    }
    for (tree, marker) in trees.iter().zip(&markers) {
        assert!(finish(tree).killed_by.is_some());
        assert!(marker_gone(marker));
    }
    assert!(registry.is_empty());
}

#[test]
fn shutdown_closes_the_registry_until_reopened() {
    let workspace = workspace();
    let registry = ProcessRegistry::new();
    let sandbox = Sandbox::with_registry(HELPER, registry.clone());
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let marker = marker(6);
    let process = spawn_tree(&sandbox, &plan, &marker);
    let report = registry.shutdown(StopReason::DriveRemoved);
    assert_eq!(report.terminated, vec![process.id().clone()]);
    assert!(marker_gone(&marker));
    assert!(!registry.is_accepting());
    assert!(matches!(
        sandbox.spawn(&plan, shell(&plan, "exit 0")),
        Err(SandboxError::RegistryClosed)
    ));
    registry.reopen();
    let process = sandbox
        .spawn(&plan, shell(&plan, "exit 0"))
        .expect("spawn after reopen");
    assert!(finish(&process).success());
}

#[test]
fn leftover_descendants_die_when_the_program_exits() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let marker = marker(7);
    let script = if cfg!(windows) {
        format!("start /b ping -n {marker} 127.0.0.1 >nul & ping -n 3 127.0.0.1 >nul & exit 0")
    } else {
        format!("sleep {marker} & sleep 2; exit 0")
    };
    let process = sandbox.spawn(&plan, shell(&plan, &script)).expect("spawn");
    let status = finish(&process);
    assert!(status.success(), "{status:?}");
    assert!(
        marker_gone(&marker),
        "survivors: {:?}",
        processes_with_marker(&marker)
    );
}

/// Job control gives each program a process group of its own, as a CLI does that runs
/// every command in its own session.
#[cfg(unix)]
fn with_own_groups(script: &str) -> aidex_sandbox::CommandSpec {
    aidex_sandbox::CommandSpec::new("/bin/bash").args(["-c", &format!("set -m; {script}")])
}

#[cfg(unix)]
#[test]
fn a_stop_reaches_programs_outside_the_process_group() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let stops: [fn(&Sandbox, ManagedProcess); 3] = [
        |_, process| process.kill_tree().expect("kill"),
        |_, process| drop(process),
        |sandbox, _process| {
            let report = sandbox.registry().terminate_all(StopReason::EmergencyStop);
            assert!(report.is_clean(), "{report:?}");
        },
    ];
    for (stop, index) in stops.into_iter().zip(10..) {
        let marker = marker(index);
        // On Linux also one whose own starter has ended.
        let orphan = if cfg!(target_os = "linux") {
            format!("(sleep {marker} &); ")
        } else {
            String::new()
        };
        let script = format!("{orphan}sleep {marker} & wait");
        let process = sandbox
            .spawn(&plan, with_own_groups(&script))
            .expect("spawn");
        let programs = 2 + usize::from(!orphan.is_empty());
        assert!(
            eventually(Duration::from_secs(20), || {
                processes_with_marker(&marker).len() == programs
                    && process.member_pids().expect("members") == [process.pid()]
            }),
            "{index}: {:?}",
            processes_with_marker(&marker)
        );
        let tree = process.tree_pids().expect("tree");
        for pid in processes_with_marker(&marker) {
            assert!(tree.contains(&pid), "{index}: {pid} not in {tree:?}");
        }
        stop(&sandbox, process);
        assert!(
            marker_gone(&marker),
            "{index}: survivors {:?}",
            processes_with_marker(&marker)
        );
    }
}

/// Its environment does not name the tree any more, as with a service that writes its
/// title over it. The program AiDEX started is then still known to have it.
#[cfg(target_os = "linux")]
#[test]
fn a_stop_reaches_a_detached_program_without_the_environment_of_the_tree() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let (detached, own) = (marker(14), marker(15));
    let script = format!("(env -i sleep {detached} > /dev/null 2>&1 &); sleep {own}; :");
    let process = sandbox
        .spawn(&plan, with_own_groups(&script))
        .expect("spawn");
    // Bash and the two programs are left, so what started the first one has ended.
    assert!(eventually(Duration::from_secs(20), || {
        [&detached, &own].map(|marker| processes_with_marker(marker).len()) == [2, 2]
    }));
    process.kill_tree().expect("kill");
    assert!(marker_gone(&own));
    assert!(
        marker_gone(&detached),
        "survivors {:?}",
        processes_with_marker(&detached)
    );
}

/// A program that detached itself is left alone when its starter ends by itself, and a
/// stop still finds it then.
#[cfg(target_os = "linux")]
#[test]
fn a_detached_program_goes_on_until_a_stop() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let marker = marker(13);
    let script = format!("(sleep {marker} > /dev/null 2>&1 &); exit 0");
    let process = sandbox
        .spawn(&plan, with_own_groups(&script))
        .expect("spawn");
    assert!(finish(&process).success());
    let left = processes_with_marker(&marker);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(common::alive(left[0]));
    process.kill_tree().expect("kill");
    assert!(marker_gone(&marker));
}

/// A program whose first thread ends at once, while another one goes on.
#[cfg(target_os = "linux")]
const WITHOUT_FIRST_THREAD: &str = r#"
#include <pthread.h>
#include <unistd.h>
static void *go_on(void *unused) { sleep(600); return unused; }
int main(void) {
    pthread_t thread;
    if (pthread_create(&thread, 0, go_on, 0)) return 1;
    pthread_exit(0);
}
"#;

/// Linux lists such a program as one that has ended, and shows no environment for it.
#[cfg(target_os = "linux")]
#[test]
fn a_stop_reaches_a_program_without_its_first_thread() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let program = workspace.work.join("program");
    let source = program.with_extension("c");
    std::fs::write(&source, WITHOUT_FIRST_THREAD).expect("source");
    // Rust links this test with the same compiler, so every machine that builds it has it.
    let built = std::process::Command::new("cc")
        .arg("-pthread")
        .args([source.as_path(), "-o".as_ref(), &program])
        .status();
    assert!(built.expect("cc").success());
    let threads = |pid: &str| {
        let threads = std::fs::read_dir(format!("/proc/{pid}/task"));
        threads.map_or(0, Iterator::count)
    };
    // While its starter runs, and once nothing but the environment tells whose it is.
    for (then, ends) in [("wait", false), ("exit 0", true)] {
        let script = format!("'{}' > /dev/null 2>&1 & echo $!; {then}", program.display());
        let process = sandbox
            .spawn(&plan, with_own_groups(&script))
            .expect("spawn");
        let output = || String::from_utf8_lossy(&process.output_so_far().stdout.bytes).into_owned();
        assert!(eventually(Duration::from_secs(20), || output().ends_with('\n')));
        let pid = output().trim().to_owned();
        let first_ended = || {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"));
            stat.expect("it runs").contains(") Z ")
        };
        assert!(eventually(Duration::from_secs(20), first_ended));
        assert_eq!(threads(&pid), 2, "{then}");
        if ends {
            assert!(finish(&process).success());
        }
        let tree = process.tree_pids().expect("tree");
        assert!(
            tree.contains(&pid.parse().expect("pid")),
            "{then}: {tree:?}"
        );
        process.kill_tree().expect("kill");
        assert!(threads(&pid) < 2, "{then}: it goes on");
    }
}

#[test]
fn member_pids_lists_the_running_tree() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let marker = marker(8);
    let process = spawn_tree(&sandbox, &plan, &marker);
    let members = process.member_pids().expect("members");
    assert!(members.contains(&process.pid()), "{members:?}");
    for pid in processes_with_marker(&marker) {
        assert!(members.contains(&pid), "{pid} not in {members:?}");
    }
    process.kill_tree().expect("kill");
    finish(&process);
    // A killed program is listed until the system has collected it.
    assert!(eventually(Duration::from_secs(20), || {
        process.member_pids().expect("members").is_empty()
    }));
}

#[test]
fn exit_codes_are_reported() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    let process = sandbox.spawn(&plan, shell(&plan, "exit 7")).expect("spawn");
    let status = finish(&process);
    assert_eq!(status.code, Some(7));
    assert_eq!(status.killed_by, None);
    assert!(!status.success());
    assert!(status.output_complete);
}

#[test]
fn spawn_fails_closed_when_the_working_directory_vanished() {
    let workspace = workspace();
    let sandbox = sandbox();
    let plan = sandbox
        .negotiate(&request(SandboxLevel::Brokered, &workspace))
        .expect("plan");
    std::fs::remove_dir_all(&workspace.work).expect("remove cwd");
    match sandbox.spawn(&plan, shell(&plan, "exit 0")) {
        Err(SandboxError::Spawn(_)) => {}
        other => panic!("expected Spawn error, got {other:?}"),
    }
    assert!(sandbox.registry().is_empty());
}
