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
};

use aidex_updater::{
    Checkpoint, Phase, UpdateAction, UpdateSource,
    jobs::{InstallJob, JobErrorCode, JobState},
};
use common::{
    Fixture, Spec,
    jobs::{Stepped, jobs, run},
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
        let unmounted = Command::new("umount").arg(mounted.path()).status();
        assert!(unmounted.unwrap().success(), "{context}");
        assert!(mount(&plugged_in, mounted.path()), "{context}");
        assert_eq!(fixture.active_version().as_deref(), Some(expected));
        assert_completes(&fixture, &v2, context);
    }
}

/// The same file system is mounted twice: once as the stick itself, and once as the place
/// where it is plugged in.
#[test]
fn an_unplugged_drive_ends_the_job_and_nothing_is_written_where_it_was() {
    let Some(stick) = Mounted::new(110) else {
        return;
    };
    let port = tempfile::tempdir().unwrap();
    let port = fs::canonicalize(port.path()).unwrap();
    fs::create_dir_all(&port).unwrap();
    let plug_in = {
        let (stick, port) = (stick.path().to_path_buf(), port.clone());
        move || {
            assert!(mount(&["--bind", stick.to_str().unwrap()], &port));
        }
    };
    let cancelled = Checkpoint::APPLY[..5].iter().map(|early| (*early, true));
    let unplugged = Checkpoint::APPLY.iter().map(|any| (*any, false));
    for (checkpoint, cancel) in cancelled.chain(unplugged) {
        let context = checkpoint.as_str();
        plug_in();
        let (fixture, v2) = drive_in(&port);
        let stepped = Stepped::new(&fixture);
        let id = stepped.jobs.start(v2.clone(), fixture.root()).unwrap().id;
        stepped.until(checkpoint);
        assert!(!cancel || stepped.jobs.cancel(&id), "{context}");
        unmount(&port);
        let job = stepped.finish(&id);
        if cancel {
            assert_eq!(job.state, JobState::Cancelled, "{context}: {job:?}");
        } else {
            assert_failed(&job, JobErrorCode::DriveRemoved, "drive_removed", context);
        }
        let left = fs::read_dir(&port).unwrap().count();
        assert_eq!(left, 0, "{context}: written to the empty mount point");
        plug_in();
        let expected = if checkpoint.after_switch() {
            "0.2.0"
        } else {
            "0.1.0"
        };
        assert_eq!(
            fixture.active_version().as_deref(),
            Some(expected),
            "{context}"
        );
        assert_completes(&fixture, &v2, context);
        drop(fixture);
        unmount(&port);
    }
}
