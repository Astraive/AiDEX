//! Placing launchers at the drive root without ever replacing a non-AiDEX file.

use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use aidex_core::EntityId;
use aidex_drive::DrivePaths;
use serde::{Deserialize, Serialize};

use crate::{
    BundleError, BundleManifest, FileRole, Target, UPDATE_ID_PREFIX,
    digest::{sha256_file, sha256_hex},
    entry::{is_aidex_launcher, unix_entry_script},
    folder::create_dirs_below,
    fsutil::{copy_synced, set_executable, sync_dir},
    layout::{
        LAUNCHER_BINARY, LAUNCHER_DIR, PREVIOUS_SUFFIX, STAGING_DIR, UNIX_ROOT_LAUNCHER,
        WINDOWS_ROOT_LAUNCHER, unix_launcher_dir, with_suffix,
    },
    path::join_relative as join,
};

/// What happened to one launcher path.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementAction {
    Created,
    /// An older AiDEX launcher was replaced and kept as `<name>.previous`.
    Replaced,
    /// The same launcher was already in place.
    Unchanged,
}

/// One launcher written by an install.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LauncherPlacement {
    pub path: PathBuf,
    pub action: PlacementAction,
    /// Where the replaced launcher was kept.
    pub previous: Option<PathBuf>,
}

/// Launcher destinations for `target`: `AiDEX.exe` at the root on Windows; the
/// launcher binary under `app/launcher/<target>/` plus the root `aidex` script elsewhere.
pub(super) fn destinations(paths: &DrivePaths, target: Target) -> Vec<PathBuf> {
    if target.is_windows() {
        vec![paths.root().join(WINDOWS_ROOT_LAUNCHER)]
    } else {
        vec![
            unix_launcher_dir(paths, target).join(LAUNCHER_BINARY),
            paths.root().join(UNIX_ROOT_LAUNCHER),
        ]
    }
}

/// Fail before anything is committed if the bundle's launcher is not a marked AiDEX
/// launcher, or a launcher destination (or its `.previous` sibling) is occupied by
/// something that is not an AiDEX launcher.
pub(super) fn preflight(
    paths: &DrivePaths,
    bundle_dir: &Path,
    manifest: &BundleManifest,
) -> Result<(), BundleError> {
    launcher_source(bundle_dir, manifest)?;
    for destination in destinations(paths, manifest.target) {
        for path in [
            destination.clone(),
            with_suffix(&destination, PREVIOUS_SUFFIX),
        ] {
            require_replaceable(&path)?;
        }
    }
    Ok(())
}

/// Write the launchers of an installed bundle, which is in the drive's `app/`.
pub(super) fn place_launchers(
    paths: &DrivePaths,
    bundle_dir: &Path,
    manifest: &BundleManifest,
) -> Result<Vec<LauncherPlacement>, BundleError> {
    let binary = Contents::File(launcher_source(bundle_dir, manifest)?);
    let target = manifest.target;
    let app = paths.app();
    let staging = create_dirs_below(&app, Path::new(STAGING_DIR))?;
    if target.is_windows() {
        return Ok(vec![place(
            &staging,
            &paths.root().join(WINDOWS_ROOT_LAUNCHER),
            &binary,
        )?]);
    }
    let dir = create_dirs_below(&app, &Path::new(LAUNCHER_DIR).join(target.as_str()))?;
    let script = unix_entry_script(paths.layout().app.as_str())?;
    Ok(vec![
        place(&staging, &dir.join(LAUNCHER_BINARY), &binary)?,
        place(
            &staging,
            &paths.root().join(UNIX_ROOT_LAUNCHER),
            &Contents::Bytes(script.into_bytes()),
        )?,
    ])
}

/// The bundle's launcher binary. Only marked launchers are placed, so a later install
/// can recognize (and is allowed to replace) what this one writes.
fn launcher_source(bundle_dir: &Path, manifest: &BundleManifest) -> Result<PathBuf, BundleError> {
    let launcher = manifest
        .file(FileRole::Launcher)
        .ok_or_else(|| BundleError::InvalidSource("the bundle lists no launcher".into()))?;
    let path = join(bundle_dir, &launcher.path);
    let marked = is_aidex_launcher(&path)
        .map_err(|error| BundleError::io(format!("cannot read `{}`", path.display()), error))?;
    if !marked {
        return Err(BundleError::InvalidSource(format!(
            "`{}` does not carry the AiDEX launcher marker",
            launcher.path
        )));
    }
    Ok(path)
}

enum Contents {
    File(PathBuf),
    Bytes(Vec<u8>),
}

