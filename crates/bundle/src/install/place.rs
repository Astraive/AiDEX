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
    fsutil::{copy_synced, set_executable, sync_dir},
    layout::{
        LAUNCHER_BINARY, PREVIOUS_SUFFIX, STAGING_DIR, UNIX_ROOT_LAUNCHER, WINDOWS_ROOT_LAUNCHER,
        unix_launcher_dir, with_suffix,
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
fn destinations(paths: &DrivePaths, target: Target) -> Vec<PathBuf> {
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

/// Write the launchers of an installed bundle.
pub(super) fn place_launchers(
    paths: &DrivePaths,
    bundle_dir: &Path,
    manifest: &BundleManifest,
) -> Result<Vec<LauncherPlacement>, BundleError> {
    let binary = Contents::File(launcher_source(bundle_dir, manifest)?);
    let target = manifest.target;
    let staging = paths.ensure_dir(&paths.app().join(STAGING_DIR))?;
    if target.is_windows() {
        return Ok(vec![place(
            &staging,
            &paths.root().join(WINDOWS_ROOT_LAUNCHER),
            &binary,
        )?]);
    }
    let dir = paths.ensure_dir(&unix_launcher_dir(paths, target))?;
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
            Self::File(path) => copy_synced(path, destination, true),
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

/// Install `contents` at `destination`: write and verify it in `staging`, move an
/// existing AiDEX launcher to `<name>.previous`, then rename the new file into place.
fn place(
    staging: &Path,
    destination: &Path,
    contents: &Contents,
) -> Result<LauncherPlacement, BundleError> {
    require_replaceable(destination)?;
    let digest = contents.digest()?;
    let occupied = exists(destination)?;
    if occupied && current_digest(destination)? == digest {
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
    let previous = if occupied {
        let previous = with_suffix(destination, PREVIOUS_SUFFIX);
        require_replaceable(&previous)?;
        fs::rename(destination, &previous).map_err(|error| {
            BundleError::io(
                format!(
                    "cannot keep the previous launcher as `{}`",
                    previous.display()
                ),
                error,
            )
        })?;
        Some(previous)
    } else {
        None
    };
    if let Err(error) = fs::rename(&staged.0, destination) {
        if let Some(previous) = &previous {
            let _ = fs::rename(previous, destination);
        }
        return Err(BundleError::io(
            format!(
                "cannot move the new launcher to `{}`",
                destination.display()
            ),
            error,
        ));
    }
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
        previous,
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
    use super::*;

    #[test]
    fn a_failed_copy_leaves_no_staged_launcher() {
        let staging = tempfile::tempdir().unwrap();
        let contents = Contents::Bytes(b"launcher".to_vec());
        assert!(StagedLauncher::write(staging.path(), &contents, "not its digest").is_err());
        let missing = Contents::File(staging.path().join("missing"));
        assert!(StagedLauncher::write(staging.path(), &missing, "").is_err());
        assert_eq!(fs::read_dir(staging.path()).unwrap().count(), 0);
    }
}
