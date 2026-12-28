//! One install, update, or rollback per drive at a time, whichever program runs it.
//!
//! The operating system's lock on `.aidex/runtime/install.lock` decides. It ends with the
//! process that holds it, so a killed install blocks nobody. `app/update.lock` is a record
//! of the holder that others can show; it is removed when the work is over, and one that
//! is found while the lock is free was left behind by a crash.
//!
//! On a file system without locks the record decides, because it is created exclusively.
//! There a crash leaves the drive locked until someone who knows that nothing else is
//! running takes it over ([`InstallLock::take_over`]).
//!
//! `install.lock` is a file of the drive: a link in its place, which would lock (or create) a
//! file somewhere else, is refused, and so is anything that is not a file.

use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use aidex_core::Timestamp;
use aidex_drive::{DriveError, DrivePaths};

use crate::{BundleError, folder::ensure_drive_dir};

/// The lock, in the drive's `.aidex/runtime/`. The file is never removed.
const LOCK_FILE_NAME: &str = "install.lock";
/// The record of who holds the lock, in the drive's `app/`.
pub const LOCK_RECORD_FILE_NAME: &str = "update.lock";
/// The lock a daemon holds for as long as it runs, in the drive's `.aidex/runtime/`.
pub const DAEMON_LOCK_FILE_NAME: &str = "daemon.lock";

/// The right to change what is installed on a drive; held until dropped.
#[derive(Debug)]
pub struct InstallLock {
    /// `None` where the file system has no locks.
    file: Option<File>,
    record: PathBuf,
    abandoned: bool,
}

impl InstallLock {
    /// Take the drive for `work` (such as `update upd_…`), or say who has it
    /// ([`BundleError::Busy`]).
    pub fn acquire(paths: &DrivePaths, work: &str) -> Result<Self, BundleError> {
        take(paths, work, false).map(|(lock, _)| lock)
    }

    /// [`acquire`](Self::acquire) that also returns the record a crashed holder left.
    ///
    /// `alone` says that no other process can be working on the drive. It matters only
    /// where the file system has no locks: only then may a record be taken for a leftover.
    pub fn take_over(
        paths: &DrivePaths,
        work: &str,
        alone: bool,
    ) -> Result<(Self, Option<String>), BundleError> {
        take(paths, work, alone)
    }

    /// End as a killed process does: the lock is free, the record stays (fault injection).
    pub fn abandon(mut self) {
        self.abandoned = true;
    }
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        if !self.abandoned {
            let _ = fs::remove_file(&self.record);
        }
        if let Some(file) = &self.file {
            // Closing the file is not enough while a program that is just being started
            // still has a copy of its handle.
            let _ = fs2::FileExt::unlock(file);
        }
    }
}

/// Whether a daemon runs on the drive; also `true` if it is this process. A file system
/// without locks never says so. No daemon runs where its lock is not a file, because it
/// refuses to.
pub fn daemon_is_running(paths: &DrivePaths) -> bool {
    let path = paths.runtime_state().join(DAEMON_LOCK_FILE_NAME);
    if !matches!(is_file(&path), Ok(true)) {
        return false;
    }
    File::open(path).is_ok_and(|file| match fs2::FileExt::try_lock_shared(&file) {
        Ok(()) => {
            let _ = fs2::FileExt::unlock(&file);
            false
        }
        Err(error) => error.raw_os_error() == fs2::lock_contended_error().raw_os_error(),
    })
}

/// Whether there is a file at `path`. Fails for a link, or anything else that is there:
/// opening it could reach another file, or wait forever.
fn is_file(path: &Path) -> Result<bool, BundleError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(DriveError::UnsafeComponent(path.to_path_buf()).into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(BundleError::io(
            format!("cannot inspect `{}`", path.display()),
            error,
        )),
    }
}

