//! Scratch folders of tool processes: one per call, removed when the call ends, and a
//! sweep for what a killed run left behind.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

use aidex_core::EntityId;

/// First part of every scratch folder's name.
const PREFIX: &str = "run";

/// One process call's scratch folder (its `HOME` and temporary files), removed
/// when dropped: after the process ended, and also when it never started.
pub(crate) struct CallScratch(PathBuf);

impl CallScratch {
    /// A new folder in `root`. Its name is never used again, so a sweep of what an
    /// earlier run left cannot reach it.
    pub fn create(root: &Path) -> Result<Self, String> {
        let name = EntityId::generate(PREFIX)
            .map_err(|error| format!("cannot name a scratch folder: {error}"))?;
        let path = root.join(name.as_str());
        fs::create_dir_all(&path)
            .map_err(|error| format!("cannot create a scratch folder: {error}"))?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for CallScratch {
    fn drop(&mut self) {
        remove_tree(&self.0);
    }
}

/// Remove `path` and everything in it, never following links. A tool can leave
/// read-only entries behind (package caches do), so those are opened up and the
/// removal tried once more. What still cannot be removed (the drive is gone, a
/// file is held open, or folders nest deeper than the process may hold open at
/// once) is left for the sweep at the next start, which tries again.
///
/// The removal itself is left to `remove_dir_all`, which keeps to the tree even
/// when an entry is replaced by a link while it runs.
pub(crate) fn remove_tree(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if !metadata.is_dir() {
        let _ = fs::remove_file(path);
    } else if fs::remove_dir_all(path).is_err() {
        make_writable(path);
        let _ = fs::remove_dir_all(path);
    }
}

fn make_writable(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    if metadata.is_dir() {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o700);
        let _ = fs::set_permissions(path, permissions);
    }
    // On Windows this only clears the read-only attribute; the lint is about
    // Unix, where it would make the entry writable by everyone.
    #[cfg(windows)]
    #[allow(clippy::permissions_set_readonly_false)]
    {
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
    }
    if metadata.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        for entry in entries.flatten() {
            make_writable(&entry.path());
        }
    }
}

/// Remove each of `leftovers`, starting no further one once `stop` is set.
fn remove_each(leftovers: &[PathBuf], stop: &AtomicBool) {
    for path in leftovers {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        remove_tree(path);
    }
}

/// Removes the scratch folders an earlier run left behind, on its own thread:
/// there can be many files and a slow drive, and nothing waits for them.
/// Dropping it ends the removal after the folder in hand, without waiting for
/// that one; what is left goes at the next start.
#[must_use = "dropping it stops the removal"]
pub struct ScratchSweep {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ScratchSweep {
    /// Remove `leftovers`. Only these: folders made later are not touched.
    pub(crate) fn start(leftovers: Vec<PathBuf>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        // Without a thread the folders stay for the next start.
        let thread = std::thread::Builder::new()
            .name("aidex-scratch-sweep".into())
            .spawn(move || remove_each(&leftovers, &stopped))
            .ok();
        Self { stop, thread }
    }

    /// Wait until the removal has finished.
    pub fn wait(mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ScratchSweep {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// What to sweep: the scratch folders in `own`, and everything in each of `whole`.
/// `own` may hold other files, so only names [`CallScratch`] gives count there.
pub(crate) fn leftovers(own: &Path, whole: &[PathBuf]) -> Vec<PathBuf> {
    let list = |dir: &Path| {
        // A link in place of the folder itself is not ours to follow.
        let is_folder = fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir());
        is_folder
            .then(|| fs::read_dir(dir).ok())
            .flatten()
            .into_iter()
            .flatten()
            .flatten()
    };
    let is_scratch = |name: &str| {
        name.strip_prefix(PREFIX)
            .and_then(|rest| rest.strip_prefix(['_', '-']))
            .is_some()
    };
    list(own)
        .filter(|entry| entry.file_name().to_str().is_some_and(is_scratch))
        .chain(whole.iter().flat_map(|dir| list(dir)))
        .map(|entry| entry.path())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removal_told_to_stop_leaves_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let left = folder.path().join("call_left");
        fs::create_dir(&left).unwrap();
        fs::write(left.join("file"), "old").unwrap();
        let leftovers = [left.clone()];
        remove_each(&leftovers, &AtomicBool::new(true));
        assert!(left.join("file").is_file());
        remove_each(&leftovers, &AtomicBool::new(false));
        assert!(!left.exists());
    }

    #[test]
    fn a_sweep_takes_only_scratch_folders_from_a_folder_with_other_files() {
        let own = tempfile::tempdir().unwrap();
        let whole = tempfile::tempdir().unwrap();
        for name in [
            "run-12-0",
            "run_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "runtime",
            "approvals",
        ] {
            fs::create_dir(own.path().join(name)).unwrap();
        }
        fs::create_dir(whole.path().join("call_left")).unwrap();
        let mut found: Vec<_> = leftovers(own.path(), &[whole.path().to_path_buf()])
            .iter()
            .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        found.sort();
        assert_eq!(
            found,
            ["call_left", "run-12-0", "run_01ARZ3NDEKTSV4RRFFQ69G5FAV"]
        );
    }
}
