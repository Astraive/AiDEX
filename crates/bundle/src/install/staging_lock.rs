//! `.aidex/runtime/install.lock`: which staging folders still belong to a running install.
//!
//! An install holds the lock shared while it uses its `stage_*` folder. A
//! cleaner takes it exclusively before removing such folders, so it removes
//! only those of installs that are over. The operating system releases the
//! lock when a process ends, so a killed install holds nothing.
//!
//! A file system without locks cannot tell the two apart; there neither side
//! waits for the other.

use aidex_drive::DrivePaths;
use std::fs::{File, OpenOptions};

const LOCK_FILE_NAME: &str = "install.lock";

/// Held until dropped.
#[derive(Debug)]
pub struct StagingLock(File);

impl Drop for StagingLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

fn open(paths: &DrivePaths) -> std::io::Result<File> {
    let folder = paths
        .ensure_dir(&paths.runtime_state())
        .map_err(std::io::Error::other)?;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(LOCK_FILE_NAME))
}

/// An install's hold on its staging folder; waits for a cleaner to finish.
pub(super) fn for_install(paths: &DrivePaths) -> Option<StagingLock> {
    let file = open(paths).ok()?;
    let _ = fs2::FileExt::lock_shared(&file);
    Some(StagingLock(file))
}

/// A cleaner's claim on the installers' staging folders of a drive: `None`
/// while an install is running.
pub fn lock_staging_for_cleanup(paths: &DrivePaths) -> std::io::Result<Option<StagingLock>> {
    let file = open(paths)?;
    match fs2::FileExt::try_lock_exclusive(&file) {
        Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
            Ok(None)
        }
        Ok(()) | Err(_) => Ok(Some(StagingLock(file))),
    }
}
