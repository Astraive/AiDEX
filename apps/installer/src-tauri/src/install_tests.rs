//! Installing signed packages in the folder of a standard install. Portable targets differ
//! only in where they are; `target.rs` tests which drives are accepted.

use crate::{
    fixture::{Bundle, Fixture},
    install::{Check, InstallPlan, Setup},
    target::Target,
};
use aidex_updater::{
    jobs::{InstallJob, JobErrorCode, JobState, KEEP_RECEIPTS},
    UpdateAction,
};
use std::{
    fs,
    path::Path,
    sync::{mpsc, Mutex},
    thread,
    time::{Duration, Instant},
};

const HERE: Target = Target::Standard;
/// Long enough for a loaded machine; every wait ends as soon as the job does.
const PATIENCE: Duration = Duration::from_secs(120);

fn wait(setup: &Setup, id: &str) -> InstallJob {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let job = setup.status(id).unwrap();
        if job.state != JobState::Running {
            return job;
        }
        assert!(Instant::now() < deadline, "{job:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn install(setup: &Setup, package: &Path) -> InstallJob {
    let job = setup.start(&HERE, package).unwrap();
    let ended = wait(setup, &job.id);
    assert_eq!(ended.state, JobState::Completed, "{ended:?}");
    ended
}

/// The version that AiDEX starts with, and the one before it.
fn installed(setup: &Setup) -> (Option<String>, Option<String>) {
    let installation = setup.inspect(&HERE).unwrap().installation;
    installation.map_or((None, None), |found| (found.version, found.previous))
}

fn version(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn kinds(plan: &InstallPlan) -> Vec<(Check, &'static str)> {
    plan.problems
        .iter()
        .map(|problem| (problem.check, problem.error.kind))
        .collect()
}

/// Change a file of the only version at `root`.
fn damage(root: impl AsRef<Path>) {
    let versions = root.as_ref().join("app/versions");
    let mut versions = fs::read_dir(versions).unwrap();
    let version = versions.next().unwrap().unwrap().path();
    fs::write(version.join("licenses/aidex/LICENSE"), "changed").unwrap();
}

/// Setup whose installs stop before the new version is tried, until `go` is dropped.
fn halting(fixture: &Fixture) -> (Setup, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (reached, at_test) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let ends = Mutex::new((reached, wait));
    let config = fixture.config_that(move || {
        let (reached, wait) = &*ends.lock().unwrap();
        // The test may have seen enough.
        let _ = reached.send(());
        let _ = wait.recv();
    });
    let setup = Setup::new(config, Some(fixture.local_data()));
    (setup, at_test, go)
}

#[test]
fn a_signed_package_is_installed_and_then_upgraded() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let first = fixture.archive("first", &Bundle::new("0.1.0"));

    let plan = setup.check(&HERE, &first).unwrap();
    assert_eq!(kinds(&plan), []);
    assert_eq!(plan.action, Some(UpdateAction::Install));
    assert_eq!(plan.package.unwrap().version, "0.1.0");
    assert!(plan.free_bytes.is_some());
    assert!(!fixture.local_data().exists(), "a check writes nothing");

    let job = install(&setup, &first);
    assert_eq!(job.report.unwrap().version, "0.1.0");
    assert!(job.bytes_total > 0);
    assert_eq!(job.bytes_done, job.bytes_total);
    let found = setup.inspect(&HERE).unwrap().installation.unwrap();
    assert_eq!((found.version, found.previous), (version("0.1.0"), None));
    assert!(Path::new(&found.launcher.unwrap()).is_file());
    assert!(!found.desktop && !found.unfinished && !found.running);
    assert_eq!(setup.current(), None);

    let second = fixture.bundle("second", &Bundle::new("0.2.0"));
    let plan = setup.check(&HERE, &second).unwrap();
    assert_eq!(plan.action, Some(UpdateAction::Upgrade));
    assert_eq!(install(&setup, &second).report.unwrap().version, "0.2.0");
    assert_eq!(installed(&setup), (version("0.2.0"), version("0.1.0")));
}

#[test]
fn the_same_version_is_checked_and_repaired() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let package = fixture.archive("package", &Bundle::new("0.1.0"));
    install(&setup, &package);

    let plan = setup.check(&HERE, &package).unwrap();
    assert_eq!(plan.action, Some(UpdateAction::UpToDate));
    let again = install(&setup, &package).report.unwrap();
    assert_eq!(again.action, UpdateAction::UpToDate);

    damage(fixture.standard_root());
    let repaired = install(&setup, &package).report.unwrap();
    assert_eq!(repaired.action, UpdateAction::Repair);
    assert_eq!(installed(&setup), (version("0.1.0"), None));
}