impl Contents {
    fn digest(&self) -> Result<String, BundleError> {
        match self {
            Self::File(path) => sha256_file(path)
                .map(|(digest, _)| digest)
                .map_err(|error| {
                    BundleError::io(format!("cannot read `{}`", path.display()), error)
                }),
            Self::Bytes(bytes) => Ok(sha256_hex(bytes)),
        }
    }

    fn write_new(&self, destination: &Path) -> Result<(), BundleError> {
        match self {
            Self::File(path) => copy_synced(path, destination, true, &mut |_| true),
            Self::Bytes(bytes) => OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)
                .and_then(|mut file| {
                    file.write_all(bytes)?;
                    file.sync_all()?;
                    drop(file);
                    set_executable(destination, true)
                })
                .map_err(|error| {
                    BundleError::io(format!("cannot write `{}`", destination.display()), error)
                }),
        }
    }
}

/// A launcher written, synced, and read back in `app/staging/`, ready to be renamed into
/// place; removed on drop if it was not. A copy torn by a crash therefore never sits
/// next to the launcher, and the `upd_` name lets the updater's recovery remove it.
struct StagedLauncher(PathBuf);

impl StagedLauncher {
    fn write(staging: &Path, contents: &Contents, digest: &str) -> Result<Self, BundleError> {
        let id = EntityId::generate(UPDATE_ID_PREFIX).map_err(|error| {
            BundleError::io(
                "cannot name a staged launcher",
                std::io::Error::other(error.to_string()),
            )
        })?;
        let staged = Self(staging.join(format!("{id}.launcher")));
        contents.write_new(&staged.0)?;
        if current_digest(&staged.0)? != digest {
            return Err(BundleError::io(
                format!("`{}` did not read back as written", staged.0.display()),
                std::io::Error::other("launcher copy verification failed"),
            ));
        }
        Ok(staged)
    }
}

impl Drop for StagedLauncher {
    fn drop(&mut self) {
        // Nothing is left at this path once the launcher was renamed into place.
        let _ = fs::remove_file(&self.0);
    }
}

/// Install `contents` at `destination`: write and verify it in `staging`, keep a copy of
/// an existing AiDEX launcher as `<name>.previous`, then rename the new file into place.
fn place(
    staging: &Path,
    destination: &Path,
    contents: &Contents,
) -> Result<LauncherPlacement, BundleError> {
    require_replaceable(destination)?;
    let digest = contents.digest()?;
    let occupied = exists(destination)?;
    let current = if occupied {
        Some(current_digest(destination)?)
    } else {
        None
    };
    if current.as_deref() == Some(digest.as_str()) {
        set_executable(destination, true).map_err(|error| {
            BundleError::io(
                format!("cannot set permissions on `{}`", destination.display()),
                error,
            )
        })?;
        return Ok(LauncherPlacement {
            path: destination.to_path_buf(),
            action: PlacementAction::Unchanged,
            previous: None,
        });
    }
    let staged = StagedLauncher::write(staging, contents, &digest)?;
    let kept = match current {
        Some(current) => {
            let previous = with_suffix(destination, PREVIOUS_SUFFIX);
            require_replaceable(&previous)?;
            let copy = Contents::File(destination.to_path_buf());
            Some((StagedLauncher::write(staging, &copy, &current)?, previous))
        }
        None => None,
    };
    switch(
        &staged.0,
        destination,
        kept.as_ref()
            .map(|(copy, previous)| (&*copy.0, &**previous)),
        cfg!(windows),
        &mut |from, to| fs::rename(from, to),
    )?;
    if let Some(parent) = destination.parent() {
        sync_dir(parent);
    }
    Ok(LauncherPlacement {
        path: destination.to_path_buf(),
        action: if occupied {
            PlacementAction::Replaced
        } else {
            PlacementAction::Created
        },
        previous: kept.map(|(_, previous)| previous),
    })
}

/// Rename `staged` over `destination`, after renaming the copy of the current launcher
/// (`kept` = copy, `<name>.previous`) into place, so there is always a launcher at
/// `destination`. With `move_aside` (Windows), a launcher that cannot be replaced because
/// it is running is moved to `<name>.previous` first; only between those two renames is
/// `destination` empty.
fn switch(
    staged: &Path,
    destination: &Path,
    kept: Option<(&Path, &Path)>,
    move_aside: bool,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), BundleError> {
    if let Some((copy, previous)) = kept {
        rename(copy, previous).map_err(|error| {
            BundleError::io(
                format!(
                    "cannot keep the previous launcher as `{}`",
                    previous.display()
                ),
                error,
            )
        })?;
    }
    let result = match (rename(staged, destination), kept) {
        (Err(_), Some((_, previous))) if move_aside => {
            rename(destination, previous).and_then(|()| {
                rename(staged, destination).inspect_err(|_| {
                    let _ = rename(previous, destination);
                })
            })
        }
        (result, _) => result,
    };
    result.map_err(|error| {
        BundleError::io(
            format!(
                "cannot move the new launcher to `{}`",
                destination.display()
            ),
            error,
        )
    })
}

