//! Root-level staging files: metadata is written and synced under a temporary name and
//! then renamed, so an interrupted write never leaves a partial `aidex-drive.json`.

use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};

use crate::DriveError;

/// Create the staging file fresh, replacing only a stale regular file from an earlier attempt.
pub(crate) fn write_staged(path: &Path, bytes: &[u8]) -> Result<(), DriveError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            fs::remove_file(path).map_err(|error| {
                DriveError::Io(format!(
                    "cannot remove stale staging file `{}`: {error}",
                    path.display()
                ))
            })?;
        }
        Ok(_) => return Err(DriveError::UnsafeComponent(path.to_path_buf())),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(DriveError::Io(format!(
                "cannot inspect staging file `{}`: {error}",
                path.display()
            )));
        }
    }
    let result = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()));
    result.map_err(|error| {
        remove_staged(path);
        DriveError::writing(
            path,
            format!("cannot write staging file `{}`", path.display()),
            &error,
        )
    })
}

pub(crate) fn remove_staged(path: &Path) {
    // Best effort: a leftover staging file is replaced on the next attempt.
    let _ = fs::remove_file(path);
}

/// Persist directory entries (create, rename) where the platform supports it.
pub(crate) fn sync_directory(root: &Path) {
    #[cfg(unix)]
    {
        // Best effort: some removable filesystems reject directory fsync.
        let _ = fs::File::open(root).and_then(|directory| directory.sync_all());
    }
    #[cfg(not(unix))]
    let _ = root;
}