#[test]
fn an_older_package_is_refused_and_named() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    install(&setup, &fixture.archive("new", &Bundle::new("0.2.0")));
    let older = fixture.archive("old", &Bundle::new("0.1.0"));
    let plan = setup.check(&HERE, &older).unwrap();
    assert_eq!(kinds(&plan), [(Check::Version, "not_newer")]);
    assert_eq!(plan.action, None);
    let message = &plan.problems[0].error.message;
    assert!(
        message.contains("0.2.0") && message.contains("0.1.0"),
        "{message}"
    );
    assert_eq!(setup.start(&HERE, &older).unwrap_err().kind, "not_newer");
    assert_eq!(installed(&setup), (version("0.2.0"), None));
}

#[test]
fn another_build_of_the_version_that_is_there_is_announced_and_replaces_only_a_damaged_one() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let first = fixture.archive("first", &Bundle::new("0.1.0"));
    install(&setup, &first);
    assert!(!setup.check(&HERE, &first).unwrap().other_build);

    let rebuilt = fixture.archive("rebuilt", &Bundle::new("0.1.0").rebuilt());
    let plan = setup.check(&HERE, &rebuilt).unwrap();
    assert_eq!(plan.action, Some(UpdateAction::UpToDate));
    assert!(plan.other_build);
    assert_eq!(kinds(&plan), []);
    let job = setup.start(&HERE, &rebuilt).unwrap();
    let error = wait(&setup, &job.id).error.unwrap();
    assert_eq!(error.code, JobErrorCode::NotNewer);
    assert!(error.message.contains("not damaged"), "{}", error.message);
    assert_eq!(installed(&setup), (version("0.1.0"), None));

    damage(fixture.standard_root());
    let repaired = install(&setup, &rebuilt).report.unwrap();
    assert_eq!(repaired.action, UpdateAction::Repair);
    assert!(!setup.check(&HERE, &rebuilt).unwrap().other_build);

    let newer = fixture.archive("newer", &Bundle::new("0.2.0"));
    assert!(!setup.check(&HERE, &newer).unwrap().other_build);
}

#[test]
fn nothing_is_written_for_a_package_that_is_not_accepted() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let unsigned = fixture.archive("unsigned", &Bundle::new("0.1.0").unsigned());
    let huge = fixture.bundle("huge", &Bundle::new("0.1.0").claiming(1 << 60));
    let changed = fixture.bundle("changed", &Bundle::new("0.1.0"));
    let manifest = changed.join("bundle.json");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace("0.1.0", "0.1.1")).unwrap();
    let missing = fixture.folder("empty").join("aidex.zip");

    for (package, check, kind) in [
        (&unsigned, Check::Package, "not_signed"),
        (&huge, Check::Space, "low_space"),
        (&changed, Check::Package, "damaged"),
        (&missing, Check::Package, "no_package"),
    ] {
        let plan = setup.check(&HERE, package).unwrap();
        assert_eq!(kinds(&plan), [(check, kind)]);
        assert_eq!(setup.start(&HERE, package).unwrap_err().kind, kind);
        assert!(!fixture.local_data().exists(), "{kind}");
    }
    let error = setup.start(&HERE, &huge).unwrap_err();
    assert!(error.data.required_bytes > error.data.available_bytes);
}

#[test]
fn a_package_that_changed_after_it_was_signed_fails_and_changes_nothing() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    install(&setup, &fixture.archive("first", &Bundle::new("0.1.0")));
    let second = fixture.bundle("second", &Bundle::new("0.2.0"));
    fs::write(second.join("licenses/aidex/LICENSE"), "changed").unwrap();

    let job = setup.start(&HERE, &second).unwrap();
    let job = wait(&setup, &job.id);
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.error.unwrap().code, JobErrorCode::Damaged);
    assert_eq!(installed(&setup), (version("0.1.0"), None));
    assert_eq!(setup.launch(&job.id).unwrap_err().kind, "not_installed");
}

#[test]
fn a_running_install_is_the_only_one_and_can_be_cancelled() {
    let fixture = Fixture::new();
    install(
        &fixture.setup(),
        &fixture.archive("first", &Bundle::new("0.1.0")),
    );
    let (setup, at_test, go) = halting(&fixture);
    let second = fixture.archive("second", &Bundle::new("0.2.0"));
    let job = setup.start(&HERE, &second).unwrap();
    at_test.recv_timeout(PATIENCE).unwrap();

    assert!(setup.is_busy());
    assert_eq!(setup.current().unwrap().id, job.id);
    assert_eq!(setup.start(&HERE, &second).unwrap_err().kind, "busy");
    assert_eq!(setup.launch(&job.id).unwrap_err().kind, "not_installed");
    assert!(setup.cancel(&job.id));
    drop(go);
    assert_eq!(wait(&setup, &job.id).state, JobState::Cancelled);
    assert!(!setup.is_busy());
    assert_eq!(setup.current(), None);
    assert!(!setup.cancel(&job.id), "it is over");
    assert_eq!(installed(&setup), (version("0.1.0"), None));

    install(&setup, &second);
    assert_eq!(installed(&setup), (version("0.2.0"), version("0.1.0")));
    assert_eq!(setup.status("other").unwrap_err().kind, "unknown_install");
}

