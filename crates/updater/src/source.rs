//! Update sources: offline and manual packages first.
//!
//! An update package is a signed bundle archive (`aidex-<version>-<target>.zip` or
//! `.tar.gz`), optionally with the release's `SHA256SUMS` next to it. When that file
//! is present it must list the archive with the matching digest; it is a transfer
//! check only — trust comes from the bundle's signature, never from the checksum file
//! or the transport. No network feed is implemented.

use std::{
    fs,
    path::{Path, PathBuf},
};

use aidex_bundle::{
    InstallSource, MANIFEST_FILE_NAME, Meter, SHA256SUMS_FILE_NAME, Sha256Sums, Target,
    archive::{ArchiveFormat, archive_file_name, unpacked_bytes},
    read_manifest, sha256_file_metered, validate_version,
};
use serde::{Deserialize, Serialize};

use crate::{UpdateError, UpdateLimits, version::parse_semver};

/// Where an update comes from.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "path", rename_all = "snake_case")]
pub enum UpdateSource {
    /// A package archive (`.zip`, `.tar.gz`, `.tgz`).
    LocalFile(PathBuf),
    /// An unpacked bundle directory (containing `bundle.json`), or a release directory
    /// holding packages for one or more targets: the newest package for the update
    /// target is used.
    Directory(PathBuf),
}

impl UpdateSource {
    /// A file is a [`LocalFile`](Self::LocalFile), a directory a
    /// [`Directory`](Self::Directory).
    pub fn from_path(path: &Path) -> Result<Self, UpdateError> {
        let metadata = fs::metadata(path).map_err(|_| UpdateError::SourceNotFound {
            path: path.to_path_buf(),
        })?;
        if metadata.is_dir() {
            Ok(Self::Directory(path.to_path_buf()))
        } else {
            Ok(Self::LocalFile(path.to_path_buf()))
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::LocalFile(path) | Self::Directory(path) => path,
        }
    }

    /// Which package for `target` this is: the archive or unpacked bundle itself, or the
    /// newest archive in a release directory. Nothing in it is checked.
    pub fn package(&self, target: Target) -> Result<PathBuf, UpdateError> {
        locate(self, target, &UpdateLimits::default()).map(|package| package.path)
    }
}

/// How the package's `SHA256SUMS` entry was checked.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecksumStatus {
    /// `SHA256SUMS` next to the archive lists it with the matching digest.
    Verified,
    /// There is no `SHA256SUMS` next to the archive (the signature still decides).
    Absent,
    /// An unpacked bundle directory has no archive to check.
    NotApplicable,
}

/// A source narrowed down to one package. Nothing in it was checked yet.
#[derive(Clone, Debug)]
pub(crate) struct Package {
    pub install: InstallSource,
    pub path: PathBuf,
    /// The bytes it puts on the drive, if it says so.
    pub unpacked_bytes: u64,
    /// The archive's `SHA256SUMS`, and the bytes to hash because of it.
    sums: Option<PathBuf>,
    pub hashed_bytes: u64,
}

pub(crate) fn locate(
    source: &UpdateSource,
    target: Target,
    limits: &UpdateLimits,
) -> Result<Package, UpdateError> {
    match source {
        UpdateSource::LocalFile(path) => archive(path, limits),
        UpdateSource::Directory(dir) => {
            if !dir.is_dir() {
                return Err(UpdateError::SourceNotFound { path: dir.clone() });
            }
            if dir.join(MANIFEST_FILE_NAME).is_file() {
                return Ok(Package {
                    install: InstallSource::Directory(dir.clone()),
                    path: dir.clone(),
                    // A manifest that cannot be read is refused when it is staged.
                    unpacked_bytes: read_manifest(dir)
                        .map_or(0, |(manifest, _)| manifest.total_bytes()),
                    sums: None,
                    hashed_bytes: 0,
                });
            }
            let newest = newest_package(dir, target)?.ok_or_else(|| UpdateError::NoPackage {
                dir: dir.clone(),
                target,
            })?;
            archive(&newest, limits)
        }
    }
}

fn archive(path: &Path, limits: &UpdateLimits) -> Result<Package, UpdateError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| UpdateError::SourceNotFound {
        path: path.to_path_buf(),
    })?;
    if !metadata.is_file() {
        return Err(UpdateError::InvalidSource(format!(
            "`{}` is not a regular file",
            path.display()
        )));
    }
    if ArchiveFormat::detect(path).is_none() {
        return Err(UpdateError::InvalidSource(format!(
            "`{}` is not a .zip or .tar.gz update package",
            path.display()
        )));
    }
    if metadata.len() > limits.max_archive_bytes {
        return Err(UpdateError::ArchiveTooLarge {
            detail: format!(
                "`{}` is {} bytes; the limit is {} bytes",
                path.display(),
                metadata.len(),
                limits.max_archive_bytes
            ),
        });
    }
    let sums = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(SHA256SUMS_FILE_NAME);
    let sums = sums.is_file().then_some(sums);
    Ok(Package {
        install: InstallSource::Archive(path.to_path_buf()),
        path: path.to_path_buf(),
        // More than that is refused while extracting.
        unpacked_bytes: unpacked_bytes(path)
            .unwrap_or(0)
            .min(limits.extract.max_total_bytes),
        hashed_bytes: sums.as_ref().map_or(0, |_| metadata.len()),
        sums,
    })
}

impl Package {
    /// Compare an archive with the `SHA256SUMS` next to it.
    pub fn check_sums(&self, meter: Meter<'_>) -> Result<ChecksumStatus, UpdateError> {
        let Some(sums) = &self.sums else {
            return Ok(match &self.install {
                InstallSource::Directory(_) => ChecksumStatus::NotApplicable,
                InstallSource::Archive(_) => ChecksumStatus::Absent,
            });
        };
        let name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| UpdateError::InvalidSource("the package name is not UTF-8".into()))?
            .to_owned();
        let sums = Sha256Sums::load(sums)?;
        let expected = sums
            .get(&name)
            .ok_or_else(|| UpdateError::ChecksumMissing { file: name.clone() })?
            .to_owned();
        let (actual, _) = sha256_file_metered(&self.path, meter)?;
        if actual != expected {
            return Err(UpdateError::ChecksumMismatch {
                file: name,
                expected,
                actual,
            });
        }
        Ok(ChecksumStatus::Verified)
    }
}

/// The highest-versioned `aidex-<version>-<target>.<ext>` regular file in `dir`.
fn newest_package(dir: &Path, target: Target) -> Result<Option<PathBuf>, UpdateError> {
    let entries = fs::read_dir(dir)
        .map_err(|error| UpdateError::io(format!("cannot list `{}`", dir.display()), error))?;
    let suffix = format!("-{target}");
    let mut best: Option<(semver::Version, PathBuf)> = None;
    for entry in entries {
        let entry = entry
            .map_err(|error| UpdateError::io(format!("cannot list `{}`", dir.display()), error))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(stem) = name
            .strip_suffix(ArchiveFormat::for_target(target).extension())
            .and_then(|stem| stem.strip_prefix("aidex-"))
            .and_then(|stem| stem.strip_suffix(&suffix))
        else {
            continue;
        };
        if validate_version(stem).is_err() || archive_file_name(stem, target) != name {
            continue;
        }
        let Ok(version) = parse_semver(stem) else {
            continue;
        };
        let newer = best
            .as_ref()
            .is_none_or(|(current, _)| version.cmp_precedence(current).is_gt());
        if newer {
            best = Some((version, entry.path()));
        }
    }
    Ok(best.map(|(_, path)| path))
}
