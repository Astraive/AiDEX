//! Staging: copy or extract a bundle into the drive's own staging directory.

use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use crate::{
    BundleError, BundleManifest, InstallSource, IntegrityProblem, MANIFEST_FILE_NAME, Meter,
    fsutil::{copy_synced, set_executable},
    path::join_relative as join,
    verify::{parse_manifest, read_manifest_bytes},
};

/// Stage `source` inside `staging` and return the staged bundle directory.
pub(super) fn stage(
    source: &InstallSource,
    staging: &Path,
    meter: Meter<'_>,
) -> Result<PathBuf, BundleError> {
    match source {
        InstallSource::Directory(dir) => copy_bundle(dir, &staging.join("bundle"), meter),
        #[cfg(feature = "archive")]
        InstallSource::Archive(archive) => crate::archive::extract_archive_metered(
            archive,
            staging,
            &crate::archive::ExtractLimits::default(),
            meter,
        ),
    }
}

/// Copy `bundle.json`, `bundle.sig` (when present), and exactly the files the
/// manifest lists; anything else in the source directory is ignored, so the staged
/// bundle holds only manifest-listed files.
fn copy_bundle(
    source: &Path,
    destination: &Path,
    meter: Meter<'_>,
) -> Result<PathBuf, BundleError> {
    let bytes = read_manifest_bytes(source)?;
    let manifest = parse_manifest(source, &bytes)?;
    let signature = crate::read_signature(source)?;
    let create = |dir: &Path| {
        fs::create_dir_all(dir)
            .map_err(|error| BundleError::io(format!("cannot create `{}`", dir.display()), error))
    };
    create(destination)?;
    let manifest_path = destination.join(MANIFEST_FILE_NAME);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest_path)
        .and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        })
        .map_err(|error| {
            BundleError::io(format!("cannot write `{}`", manifest_path.display()), error)
        })?;
    if let Some(signature) = signature {
        crate::write_signature(destination, &signature)?;
    }
    for file in &manifest.files {
        let from = join(source, &file.path);
        if fs::symlink_metadata(&from).is_err_and(|error| error.kind() == ErrorKind::NotFound) {
            // The drive has room for it; it is the source that is not complete.
            return Err(BundleError::integrity(
                source,
                file.path.as_str(),
                IntegrityProblem::Missing,
            ));
        }
        let to = join(destination, &file.path);
        if let Some(parent) = to.parent() {
            create(parent)?;
        }
        copy_synced(&from, &to, file.executable, meter)?;
    }
    Ok(destination.to_path_buf())
}

/// Apply the manifest's executable flags (Unix modes 0755 / 0644) to staged files.
pub(super) fn apply_modes(bundle_dir: &Path, manifest: &BundleManifest) -> Result<(), BundleError> {
    for file in &manifest.files {
        let path = join(bundle_dir, &file.path);
        // Missing files and links are reported by verification, which follows.
        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
            set_executable(&path, file.executable).map_err(|error| {
                BundleError::io(
                    format!("cannot set permissions on `{}`", path.display()),
                    error,
                )
            })?;
        }
    }
    Ok(())
}