#[test]
fn closing_setup_ends_the_install_and_leaves_the_target_in_order() {
    let fixture = Fixture::new();
    let (setup, at_test, go) = halting(&fixture);
    let package = fixture.archive("package", &Bundle::new("0.1.0"));
    let job = setup.start(&HERE, &package).unwrap();
    at_test.recv_timeout(PATIENCE).unwrap();

    // It waits no longer than it is told to.
    setup.stop(Duration::from_millis(50));
    assert!(setup.is_busy());
    drop(go);
    setup.stop(PATIENCE);
    assert!(!setup.is_busy());
    assert_eq!(setup.status(&job.id).unwrap().state, JobState::Cancelled);
    let staging = fixture.standard_root().join("app/staging");
    let left = fs::read_dir(staging).map_or(0, Iterator::count);
    assert_eq!(left, 0, "nothing half-copied is left");
    assert_eq!(setup.inspect(&HERE).unwrap().installation, None);
}

#[test]
fn a_target_keeps_only_the_newest_receipts() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let package = fixture.archive("package", &Bundle::new("0.1.0"));
    for _ in 0..=KEEP_RECEIPTS {
        install(&setup, &package);
    }
    let receipts = fixture.standard_root().join(".aidex/runtime/install-jobs");
    assert_eq!(fs::read_dir(receipts).unwrap().count(), KEEP_RECEIPTS);
}

#[cfg(unix)]
#[test]
fn opening_aidex_runs_the_launcher_of_the_target() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let works = Bundle::new("0.1.0").launcher("pwd -P > logs/opened\nexit 0");
    let job = install(&setup, &fixture.archive("works", &works));
    setup.launch(&job.id).unwrap();
    let root = fixture.standard_root();
    let opened = fs::read_to_string(root.join("logs/opened")).unwrap();
    assert_eq!(Path::new(opened.trim_end()), root);

    let fails = Bundle::new("0.2.0").launcher("echo 'no screen' >&2\nexit 3");
    let job = install(&setup, &fixture.archive("fails", &fails));
    let error = setup.launch(&job.id).unwrap_err();
    assert_eq!(error.kind, "launch_failed");
    assert!(error.message.contains(root.join("aidex").to_str().unwrap()));
    let detail = error.data.detail.unwrap();
    assert!(detail.contains("no screen"), "{detail}");
}

#[cfg(unix)]
#[test]
fn opening_aidex_writes_its_log_to_a_new_file_only() {
    let fixture = Fixture::new();
    let setup = fixture.setup();
    let says = Bundle::new("0.1.0").launcher("echo 'no screen' >&2\nexit 3");
    let job = install(&setup, &fixture.archive("package", &says));
    let logs = fixture.standard_root().join("logs");
    let log = logs.join("setup-launch.log");
    let mine = fixture.folder("home").join("letter.txt");
    fs::write(&mine, "my letter").unwrap();
    std::os::unix::fs::symlink(&mine, &log).unwrap();

    let detail = |setup: &Setup| setup.launch(&job.id).unwrap_err().data.detail.unwrap();
    assert!(detail(&setup).contains("no screen"));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "my letter");
    assert!(fs::symlink_metadata(&log).unwrap().is_file());
    assert_eq!(fs::read_to_string(&log).unwrap(), "no screen\n");

    // The next start begins a new one, also if the name cannot be freed.
    fs::remove_file(&log).unwrap();
    fs::create_dir(&log).unwrap();
    assert!(detail(&setup).contains("no screen"));
    let second = fs::read_to_string(logs.join("setup-launch-2.log")).unwrap();
    assert_eq!(second, "no screen\n");
}

/// What a person sees who picked a drive with a write-protect switch, or a full one.
#[cfg(target_os = "linux")]
mod mounted {
    use super::*;
    use crate::target;
    use aidex_updater::{jobs::InstallJobs, Checkpoint, Interrupted, UpdateSource};
    use std::process::Command;

    /// A small file system that is mounted while this lives.
    struct Mounted(tempfile::TempDir);

