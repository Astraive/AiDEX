//! The drive under an operation: is it still there, may it be written, is there room.

use std::{
    fs::{self, Metadata},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use aidex_bundle::{BundleError, InstallLock, required_free_bytes};
use aidex_drive::{DriveError, DrivePaths, MANIFEST_FILE_NAME, available_bytes};

use crate::{UpdateError, Updater};

/// The drive that was there when an operation started.
pub(crate) struct Presence {
    manifest: PathBuf,
    device: Option<u64>,
}

impl Presence {
    pub fn of(paths: &DrivePaths) -> Result<Self, UpdateError> {
        let manifest = paths.root().join(MANIFEST_FILE_NAME);
        let device = fs::symlink_metadata(&manifest)
            .map_err(|_| UpdateError::DriveRemoved)
            .map(|metadata| device(&metadata))?;
        Ok(Self { manifest, device })
    }

    /// Fail if the drive is gone. Its path may still exist: an empty mount point is
    /// left, or another drive has taken its place, and neither may be written to.
    pub fn require(&self) -> Result<(), UpdateError> {
        let gone = match fs::symlink_metadata(&self.manifest) {
            Ok(metadata) => device(&metadata) != self.device,
            // These say nothing about the drive.
            Err(error) => !matches!(
                error.kind(),
                ErrorKind::PermissionDenied | ErrorKind::OutOfMemory | ErrorKind::Interrupted
            ),
        };
        if gone {
            return Err(UpdateError::DriveRemoved);
        }
        Ok(())
    }

    /// Whether `path` is on the drive, and not on what is there without it.
    pub fn holds(&self, path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|metadata| device(&metadata) == self.device)
    }

    /// End an operation that had the drive. If it is gone, the record of who has it stays on
    /// it for recovery, and one that is in its place is not touched.
    pub fn release(&self, lock: InstallLock) {
        if self.require().is_err() {
            lock.abandon();
        }
    }

    /// What `error` means for whoever started the operation: a drive that is gone, full,
    /// or read-only is behind many other errors. `required` is the free space it needs.
    pub fn explain(&self, error: UpdateError, required: u64) -> UpdateError {
        if matches!(
            error,
            UpdateError::Busy { .. } | UpdateError::Cancelled | UpdateError::Interrupted(_)
        ) {
            return error;
        }
        if self.require().is_err() {
            return UpdateError::DriveRemoved;
        }
        match cause(&error) {
            Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => UpdateError::LowSpace {
                available: self.available(),
                required,
            },
            Some(ErrorKind::ReadOnlyFilesystem) => UpdateError::ReadOnly,
            _ => error,
        }
    }

    pub fn available(&self) -> u64 {
        self.manifest
            .parent()
            .and_then(|root| available_bytes(root).ok())
            .unwrap_or(0)
    }
}

fn device(metadata: &Metadata) -> Option<u64> {
    #[cfg(unix)]
    {
        Some(std::os::unix::fs::MetadataExt::dev(metadata))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// What the system said about a failed write.
fn cause(error: &UpdateError) -> Option<ErrorKind> {
    match error {
        UpdateError::Io { error, .. } | UpdateError::Bundle(BundleError::Io { error, .. }) => {
            Some(error.kind())
        }
        UpdateError::Bundle(BundleError::Drive(DriveError::LowSpace { .. })) => {
            Some(ErrorKind::StorageFull)
        }
        UpdateError::Bundle(BundleError::Drive(DriveError::ReadOnly(_))) => {
            Some(ErrorKind::ReadOnlyFilesystem)
        }
        _ => None,
    }
}

/// The first write of an operation: being refused means that the drive is not ours to
/// write. Later the same answer can have other reasons, such as a scanner on Windows.
pub(crate) fn first_write(error: UpdateError) -> UpdateError {
    match cause(&error) {
        Some(ErrorKind::PermissionDenied) => UpdateError::ReadOnly,
        _ => error,
    }
}

impl Updater {
    /// Take the drive for `work`, and return the record that a crashed holder left.
    /// `alone` as in [`InstallLock::take_over`].
    pub(crate) fn lock(
        &self,
        work: &str,
        alone: bool,
    ) -> Result<(InstallLock, Option<String>), UpdateError> {
        InstallLock::take_over(&self.paths, work, alone).map_err(|error| first_write(error.into()))
    }

    /// Refuse a package of `bytes` that the drive has no room for. Free space that cannot
    /// be determined refuses nothing; writing then fails where it does.
    pub(crate) fn require_space(&self, bytes: u64) -> Result<(), UpdateError> {
        let required = required_free_bytes(bytes);
        match available_bytes(self.paths.root()) {
            Ok(available) if available < required => Err(UpdateError::LowSpace {
                available,
                required,
            }),
            _ => Ok(()),
        }
    }
}
