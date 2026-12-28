//! Jobs on drives that fill up, are read-only, or are unplugged, as the system reports it.
//!
//! These tests mount small file systems, which takes an administrator's rights; without
//! them they say so and end, or fail if `AIDEX_TEST_MOUNTS` is set, as it is in CI.
//! `jobs.rs` tests the same errors without a mount.

#![cfg(target_os = "linux")]

mod common;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use aidex_updater::{
    ApplyOptions, CancelToken, Checkpoint, Interrupted, Monitor, Phase, UpdateAction, UpdateError,
    UpdateSource,
    jobs::{InstallJob, JobErrorCode, JobState},
};
use common::{
    Fixture, Spec,
    jobs::{PATIENCE, Stepped, jobs, run},
};

/// Larger than what a full drive is left with below, smaller than the reserve.
const PAYLOAD: usize = 6 << 20;

fn mount(args: &[&str], at: &Path) -> bool {
    Command::new("mount")
        .args(args)
        .arg(at)
        .output()
        .is_ok_and(|output| output.status.success())
}

/// A test ends early without what it needs, but not where that must be there.
fn not_tested(reason: &str) {
    assert!(
        std::env::var_os("AIDEX_TEST_MOUNTS").is_none(),
        "not tested: {reason}"
    );
    eprintln!("not tested: {reason}");
}

/// A file system that is mounted while this lives.
struct Mounted {
    at: tempfile::TempDir,
}

impl Mounted {
    /// A small file system in memory.
    fn new(mebibytes: usize) -> Option<Self> {
        let size = format!("size={mebibytes}m,mode=0755");
        Self::with(&["-t", "tmpfs", "-o", &size, "tmpfs"])
    }

    fn with(args: &[&str]) -> Option<Self> {
        let mounted = Self {
            at: tempfile::tempdir().unwrap(),
        };
        if mount(args, mounted.at.path()) {
            return Some(mounted);
        }
        not_tested("this user cannot mount a file system");
        None
    }

    fn path(&self) -> &Path {
        self.at.path()
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        unmount(self.path());
    }
}

/// Unplug: the path is an empty folder at once, whoever still has files open.
fn unmount(at: &Path) {
    let _ = Command::new("umount").arg("-l").arg(at).output();
}