    impl Mounted {
        /// `None` without the rights of an administrator.
        fn new(options: &str) -> Option<Self> {
            let mounted = Self(tempfile::tempdir().unwrap());
            let done = Command::new("mount")
                .args(["-t", "tmpfs", "-o", options, "tmpfs"])
                .arg(mounted.0.path())
                .output()
                .is_ok_and(|output| output.status.success());
            if !done {
                eprintln!("not tested: this user cannot mount a file system");
            }
            done.then_some(mounted)
        }
    }

    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = Command::new("umount").arg("-l").arg(self.0.path()).output();
        }
    }

    #[test]
    fn a_target_that_cannot_take_it_is_named_before_anything_is_copied() {
        let fixture = Fixture::new();
        let package = fixture.archive("package", &Bundle::new("0.1.0"));
        for (options, check, kind) in [
            ("size=1g,ro", Check::Target, "read_only"),
            ("size=1m", Check::Space, "low_space"),
        ] {
            let Some(drive) = Mounted::new(options) else {
                return;
            };
            let setup = Setup::new(fixture.config(), Some(drive.0.path().into()));
            let plan = setup.check(&HERE, &package).unwrap();
            assert_eq!(kinds(&plan), [(check, kind)]);
            assert_eq!(setup.start(&HERE, &package).unwrap_err().kind, kind);
            assert_eq!(fs::read_dir(drive.0.path()).unwrap().count(), 0, "{kind}");
        }
    }

    /// The bytes of the large file in the packages below.
    const LARGE: usize = 30 << 20;

    /// Fill the drive until `leave` bytes are free.
    fn fill(drive: &Mounted, leave: u64) {
        let free = aidex_drive::available_bytes(drive.0.path()).unwrap();
        let photos = vec![7; usize::try_from(free - leave).unwrap()];
        fs::write(drive.0.path().join("photos"), photos).unwrap();
    }

    #[test]
    fn an_interrupted_install_can_be_finished_where_its_copy_takes_the_room() {
        let fixture = Fixture::new();
        let package = fixture.archive("package", &Bundle::new("0.1.0").large(LARGE));
        // The copy is complete, or it is in the place of a version that nothing selects.
        for killed_at in [Checkpoint::Staged, Checkpoint::VersionCommitted] {
            let Some(drive) = Mounted::new("size=160m") else {
                return;
            };
            let setup = Setup::new(fixture.config(), Some(drive.0.path().into()));
            let needed = setup.check(&HERE, &package).unwrap().package.unwrap();
            let needed = needed.required_bytes;
            let root = target::prepare(&HERE, Some(drive.0.path())).unwrap();
            let killed = InstallJobs::new(fixture.config()).with_faults(move |at| {
                if at == killed_at {
                    return Err(Interrupted);
                }
                Ok(())
            });
            let source = UpdateSource::from_path(&package).unwrap();
            let job = killed.start(source, &root).unwrap();
            let job = killed.wait(&job.id, PATIENCE).unwrap();
            assert_eq!(job.state, JobState::Interrupted, "{job:?}");
            fill(&drive, needed - (10 << 20));

            let plan = setup.check(&HERE, &package).unwrap();
            assert!(plan.target.installation.as_ref().unwrap().unfinished);
            assert!(plan.target.volume.free_bytes.unwrap() < needed);
            assert_eq!(kinds(&plan), [], "{killed_at:?}: {:?}", plan.free_bytes);
            // All of the copy, and nothing that is not there.
            let free = plan.free_bytes.unwrap();
            assert!((needed..needed + LARGE as u64).contains(&free), "{free}");
            assert_eq!(install(&setup, &package).report.unwrap().version, "0.1.0");
            assert_eq!(installed(&setup), (version("0.1.0"), None));
        }
    }

    #[test]
    fn a_full_drive_takes_no_other_version_but_the_one_on_it_can_be_checked() {
        let fixture = Fixture::new();
        let package = fixture.archive("package", &Bundle::new("0.1.0").large(LARGE));
        let newer = fixture.archive("newer", &Bundle::new("0.2.0").large(LARGE));
        let Some(drive) = Mounted::new("size=160m") else {
            return;
        };
        let setup = Setup::new(fixture.config(), Some(drive.0.path().into()));
        install(&setup, &package);
        fill(&drive, 1 << 20);

        let plan = setup.check(&HERE, &newer).unwrap();
        assert_eq!(kinds(&plan), [(Check::Space, "low_space")]);
        let plan = setup.check(&HERE, &package).unwrap();
        assert_eq!(kinds(&plan), []);
        let checked = install(&setup, &package).report.unwrap();
        assert_eq!(checked.action, UpdateAction::UpToDate);

        // A damaged one stays as it is and says what it needs.
        damage(setup.check(&HERE, &package).unwrap().target.root);
        let job = setup.start(&HERE, &package).unwrap();
        let job = wait(&setup, &job.id);
        assert!(job.damaged);
        let error = job.error.unwrap();
        assert_eq!(error.code, JobErrorCode::LowSpace);
        assert!(error.required_bytes > error.available_bytes);
        assert_eq!(installed(&setup), (version("0.1.0"), None));
    }
}