/// `path` is absent, or is a regular file carrying the AiDEX launcher marker.
fn require_replaceable(path: &Path) -> Result<(), BundleError> {
    if !exists(path)? {
        return Ok(());
    }
    match is_aidex_launcher(path) {
        Ok(true) => Ok(()),
        Ok(false) => Err(BundleError::Occupied {
            path: path.to_path_buf(),
        }),
        Err(error) => Err(BundleError::io(
            format!("cannot inspect `{}`", path.display()),
            error,
        )),
    }
}

fn exists(path: &Path) -> Result<bool, BundleError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(BundleError::io(
            format!("cannot inspect `{}`", path.display()),
            error,
        )),
    }
}

fn current_digest(path: &Path) -> Result<String, BundleError> {
    sha256_file(path)
        .map(|(digest, _)| digest)
        .map_err(|error| BundleError::io(format!("cannot read `{}`", path.display()), error))
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use crate::LAUNCHER_MARKER;

    struct Files {
        _dir: tempfile::TempDir,
        staging: PathBuf,
        destination: PathBuf,
    }

    impl Files {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let staging = dir.path().join("staging");
            fs::create_dir(&staging).unwrap();
            let destination = dir.path().join("AiDEX.exe");
            fs::write(&destination, launcher("old")).unwrap();
            Self {
                staging,
                destination,
                _dir: dir,
            }
        }

        fn previous(&self) -> PathBuf {
            with_suffix(&self.destination, PREVIOUS_SUFFIX)
        }

        /// Run [`switch`] with a fresh `new` launcher and an `old` copy.
        fn switch(
            &self,
            move_aside: bool,
            rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
        ) -> Result<(), BundleError> {
            let (staged, copy) = (self.staging.join("new"), self.staging.join("copy"));
            fs::write(&staged, launcher("new")).unwrap();
            fs::write(&copy, launcher("old")).unwrap();
            let previous = self.previous();
            switch(
                &staged,
                &self.destination,
                Some((&copy, &previous)),
                move_aside,
                rename,
            )
        }

        fn read(path: &Path) -> String {
            fs::read_to_string(path).unwrap()
        }
    }

    fn launcher(tag: &str) -> String {
        format!("launcher {tag}\n{LAUNCHER_MARKER}\n")
    }

    #[test]
    fn replacing_a_launcher_never_leaves_its_path_empty() {
        for move_aside in [false, true] {
            let files = Files::new();
            let mut renames = 0;
            files
                .switch(move_aside, &mut |from, to| {
                    assert!(is_aidex_launcher(&files.destination).unwrap());
                    fs::rename(from, to)?;
                    assert!(is_aidex_launcher(&files.destination).unwrap());
                    renames += 1;
                    Ok(())
                })
                .unwrap();
            assert_eq!(renames, 2);
            assert_eq!(Files::read(&files.destination), launcher("new"));
            assert_eq!(Files::read(&files.previous()), launcher("old"));
        }
    }

    #[test]
    fn a_running_windows_launcher_is_moved_aside_and_restored_on_failure() {
        // `failures` renames onto the launcher path fail while the old one is running.
        for (failures, installed) in [(1, "new"), (2, "old")] {
            let files = Files::new();
            let mut left = failures;
            let result = files.switch(true, &mut |from, to| {
                if to == files.destination && left > 0 {
                    left -= 1;
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                fs::rename(from, to)
            });
            assert_eq!(result.is_ok(), installed == "new");
            assert_eq!(Files::read(&files.destination), launcher(installed));
        }
        // Elsewhere a failed replacement leaves the launcher alone.
        let files = Files::new();
        let mut calls = 0;
        files
            .switch(false, &mut |from, to| {
                calls += 1;
                if to == files.destination {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                fs::rename(from, to)
            })
            .unwrap_err();
        assert_eq!(calls, 2);
        assert_eq!(Files::read(&files.destination), launcher("old"));
    }

    #[test]
    fn a_failed_copy_leaves_no_staged_launcher() {
        let files = Files::new();
        let contents = Contents::Bytes(launcher("new").into_bytes());
        assert!(StagedLauncher::write(&files.staging, &contents, "not its digest").is_err());
        let missing = Contents::File(files.staging.join("missing"));
        assert!(StagedLauncher::write(&files.staging, &missing, "").is_err());
        assert_eq!(fs::read_dir(&files.staging).unwrap().count(), 0);
    }
}