/// Unmount once nobody uses it any more. A program that another test starts at this moment
/// has the files that are open here, until it runs.
fn take_out(at: &Path) {
    let begun = Instant::now();
    loop {
        let unmounted = Command::new("umount").arg(at).output().unwrap();
        if unmounted.status.success() {
            return;
        }
        assert!(begun.elapsed() < PATIENCE, "{unmounted:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// A drive whose files are in `mounted`, with 0.1.0 installed and 0.2.0 to install.
fn drive_in(mounted: &Path) -> (Fixture, UpdateSource) {
    // `init` accepts the mounted folder like any other; nothing removes it but `Mounted`.
    let folder = tempfile::Builder::new()
        .prefix("drive")
        .tempdir_in(mounted)
        .unwrap();
    let fixture = Fixture::at(folder);
    fixture.install("0.1.0");
    let v2 = fixture.package("v2", &Spec::new("0.2.0").payload(PAYLOAD));
    (fixture, UpdateSource::LocalFile(v2))
}

fn assert_failed(job: &InstallJob, code: JobErrorCode, reason: &str, context: &str) {
    assert_eq!(job.state, JobState::Failed, "{context}: {job:?}");
    let error = job.error.as_ref().unwrap();
    assert_eq!((error.code, &*error.reason), (code, reason), "{context}");
}

fn assert_completes(fixture: &Fixture, source: &UpdateSource, context: &str) {
    let job = run(&jobs(fixture), source, fixture.root());
    assert_eq!(job.state, JobState::Completed, "{context}: {job:?}");
    assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
    assert_eq!(fixture.version_dirs().len(), 2, "{context}");
    assert!(fixture.staging_entries().is_empty(), "{context}");
}

/// Take all space but `leave` bytes. Returns the file that has it.
fn fill(folder: &Path, leave: u64) -> PathBuf {
    let path = folder.join("filler");
    let mut file = fs::File::create(&path).unwrap();
    let block = vec![0_u8; 1 << 20];
    while file.write_all(&block).is_ok() {}
    while file.write_all(&block[..512]).is_ok() {}
    let size = file.metadata().unwrap().len();
    file.set_len(size - leave).unwrap();
    path
}

#[test]
fn a_drive_without_room_for_the_package_is_refused_before_anything_is_written() {
    let Some(small) = Mounted::new(60) else {
        return;
    };
    let folder = tempfile::tempdir_in(small.path()).unwrap();
    let fixture = Fixture::at(folder);
    let v1 = fixture.package("v1", &Spec::new("0.1.0").payload(PAYLOAD));
    let v1 = UpdateSource::LocalFile(v1);
    let job = run(&jobs(&fixture), &v1, fixture.root());
    assert_failed(&job, JobErrorCode::LowSpace, "low_space", "small");
    let error = job.error.unwrap();
    let (required, available) = (
        error.required_bytes.unwrap(),
        error.available_bytes.unwrap(),
    );
    assert!(available < 60 << 20 && available > 50 << 20, "{available}");
    assert!(required > (PAYLOAD as u64) + available, "{required}");
    assert_eq!(fixture.pointer_bytes(), None);
    assert!(fixture.version_dirs().is_empty() && fixture.staging_entries().is_empty());
}

#[test]
fn a_drive_that_fills_up_at_any_step_keeps_a_whole_version_and_no_part_of_one() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let Some(mounted) = Mounted::new(110) else {
            return;
        };
        let (fixture, v2) = drive_in(mounted.path());
        let filler: Arc<Mutex<Option<PathBuf>>> = Arc::default();
        let faulty = jobs(&fixture).with_faults({
            let (filler, folder) = (Arc::clone(&filler), mounted.path().to_path_buf());
            move |reached| {
                if reached == checkpoint {
                    // While it is extracted, a part fits, and then it stops.
                    let leave = if reached == Checkpoint::JournalStaging {
                        PAYLOAD as u64 / 2
                    } else {
                        0
                    };
                    *filler.lock().unwrap() = Some(fill(&folder, leave));
                }
                Ok(())
            }
        });
        let before = (fixture.pointer_bytes(), fixture.version_dirs());
        let job = run(&faulty, &v2, fixture.root());
        // Moving a written pointer into place takes no space, and after that the new
        // version is active, whatever else there is no room for.
        let switched = checkpoint.after_switch() || checkpoint == Checkpoint::PointerWritten;
        let filler = filler.lock().unwrap().take().unwrap();
        if switched {
            assert_eq!(job.state, JobState::Completed, "{context}: {job:?}");
            assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
        } else {
            assert_failed(&job, JobErrorCode::LowSpace, "low_space", context);
            assert!(job.error.as_ref().unwrap().required_bytes.unwrap() > PAYLOAD as u64);
            assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
            assert_eq!(
                (fixture.pointer_bytes(), fixture.version_dirs()),
                before,
                "{context}"
            );
            // Still full, it is refused at once, and says the same.
            let again = run(&jobs(&fixture), &v2, fixture.root());
            assert_failed(&again, JobErrorCode::LowSpace, "low_space", context);
        }
        assert!(fixture.staging_entries().is_empty(), "{context}");
        fs::remove_file(filler).unwrap();
        assert_completes(&fixture, &v2, context);
    }
}

#[test]
fn the_version_that_is_there_needs_no_room_unless_it_is_damaged() {
    let Some(mounted) = Mounted::new(110) else {
        return;
    };
    let (fixture, v2) = drive_in(mounted.path());
    assert_completes(&fixture, &v2, "first");
    let other = Spec::new("0.2.0").payload(PAYLOAD).tag("other");
    let other = UpdateSource::LocalFile(fixture.package("other", &other));
    fill(mounted.path(), 1 << 20);
    let before = (fixture.pointer_bytes(), fixture.version_dirs());

    let same = run(&jobs(&fixture), &v2, fixture.root());
    assert_eq!(same.state, JobState::Completed, "{same:?}");
    assert!(!same.damaged);
    assert_eq!(same.report.unwrap().action, UpdateAction::UpToDate);
    assert_eq!(same.phase, Phase::Activate);
    let job = run(&jobs(&fixture), &other, fixture.root());
    assert_failed(&job, JobErrorCode::NotNewer, "not_newer", "other build");
    assert!(!job.damaged);
    assert_eq!((fixture.pointer_bytes(), fixture.version_dirs()), before);

    let versions = fixture.root().join("app/versions");
    let active = before.1.iter().find(|name| name.starts_with("0.2.0"));
    fs::write(versions.join(active.unwrap()).join("bundle.sig"), "damaged").unwrap();
    for source in [&v2, &other] {
        let job = run(&jobs(&fixture), source, fixture.root());
        assert_failed(&job, JobErrorCode::LowSpace, "low_space", "damaged");
        assert!(job.damaged);
        assert_eq!((fixture.pointer_bytes(), fixture.version_dirs()), before);
    }
}

#[test]
fn a_read_only_drive_is_not_touched() {
    let Some(mounted) = Mounted::new(110) else {
        return;
    };
    let (fixture, v2) = drive_in(mounted.path());
    let before = (fixture.pointer_bytes(), fixture.version_dirs());
    assert!(mount(&["-o", "remount,ro"], mounted.path()));
    let jobs_here = jobs(&fixture);
    let job = run(&jobs_here, &v2, fixture.root());
    assert_failed(&job, JobErrorCode::ReadOnly, "read_only", "remounted");
    assert_eq!((fixture.pointer_bytes(), fixture.version_dirs()), before);
    assert!(fixture.staging_entries().is_empty());
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
    assert_eq!(jobs_here.history(fixture.root()).unwrap(), []);
    assert!(mount(&["-o", "remount,rw"], mounted.path()));
    assert_completes(&fixture, &v2, "writable again");
}

/// What a system does with a drive that reports errors: from one moment to the next, nothing
/// can be written any more, whoever has files open.
#[test]
fn a_drive_that_turns_read_only_at_any_step_keeps_a_whole_version() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let disk = tempfile::NamedTempFile::new().unwrap();
        disk.as_file().set_len(110 << 20).unwrap();
        let image = disk.path().to_str().unwrap();
        let formatted = Command::new("mkfs.ext4").args(["-q", image]).output();
        if !formatted.is_ok_and(|output| output.status.success()) {
            return not_tested("mkfs.ext4 is not available");
        }
        let plugged_in = ["-o", "loop", image];
        let Some(mounted) = Mounted::with(&plugged_in) else {
            return;
        };
        let (fixture, v2) = drive_in(mounted.path());
        let stepped = Stepped::new(&fixture);
        let id = stepped.jobs.start(v2.clone(), fixture.root()).unwrap().id;
        stepped.until(checkpoint);
        assert!(mount(&["-o", "remount,abort"], mounted.path()), "{context}");
        let job = stepped.finish(&id);
        let expected = if checkpoint.after_switch() {
            assert_eq!(job.state, JobState::Completed, "{context}: {job:?}");
            "0.2.0"
        } else {
            assert_failed(&job, JobErrorCode::ReadOnly, "read_only", context);
            "0.1.0"
        };
        assert_eq!(fixture.active_version().as_deref(), Some(expected));
        let again = run(&jobs(&fixture), &v2, fixture.root());
        assert_failed(&again, JobErrorCode::ReadOnly, "read_only", context);

        // Taken out and put in again.
        take_out(mounted.path());
        assert!(mount(&plugged_in, mounted.path()), "{context}");
        assert_eq!(fixture.active_version().as_deref(), Some(expected));
        assert_completes(&fixture, &v2, context);
    }
}

