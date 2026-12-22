//! Whether the drive a daemon started on is still the one at its path.
//!
//! A directory at the path proves little: an unplugged drive can leave an empty
//! mount point behind, and another volume can take its place. So the probe
//! opens the drive manifest and compares what the path leads to with what it
//! led to at start.

use super::DriveProbe;
use aidex_drive::MANIFEST_FILE_NAME;
use std::{
    fs::{self, File},
    io,
    path::Path,
    sync::Arc,
};

/// A probe for the drive at `root` as it is now.
pub(super) fn probe(root: &Path) -> io::Result<DriveProbe> {
    let started = identity(root)?;
    Ok(Arc::new(move |root: &Path| match identity(root) {
        Ok(now) => now == started,
        Err(error) => says_nothing_about_the_drive(&error),
    }))
}

/// The device the drive root is on, and the root's file number there.
#[cfg(unix)]
type Identity = (u64, u64);

#[cfg(unix)]
fn identity(root: &Path) -> io::Result<Identity> {
    use std::os::unix::fs::MetadataExt;
    open_manifest(root)?;
    let metadata = fs::metadata(root)?;
    Ok((metadata.dev(), metadata.ino()))
}

/// Stable Rust exposes no volume serial number here, so the creation times of
/// the root and the manifest tell one drive's files from another's.
#[cfg(not(unix))]
type Identity = (Option<std::time::SystemTime>, std::time::SystemTime);

#[cfg(not(unix))]
fn identity(root: &Path) -> io::Result<Identity> {
    let manifest = open_manifest(root)?;
    Ok((
        fs::metadata(root)?.created().ok(),
        manifest.metadata()?.created()?,
    ))
}

fn open_manifest(root: &Path) -> io::Result<File> {
    let manifest = File::open(root.join(MANIFEST_FILE_NAME))?;
    if manifest.metadata()?.is_file() {
        Ok(manifest)
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

/// A probe that failed for want of memory or a file handle, or because another
/// program holds the file, must not stop the daemon.
fn says_nothing_about_the_drive(error: &io::Error) -> bool {
    #[cfg(unix)]
    // ENOMEM, ENFILE, EMFILE
    const CODES: &[i32] = &[12, 23, 24];
    #[cfg(windows)]
    // Too many open files, out of memory, sharing and lock violations, no system resources
    const CODES: &[i32] = &[4, 8, 32, 33, 1450];
    error.kind() == io::ErrorKind::Interrupted
        || error
            .raw_os_error()
            .is_some_and(|code| CODES.contains(&code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(root: &Path) {
        fs::create_dir(root).unwrap();
        fs::write(root.join(MANIFEST_FILE_NAME), "{}").unwrap();
    }

    #[test]
    fn only_the_drive_it_started_on_counts_as_present() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("drive");
        drive(&root);
        let present = probe(&root).unwrap();
        assert!(present(&root));

        fs::remove_file(root.join(MANIFEST_FILE_NAME)).unwrap();
        assert!(!present(&root), "no manifest");
        fs::create_dir(root.join(MANIFEST_FILE_NAME)).unwrap();
        assert!(!present(&root), "not a file");
        fs::remove_dir(root.join(MANIFEST_FILE_NAME)).unwrap();
        fs::write(root.join(MANIFEST_FILE_NAME), "{}").unwrap();
        assert!(present(&root), "the same drive, its manifest written again");

        fs::rename(&root, parent.path().join("unplugged")).unwrap();
        assert!(!present(&root), "nothing there");
        // Creation times can be coarse.
        std::thread::sleep(std::time::Duration::from_millis(50));
        drive(&root);
        assert!(!present(&root), "another drive at the same path");
    }

    #[test]
    fn running_out_of_handles_is_not_a_removed_drive() {
        #[cfg(unix)]
        let exhausted = io::Error::from_raw_os_error(24);
        #[cfg(windows)]
        let exhausted = io::Error::from_raw_os_error(4);
        assert!(says_nothing_about_the_drive(&exhausted));
        assert!(!says_nothing_about_the_drive(
            &io::ErrorKind::NotFound.into()
        ));
    }
}