fn take(
    paths: &DrivePaths,
    work: &str,
    alone: bool,
) -> Result<(InstallLock, Option<String>), BundleError> {
    let app = ensure_drive_dir(paths, &paths.app())?;
    let record = app.join(LOCK_RECORD_FILE_NAME);
    let path = ensure_drive_dir(paths, &paths.runtime_state())?.join(LOCK_FILE_NAME);
    is_file(&path)?;
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| BundleError::io(format!("cannot open `{}`", path.display()), error))?;
    let file = match fs2::FileExt::try_lock_exclusive(&file) {
        Ok(()) => Some(file),
        Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
            return Err(BundleError::Busy {
                holder: read_record(&record),
            });
        }
        Err(_) => None,
    };
    take_record(file, record, work, alone)
}

/// Write the record of a holder that has the lock (`file`), or on a file system without
/// locks take the drive by creating the record.
fn take_record(
    file: Option<File>,
    record: PathBuf,
    work: &str,
    alone: bool,
) -> Result<(InstallLock, Option<String>), BundleError> {
    let locked = file.is_some();
    let left_behind = if locked || alone {
        remove_record(&record)?
    } else {
        None
    };
    let text = format!(
        "{work} by process {} since {}",
        std::process::id(),
        Timestamp::now().as_str()
    );
    let created = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&record)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    match created {
        Err(error) if !locked && error.kind() == ErrorKind::AlreadyExists => {
            return Err(BundleError::Busy {
                holder: read_record(&record),
            });
        }
        Err(error) if !locked => {
            return Err(BundleError::io(
                format!("cannot create `{}`", record.display()),
                error,
            ));
        }
        // With the lock, the record is only a courtesy to others.
        _ => {}
    }
    let lock = InstallLock {
        file,
        record,
        abandoned: false,
    };
    Ok((lock, left_behind))
}

/// Remove a leftover record and return its text.
fn remove_record(record: &Path) -> Result<Option<String>, BundleError> {
    let metadata = match fs::symlink_metadata(record) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(BundleError::io(
                format!("cannot inspect `{}`", record.display()),
                error,
            ));
        }
    };
    let (holder, removed) = if metadata.is_dir() {
        ("not a regular file".to_owned(), fs::remove_dir(record))
    } else {
        (read_record(record), fs::remove_file(record))
    };
    removed
        .map_err(|error| BundleError::io(format!("cannot remove `{}`", record.display()), error))?;
    Ok(Some(holder))
}