/// A stick with a drive, and the folder of the computer that it is plugged in at, which is
/// the root of the drive. The same file system is mounted twice: once as the stick itself,
/// and once in that folder.
struct Plugged<'a> {
    stick: &'a Mounted,
    port: PathBuf,
}

impl<'a> Plugged<'a> {
    fn new(stick: &'a Mounted, port: &Path) -> Self {
        let plugged = Self {
            stick,
            port: port.to_path_buf(),
        };
        plugged.plug_in();
        plugged
    }

    fn plug_in(&self) {
        let stick = self.stick.path().to_str().unwrap();
        assert!(mount(&["--bind", stick], &self.port));
    }

    fn unplug(&self) {
        unmount(&self.port);
    }

    /// The drive is gone, and nothing was written where it was.
    fn assert_nothing_left(&self, context: &str) {
        assert!(!is_mounted(&self.port), "{context}: it is still plugged in");
        let left: Vec<_> = fs::read_dir(&self.port).unwrap().flatten().collect();
        assert!(left.is_empty(), "{context}: {left:?}");
    }
}

impl Drop for Plugged<'_> {
    fn drop(&mut self) {
        self.unplug();
    }
}

fn is_mounted(at: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |path: &Path| fs::metadata(path).unwrap().dev();
    device(at) != device(at.parent().unwrap())
}

/// A drive whose root is the folder that `stick` is plugged in at, with 0.1.0 installed.
/// The folder is unplugged before it is removed, if this is taken apart in this order.
fn drive_at_port(stick: &Mounted) -> (Plugged<'_>, Fixture) {
    let port = tempfile::tempdir().unwrap();
    let plugged = Plugged::new(stick, port.path());
    let fixture = Fixture::at(port);
    fixture.install("0.1.0");
    (plugged, fixture)
}

