//! Journal transitions with checkpoint hooks, and the crash-safe filesystem steps the
//! operations share (pointer writes, staging and version-directory removal).

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use aidex_bundle::{
    BundleError, CurrentPointer, InstallStep, JournalState, UPDATE_ID_PREFIX, UpdateJournal,
    create_dirs_below,
    layout::{STAGING_DIR, VERSIONS_DIR},
    pointer_dir,
};

use crate::{
    Checkpoint, Hook, UpdateError, Updater,
    drive::{Presence, first_write},
};

/// The journal of a running operation and its checkpoint hook. The drive must be there for
/// every write, and still be there after every checkpoint; if it is not, the operation ends
/// with [`UpdateError::DriveRemoved`].
pub(crate) struct Journalled<'h> {
    pub journal: UpdateJournal,
    pub presence: &'h Presence,
    path: PathBuf,
    hook: Hook<'h>,
}

impl<'h> Journalled<'h> {
    pub fn new(
        journal: UpdateJournal,
        path: PathBuf,
        presence: &'h Presence,
        hook: Hook<'h>,
    ) -> Self {
        Self {
            journal,
            presence,
            path,
            hook,
        }
    }

    /// Record `state`, then pass `checkpoint`.
    pub fn enter(
        &mut self,
        state: JournalState,
        checkpoint: Checkpoint,
    ) -> Result<(), UpdateError> {
        self.presence.require()?;
        self.journal.advance(state);
        self.journal.store(&self.path)?;
        self.checkpoint(checkpoint)
    }

    /// Give the hook a chance to simulate a crash here.
    pub fn checkpoint(&mut self, checkpoint: Checkpoint) -> Result<(), UpdateError> {
        (self.hook)(checkpoint).map_err(|_| UpdateError::Interrupted(checkpoint))?;
        self.presence.require()
    }

    /// Finish in a terminal state.
    pub fn finish(
        &mut self,
        state: JournalState,
        outcome: impl Into<String>,
    ) -> Result<(), UpdateError> {
        self.presence.require()?;
        self.journal.finish(state, outcome);
        self.journal.store(&self.path)?;
        Ok(())
    }

    /// Replace `app/current.json` with `pointer`, passing [`Checkpoint::PointerWritten`]
    /// between the synced temporary file and the rename, and
    /// [`Checkpoint::PointerSwitched`] after it.
    pub fn write_pointer(
        &mut self,
        pointer: &CurrentPointer,
        pointer_file: &Path,
    ) -> Result<(), UpdateError> {
        self.presence.require()?;
        let mut stopped = Ok(());
        let result = pointer.store_with(pointer_file, &mut |_temporary| {
            stopped = self.checkpoint(Checkpoint::PointerWritten);
            match stopped {
                Ok(()) => Ok(()),
                Err(_) => Err(BundleError::Aborted(InstallStep::SwitchPointer)),
            }
        });
        stopped?;
        result?;
        self.checkpoint(Checkpoint::PointerSwitched)
    }
}

impl Updater {
    /// `app/staging/`, created if it is missing.
    fn staging_root(&self) -> Result<PathBuf, UpdateError> {
        self.app_dir(STAGING_DIR)
    }

    /// `app/versions/`, created if it is missing.
    pub(crate) fn versions_root(&self) -> Result<PathBuf, UpdateError> {
        self.app_dir(VERSIONS_DIR)
    }

    /// A folder in `app/`, which is there since the drive's lock was taken, or the drive is
    /// gone.
    fn app_dir(&self, name: &str) -> Result<PathBuf, UpdateError> {
        create_dirs_below(&self.paths.app(), Path::new(name))
            .map_err(|error| first_write(error.into()))
    }

    /// The folder that the operation `id` stages in, whether it is there or not.
    pub(crate) fn staging_dir(&self, id: &str) -> PathBuf {
        self.paths.app().join(STAGING_DIR).join(id)
    }