fn read_record(record: &Path) -> String {
    let mut bytes = Vec::new();
    if fs::symlink_metadata(record).is_ok_and(|metadata| metadata.is_file()) {
        let _ = File::open(record).and_then(|file| file.take(512).read_to_end(&mut bytes));
    }
    let text: String = String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if text.is_empty() {
        "the holder is not recorded".to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive() -> (tempfile::TempDir, DrivePaths) {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join(aidex_drive::MANIFEST_FILE_NAME),
            aidex_drive::DriveManifest::current().to_json().unwrap(),
        )
        .unwrap();
        let paths = DrivePaths::open(root.path()).unwrap();
        (root, paths)
    }

    #[test]
    fn only_one_holder_at_a_time_and_others_learn_who_it_is() {
        let (_root, paths) = drive();
        let record = paths.app().join(LOCK_RECORD_FILE_NAME);
        let held = InstallLock::acquire(&paths, "install one").unwrap();
        for refused in [
            InstallLock::acquire(&paths, "install two").unwrap_err(),
            InstallLock::take_over(&paths, "recovery", true).unwrap_err(),
        ] {
            assert!(
                matches!(&refused, BundleError::Busy { holder }
                    if holder.starts_with("install one by process ")),
                "{refused}"
            );
        }
        assert!(record.exists(), "a refusal leaves the record alone");
        drop(held);
        assert!(!record.exists());
        drop(InstallLock::acquire(&paths, "install two").unwrap());
    }

    #[test]
    fn a_crashed_holder_blocks_nobody_and_its_record_is_returned_once() {
        let (_root, paths) = drive();
        InstallLock::acquire(&paths, "install one")
            .unwrap()
            .abandon();
        assert!(paths.app().join(LOCK_RECORD_FILE_NAME).exists());
        let (lock, left) = InstallLock::take_over(&paths, "recovery", false).unwrap();
        assert!(left.unwrap().starts_with("install one by process "));
        drop(lock);
        let (_lock, left) = InstallLock::take_over(&paths, "recovery", false).unwrap();
        assert_eq!(left, None);
    }

    /// Whatever is there is left as it is, and nothing is locked or created elsewhere.
    #[test]
    fn a_lock_that_is_not_a_file_of_the_drive_is_refused() {
        type Put = fn(&Path, &Path);
        let kinds: &[(&str, Put)] = &[
            ("a folder", |at, _| fs::create_dir(at).unwrap()),
            #[cfg(unix)]
            ("a link", |at, elsewhere| {
                fs::write(elsewhere, "mine").unwrap();
                std::os::unix::fs::symlink(elsewhere, at).unwrap();
            }),
            #[cfg(unix)]
            ("a link to nothing", |at, elsewhere| {
                std::os::unix::fs::symlink(elsewhere, at).unwrap();
            }),
            #[cfg(unix)]
            ("a pipe", |at, _| {
                let made = std::process::Command::new("mkfifo").arg(at).status();
                assert!(made.unwrap().success());
            }),
        ];
        for (kind, put) in kinds {
            let (_root, paths) = drive();
            let outside = tempfile::tempdir().unwrap();
            let elsewhere = outside.path().join("file");
            let runtime = paths.ensure_dir(&paths.runtime_state()).unwrap();
            put(&runtime.join(LOCK_FILE_NAME), &elsewhere);
            put(&runtime.join(DAEMON_LOCK_FILE_NAME), &elsewhere);
            let there = fs::read(&elsewhere).ok();
            for alone in [false, true] {
                let refused = InstallLock::take_over(&paths, "install", alone).unwrap_err();
                assert!(
                    matches!(&refused, BundleError::Drive(DriveError::UnsafeComponent(at))
                        if at.ends_with(LOCK_FILE_NAME)),
                    "{kind}: {refused}"
                );
            }
            assert!(!daemon_is_running(&paths), "{kind}");
            assert_eq!(fs::read(&elsewhere).ok(), there, "{kind}");
            assert!(!paths.app().join(LOCK_RECORD_FILE_NAME).exists(), "{kind}");
        }
    }

    #[test]
    fn a_daemon_runs_for_as_long_as_it_holds_its_lock() {
        let (_root, paths) = drive();
        assert!(!daemon_is_running(&paths), "there never was one");
        let dir = paths.ensure_dir(&paths.runtime_state()).unwrap();
        let file = File::create(dir.join(DAEMON_LOCK_FILE_NAME)).unwrap();
        assert!(!daemon_is_running(&paths), "it crashed");
        fs2::FileExt::try_lock_exclusive(&file).unwrap();
        assert!(daemon_is_running(&paths));
        assert!(daemon_is_running(&paths), "asking takes nothing away");
        fs2::FileExt::unlock(&file).unwrap();
        assert!(!daemon_is_running(&paths));
    }

    #[test]
    fn without_file_locks_the_record_keeps_others_out_until_it_is_taken_over() {
        let (root, _paths) = drive();
        let record = root.path().join(LOCK_RECORD_FILE_NAME);
        let take = |work: &str, alone| take_record(None, record.clone(), work, alone);
        let (held, _) = take("install one", false).unwrap();
        assert!(matches!(
            take("install two", false),
            Err(BundleError::Busy { holder }) if holder.starts_with("install one ")
        ));
        held.abandon();
        assert!(matches!(
            take("install two", false),
            Err(BundleError::Busy { .. })
        ));
        let (held, left) = take("recovery", true).unwrap();
        assert!(left.unwrap().starts_with("install one "));
        drop(held);
        assert!(!record.exists());
    }
}
