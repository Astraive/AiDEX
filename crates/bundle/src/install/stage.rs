//! Staging: copy or extract a bundle into the drive's own staging directory.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use crate::{
    BundleError, BundleFile, BundleManifest, InstallSource, MANIFEST_FILE_NAME, Meter,
    folder::create_dirs_below,
    fsutil::{cannot_copy, copy_new, set_executable},
    path::join_relative as join,
    verify::{locate_file, parse_manifest, read_manifest_bytes, require_size},
};

/// Stage `source` inside `staging` and return the staged bundle directory.
pub(super) fn stage(
    source: &InstallSource,
    staging: &Path,
    meter: Meter<'_>,
) -> Result<PathBuf, BundleError> {
    match source {
        InstallSource::Directory(dir) => copy_bundle(dir, staging, meter),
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
///
/// Before the first of them is copied, all must be regular files of the listed size. One
/// that is not would only be found when the copy is verified, and until then it could fill
/// the drive, or, if it is a pipe, never end.
fn copy_bundle(source: &Path, staging: &Path, meter: Meter<'_>) -> Result<PathBuf, BundleError> {
    let bytes = read_manifest_bytes(source)?;
    let manifest = parse_manifest(source, &bytes)?;
    let signature = crate::read_signature(source)?;
    for file in &manifest.files {
        if !meter(0) {
            return Err(BundleError::Cancelled);
        }
        locate_file(source, file)?;
    }
    let destination = create_dirs_below(staging, Path::new("bundle"))?;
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
        crate::write_signature(&destination, &signature)?;
    }
    for file in &manifest.files {
        if let Some((folder, _)) = file.path.rsplit_once('/') {
            create_dirs_below(&destination, Path::new(folder))?;
        }
        copy_listed(source, file, &destination, meter)?;
    }
    Ok(destination)
}

/// Copy one listed file. It is looked at again, because the ones before it took a while,
/// and no more of it is read than is listed.
fn copy_listed(
    source: &Path,
    file: &BundleFile,
    destination: &Path,
    meter: Meter<'_>,
) -> Result<(), BundleError> {
    let from = locate_file(source, file)?;
    let to = join(destination, &file.path);
    let input = File::open(&from).map_err(|error| cannot_copy(&from, &to, error))?;
    let mut input = input.take(file.size.saturating_add(1));
    let copied = copy_new(&mut input, &from, &to, file.executable, meter)?;
    require_size(source, file, copied)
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