    /// Create the staging folder of the operation `id`. What is staged is created in it, and
    /// only the drive has a folder of this name, so nothing is staged anywhere else.
    pub(crate) fn create_staging(
        &self,
        id: &str,
        presence: &Presence,
    ) -> Result<PathBuf, UpdateError> {
        presence.require()?;
        let staging = self.staging_root()?.join(id);
        fs::create_dir(&staging).map_err(|error| {
            UpdateError::io(format!("cannot create `{}`", staging.display()), error)
        })?;
        // The drive is still there, so this is where the folder is, too.
        if let Err(removed) = presence.require() {
            let _ = fs::remove_dir(&staging);
            return Err(removed);
        }
        Ok(staging)
    }

    /// The AiDEX-owned entries of `app/staging/`: the updater's (`upd_*`) and the
    /// packager's (`stage_*`). While nothing runs on the drive, operations that were
    /// killed left them behind.
    pub(crate) fn staging_leftovers(&self) -> Vec<String> {
        let prefix = format!("{UPDATE_ID_PREFIX}_");
        let mut names: Vec<String> = fs::read_dir(self.paths.app().join(STAGING_DIR))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter(|name| name.starts_with(&prefix) || is_install_staging(name))
            .collect();
        names.sort();
        names
    }

    /// Remove every one of the [`staging_leftovers`](Self::staging_leftovers); the caller
    /// holds the drive's lock. Returns their names; anything else stays.
    pub(crate) fn clean_staging(&self, warnings: &mut Vec<String>) -> Vec<String> {
        let root = self.paths.app().join(STAGING_DIR);
        let mut removed = Vec::new();
        for name in self.staging_leftovers() {
            match remove_any(&root.join(&name)) {
                Ok(()) => removed.push(format!("{STAGING_DIR}/{name}")),
                Err(error) => {
                    warnings.push(format!("cannot remove `{STAGING_DIR}/{name}`: {error}"))
                }
            }
        }
        removed
    }

    /// Remove `app/versions/<name>` by first renaming it into staging (so a crash in
    /// the middle leaves only staging debris, which recovery removes).
    pub(crate) fn remove_version_dir(&self, name: &str, tag: &str) -> Result<(), UpdateError> {
        let source = aidex_bundle::layout::versions_dir(&self.paths).join(name);
        let parked = self
            .staging_root()?
            .join(format!("{UPDATE_ID_PREFIX}_{tag}.removed-{name}"));
        match fs::rename(&source, &parked) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(UpdateError::io(
                    format!("cannot move `{}` aside", source.display()),
                    error,
                ));
            }
        }
        aidex_bundle::sync_dir(&aidex_bundle::layout::versions_dir(&self.paths));
        remove_any(&parked).map_err(|error| {
            UpdateError::io(format!("cannot remove `{}`", parked.display()), error)
        })
    }
}

/// Whether `pointer` keeps `app/versions/<name>`, for any target, as its current version or
/// as the way back.
pub(crate) fn is_referenced(pointer: &CurrentPointer, name: &str) -> bool {
    let dir = pointer_dir(name);
    pointer.targets.values().any(|entry| {
        entry.dir == dir
            || entry
                .previous
                .as_ref()
                .is_some_and(|previous| previous.dir == dir)
    })
}

/// Whether `name` is a generated `stage_<ULID>` id, which is what
/// `aidex_bundle::install_signed` calls its staging folder.
fn is_install_staging(name: &str) -> bool {
    name.strip_prefix("stage_").is_some_and(|id| {
        id.len() == 26
            && id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
    })
}

/// Remove a file or a directory tree (links are removed, never followed).
pub(crate) fn remove_any(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(path)
        }
        Ok(_) => fs::remove_file(path).or_else(|error| {
            // A directory symlink/junction on Windows is removed with remove_dir.
            fs::remove_dir(path).map_err(|_| error)
        }),
    }
}