/// The version that is active after a drive went away at `checkpoint` of an update.
fn active_after(checkpoint: Checkpoint) -> Option<&'static str> {
    Some(if checkpoint.after_switch() {
        "0.2.0"
    } else {
        "0.1.0"
    })
}

#[test]
fn an_unplugged_drive_ends_the_job_and_nothing_is_written_where_it_was() {
    for cancel in [false, true] {
        for (index, checkpoint) in Checkpoint::APPLY.into_iter().enumerate() {
            let context = format!("{} {cancel}", checkpoint.as_str());
            let Some(stick) = Mounted::new(110) else {
                return;
            };
            let (plugged, fixture) = drive_at_port(&stick);
            let v2 = fixture.package("v2", &Spec::new("0.2.0").payload(PAYLOAD));
            let v2 = UpdateSource::LocalFile(v2);
            let stepped = Stepped::new(&fixture);
            let id = stepped.jobs.start(v2.clone(), fixture.root()).unwrap().id;
            stepped.until(checkpoint);
            // From the sixth on it is too late, and the job goes on until it needs the drive.
            let in_time = cancel && index < 5;
            assert!(!cancel || stepped.jobs.cancel(&id) == in_time, "{context}");
            plugged.unplug();
            let job = stepped.finish(&id);
            if in_time {
                assert_eq!(job.state, JobState::Cancelled, "{context}: {job:?}");
            } else {
                assert_failed(&job, JobErrorCode::DriveRemoved, "drive_removed", &context);
            }
            plugged.assert_nothing_left(&context);
            plugged.plug_in();
            assert_eq!(
                fixture.active_version().as_deref(),
                active_after(checkpoint),
                "{context}"
            );
            assert_completes(&fixture, &v2, &context);
            drop(plugged);
        }
    }
}

/// Between any two blocks of an update, also in the middle of a file.
#[test]
fn a_drive_unplugged_while_it_is_written_to_leaves_nothing_where_it_was() {
    let Some(stick) = Mounted::new(110) else {
        return;
    };
    let (plugged, fixture) = drive_at_port(&stick);
    let spec = Spec::new("0.2.0").payload(700 * 1024);
    let sources = [
        UpdateSource::Directory(fixture.bundle_dir("dir", &spec, true)),
        UpdateSource::LocalFile(fixture.package("archive", &spec)),
    ];
    for source in &sources {
        for cancel in [false, true] {
            for unplug_at in 0.. {
                let context = format!("{source:?} {cancel} {unplug_at}");
                let token = CancelToken::new();
                let mut reports = 0;
                let result = fixture.updater().apply_monitored(
                    source,
                    &ApplyOptions::default(),
                    Monitor {
                        cancel: &token,
                        progress: &mut |_| {
                            if reports == unplug_at {
                                assert!(!cancel || token.cancel());
                                plugged.unplug();
                            }
                            reports += 1;
                        },
                        checkpoint: &mut |_| Ok(()),
                    },
                );
                if reports <= unplug_at {
                    result.unwrap();
                    assert!(unplug_at > 10, "{context}");
                    break;
                }
                let error = result.unwrap_err();
                assert_eq!(matches!(error, UpdateError::Cancelled), cancel, "{context}");
                assert!(
                    cancel || matches!(error, UpdateError::DriveRemoved),
                    "{context}: {error}"
                );
                plugged.assert_nothing_left(&context);
                plugged.plug_in();
                fixture.updater().recover().unwrap();
                assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
                assert!(fixture.staging_entries().is_empty(), "{context}");
            }
            // Back to the first version, and as if the second had never been there.
            fixture.updater().rollback(&Default::default()).unwrap();
            let second = fixture.version_dirs().pop().unwrap();
            fs::remove_dir_all(fixture.root().join("app/versions").join(second)).unwrap();
        }
    }
    drop(plugged);
}

/// Another drive that is plugged in at the same place is not the one of the job.
#[test]
fn a_drive_that_is_exchanged_for_another_is_left_as_it_is() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let (Some(stick), Some(other)) = (Mounted::new(110), Mounted::new(110)) else {
            return;
        };
        let (plugged, fixture) = drive_at_port(&stick);
        let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
        plugged.unplug();
        let exchanged = Plugged::new(&other, fixture.root());
        let options = aidex_drive::InitOptions {
            require_removable: false,
        };
        aidex_drive::init_with(fixture.root(), options).unwrap();
        fixture.install("0.1.0");
        let before = fixture.tree();
        exchanged.unplug();
        plugged.plug_in();

        let stepped = Stepped::new(&fixture);
        let id = stepped.jobs.start(v2.clone(), fixture.root()).unwrap().id;
        stepped.until(checkpoint);
        plugged.unplug();
        exchanged.plug_in();
        let job = stepped.finish(&id);
        assert_failed(&job, JobErrorCode::DriveRemoved, "drive_removed", context);
        assert_eq!(fixture.tree(), before, "{context}");

        exchanged.unplug();
        plugged.plug_in();
        assert_eq!(
            fixture.active_version().as_deref(),
            active_after(checkpoint),
            "{context}"
        );
        assert_completes(&fixture, &v2, context);
        drop((exchanged, plugged));
    }
}

