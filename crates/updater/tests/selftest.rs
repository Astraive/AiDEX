//! The real process self-test runs the staged `aidex` and `aidexd` (a test stand-in)
//! with `AIDEX_DRIVE_ROOT` and refuses the update when they fail or hang.

mod common;

use std::{
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use aidex_updater::{
    ApplyOptions, Phase, ProcessSelfTest, UpdateError, UpdateSource, UpdaterConfig,
    jobs::{InstallJobs, JobState},
};
use common::{
    Fixture, Spec,
    jobs::{PATIENCE, run},
};

fn process_config(fixture: &Fixture, timeout: Duration) -> UpdaterConfig {
    UpdaterConfig::new(fixture.trust()).with_self_test(Arc::new(ProcessSelfTest { timeout }))
}

fn process_updater(fixture: &Fixture, timeout: Duration) -> aidex_updater::Updater {
    fixture.updater_with(process_config(fixture, timeout))
}

#[test]
fn the_staged_binaries_pass_the_process_self_test() {
    let fixture = Fixture::new();
    let package = fixture.package("good", &Spec::new("0.3.0").real_binaries());
    let report = process_updater(&fixture, Duration::from_secs(60))
        .apply(&UpdateSource::LocalFile(package), &ApplyOptions::default())
        .unwrap();
    let commands: Vec<_> = report
        .self_test
        .unwrap()
        .commands
        .into_iter()
        .map(|command| (command.command, command.exit_code))
        .collect();
    assert_eq!(
        commands,
        [
            ("aidex --version".to_owned(), Some(0)),
            ("aidexd --version".to_owned(), Some(0)),
            ("aidex doctor --json".to_owned(), Some(1)),
        ]
    );
    assert_eq!(fixture.active_version().as_deref(), Some("0.3.0"));
}

#[test]
fn a_failing_or_hanging_staged_binary_stops_the_update() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = fixture.pointer_bytes();
    let failing = fixture.package("fail", &Spec::new("0.2.0-selftest-fail").real_binaries());
    let error = process_updater(&fixture, Duration::from_secs(60))
        .apply(&UpdateSource::LocalFile(failing), &ApplyOptions::default())
        .unwrap_err();
    assert!(
        matches!(&error, UpdateError::SelfTestFailed { command, .. } if command == "aidex --version"),
        "{error}"
    );
    assert_eq!(fixture.pointer_bytes(), before);

    let hanging = fixture.package("hang", &Spec::new("0.2.0-selftest-hang").real_binaries());
    let started = Instant::now();
    let error = process_updater(&fixture, Duration::from_secs(2))
        .apply(&UpdateSource::LocalFile(hanging), &ApplyOptions::default())
        .unwrap_err();
    assert!(
        matches!(&error, UpdateError::SelfTestFailed { detail, .. } if detail.contains("did not finish")),
        "{error}"
    );
    assert!(started.elapsed() < Duration::from_secs(60));
    assert_eq!(fixture.pointer_bytes(), before);
    assert!(fixture.staging_entries().is_empty());
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
}

#[test]
fn a_job_cancelled_while_a_staged_binary_runs_ends_it_and_changes_nothing() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = (fixture.pointer_bytes(), fixture.version_dirs());
    // Nothing but the cancel ends this program while the test waits.
    let jobs = InstallJobs::new(process_config(&fixture, PATIENCE * 10));
    let hanging = fixture.package("hang", &Spec::new("0.2.0-selftest-hang").real_binaries());
    let hanging = UpdateSource::LocalFile(hanging);
    let id = jobs.start(hanging, fixture.root()).unwrap().id;
    let marker = fixture.root().join("selftest-hang.pid");
    let begun = Instant::now();
    let pid = loop {
        // It is written to its end once it has the line break.
        match fs::read_to_string(&marker) {
            Ok(pid) if pid.ends_with('\n') => break pid.trim().to_owned(),
            _ => thread::sleep(Duration::from_millis(5)),
        }
        let job = jobs.status(&id).unwrap();
        assert_eq!(job.state, JobState::Running, "{job:?}");
        assert!(begun.elapsed() < PATIENCE, "the program did not start");
    };
    assert!(is_running(&pid), "{pid}");

    assert!(jobs.cancel(&id));
    let job = jobs.wait(&id, PATIENCE).unwrap();
    assert_eq!(job.state, JobState::Cancelled, "{job:?}");
    assert_eq!((job.phase, &job.error), (Phase::Test, &None));
    assert!(!is_running(&pid), "{pid} still runs");
    assert!(fixture.staging_entries().is_empty());
    assert_eq!((fixture.pointer_bytes(), fixture.version_dirs()), before);
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));

    let good = fixture.package("good", &Spec::new("0.3.0").real_binaries());
    let job = run(&jobs, &UpdateSource::LocalFile(good), fixture.root());
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    assert_eq!(fixture.active_version().as_deref(), Some("0.3.0"));
}

#[cfg(unix)]
fn is_running(pid: &str) -> bool {
    let asked = std::process::Command::new("kill")
        .args(["-0", pid])
        .output();
    asked.unwrap().status.success()
}

#[cfg(windows)]
fn is_running(pid: &str) -> bool {
    let filter = format!("PID eq {pid}");
    let listed = std::process::Command::new("tasklist")
        .args(["/NH", "/FO", "CSV", "/FI", &filter])
        .output();
    String::from_utf8_lossy(&listed.unwrap().stdout).contains(&format!("\"{pid}\""))
}
