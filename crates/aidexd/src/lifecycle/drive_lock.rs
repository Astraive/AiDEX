//! The per-drive instance lock, `.aidex/runtime/daemon.lock`.
//!
//! Opening the services recovers from a crash: it interrupts runs, cancels
//! approvals, and sweeps blobs. That must never happen beside a live daemon, so
//! a daemon takes this lock before it opens any store and holds it until its
//! services are gone. The operating system releases it when the process ends,
//! so the empty file a crashed daemon leaves behind blocks nobody.
//!
//! A file system without locks (some network and removable formats) leaves the
//! `create_new` endpoint as the only guard, checked before the stores as well.

use crate::endpoint::{self, EndpointError};
// Install jobs look at this lock too: they remove no old version while it is held.
use aidex_updater::DAEMON_LOCK_FILE_NAME as LOCK_FILE;
use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

/// Held for as long as this process may touch the drive's stores.
pub(super) struct DriveLock(File);

impl DriveLock {
    /// Take the lock, creating its file. `None` while another daemon holds it.
    pub(super) fn try_acquire(root: &Path) -> Result<Option<Self>, EndpointError> {
        let path = endpoint::ensure_state_dir(root)?.join(LOCK_FILE);
        endpoint::refuse_symlink(&path)?;
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path).map_err(|source| EndpointError::Io {
            action: "open daemon lock",
            source,
        })?;
        Ok(Self::claim(file))
    }

    /// Whether a daemon holds the lock now. Creates nothing.
    pub(super) fn is_held(root: &Path) -> bool {
        File::open(endpoint::state_dir(root).join(LOCK_FILE))
            .is_ok_and(|file| Self::claim(file).is_none())
    }

    fn claim(file: File) -> Option<Self> {
        match fs2::FileExt::try_lock_exclusive(&file) {
            Err(error) if contended(&error) => None,
            Ok(()) | Err(_) => Some(Self(file)),
        }
    }
}

impl Drop for DriveLock {
    fn drop(&mut self) {
        // Explicit: a child process being spawned right now may still hold a
        // copy of the descriptor, and closing ours alone would leave it locked.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

fn contended(error: &io::Error) -> bool {
    error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}