#[test]
fn a_rollback_writes_nothing_where_its_drive_was() {
    let Some(stick) = Mounted::new(110) else {
        return;
    };
    let (plugged, fixture) = drive_at_port(&stick);
    fixture.install("0.2.0");
    for checkpoint in Checkpoint::ROLLBACK {
        let context = checkpoint.as_str();
        let before = fixture.active_version();
        let error = fixture
            .updater()
            .rollback_with(&Default::default(), &mut |reached| {
                if reached == checkpoint {
                    plugged.unplug();
                }
                Ok(())
            })
            .unwrap_err();
        assert!(matches!(error, UpdateError::DriveRemoved), "{error}");
        plugged.assert_nothing_left(context);
        plugged.plug_in();
        assert_eq!(
            fixture.active_version() != before,
            checkpoint.after_switch(),
            "{context}"
        );
        // Also what has to be finished is.
        fixture.updater().recover().unwrap();
        fixture.updater().rollback(&Default::default()).unwrap();
        assert_eq!(fixture.version_dirs().len(), 2, "{context}");
    }
    drop(plugged);
}

/// Unplug the drive this long after `work` began. Whenever that is: either the work was
/// done before, or it says that the drive is gone, and nothing is written where it was.
fn unplug_during<T: Send>(
    plugged: &Plugged<'_>,
    work: impl Fn() -> Result<T, UpdateError> + Sync,
    then: impl Fn(&str),
) {
    for microseconds in [0, 100, 1_000, 5_000, 20_000, 50_000, 100_000, 200_000] {
        let context = format!("{microseconds} microseconds");
        let result = thread::scope(|scope| {
            let worker = scope.spawn(&work);
            thread::sleep(Duration::from_micros(microseconds));
            unmount(&plugged.port);
            worker.join().unwrap()
        });
        if let Err(error) = result {
            assert!(
                matches!(error, UpdateError::DriveRemoved),
                "{context}: {error}"
            );
        }
        plugged.assert_nothing_left(&context);
        plugged.plug_in();
        then(&context);
    }
}

#[test]
fn a_check_writes_nothing_where_its_drive_was() {
    let Some(stick) = Mounted::new(110) else {
        return;
    };
    let (plugged, fixture) = drive_at_port(&stick);
    let v2 = fixture.package("v2", &Spec::new("0.2.0").payload(PAYLOAD));
    let v2 = UpdateSource::LocalFile(v2);
    let updater = fixture.updater();
    let check = || updater.check(&v2, &ApplyOptions::default());
    unplug_during(&plugged, check, |context| {
        fixture.updater().recover().unwrap();
        assert!(fixture.staging_entries().is_empty(), "{context}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
    });
    assert_completes(&fixture, &v2, "after all checks");
    drop(plugged);
}

#[test]
fn a_recovery_writes_nothing_where_its_drive_was() {
    let Some(stick) = Mounted::new(110) else {
        return;
    };
    let (plugged, fixture) = drive_at_port(&stick);
    let updater = fixture.updater();
    let v2 = fixture.package("v2", &Spec::new("0.2.0").payload(PAYLOAD));
    let v2 = UpdateSource::LocalFile(v2);
    let interrupt = || {
        let error = updater
            .apply_with(&v2, &ApplyOptions::default(), &mut |reached| {
                if reached == Checkpoint::PointerSwitched {
                    return Err(Interrupted);
                }
                Ok(())
            })
            .unwrap_err();
        assert!(matches!(error, UpdateError::Interrupted(_)), "{error}");
    };
    interrupt();
    unplug_during(
        &plugged,
        || updater.recover(),
        |context| {
            updater.recover().unwrap();
            assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
            assert!(fixture.staging_entries().is_empty(), "{context}");
            updater.rollback(&Default::default()).unwrap();
            let second = fixture.version_dirs().pop().unwrap();
            fs::remove_dir_all(fixture.root().join("app/versions").join(second)).unwrap();
            interrupt();
        },
    );
    drop(plugged);
}
