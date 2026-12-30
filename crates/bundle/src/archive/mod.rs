//! Deterministic bundle archives (`.zip` for Windows, `.tar.gz` elsewhere) and bounded,
//! fail-closed extraction.
//!
//! Writing: entries are the bundle's top-level directory followed by `bundle.json` and
//! every listed file, sorted by path; every entry gets the manifest's `created_at` as
//! its timestamp, mode 0755 (executables) or 0644, and owner 0:0; the gzip header
//! carries no name or time. Extraction: only regular files and directories under one
//! top-level directory are accepted; links, devices, absolute paths, traversal,
//! duplicate (case-insensitive) names, and oversized content are refused.

mod tar_format;
mod zip_format;

use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

use aidex_drive::DriveError;

use crate::{
    BundleError, MANIFEST_FILE_NAME, MAX_MANIFEST_BYTES, Meter, SIGNATURE_FILE_NAME, Target,
    VerifiedBundle, VerifyScope,
    digest::sha256_file,
    folder::create_dirs_below,
    fsutil::{copy_metered, temp_sibling},
    path::{fold, join_relative, validate_bundle_path},
    signature::MAX_SIGNATURE_BYTES,
};

/// Archive container format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArchiveFormat {
    Zip,
    TarGz,
}

impl ArchiveFormat {
    /// `.zip` for Windows targets, `.tar.gz` for Unix targets.
    pub fn for_target(target: Target) -> Self {
        if target.is_windows() {
            Self::Zip
        } else {
            Self::TarGz
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::TarGz => ".tar.gz",
        }
    }

    /// Detect the format from a file name (`.zip`, `.tar.gz`, or `.tgz`).
    pub fn detect(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if name.ends_with(".zip") {
            Some(Self::Zip)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::TarGz)
        } else {
            None
        }
    }
}

/// `aidex-<version>-<target>`: the archive stem and its top-level directory.
pub fn bundle_root_name(version: &str, target: Target) -> String {
    format!("aidex-{version}-{target}")
}

/// `aidex-<version>-<target>.zip` or `.tar.gz`.
pub fn archive_file_name(version: &str, target: Target) -> String {
    format!(
        "{}{}",
        bundle_root_name(version, target),
        ArchiveFormat::for_target(target).extension()
    )
}

/// Written archive facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveSummary {
    pub path: PathBuf,
    pub sha256: String,
    pub size: u64,
    pub entries: usize,
}

/// One archive member, in write order.
pub(crate) struct Member {
    /// Path inside the archive, `<root>/<relative>`.
    pub name: String,
    pub source: PathBuf,
    pub mode: u32,
}

/// Write a fully verified bundle as a deterministic archive at `out` (via a temporary
/// sibling and rename), including its `bundle.sig` when it has one. The bundle must
/// have been verified with [`VerifyScope::All`].
pub fn write_archive(
    bundle: &VerifiedBundle,
    out: &Path,
    format: ArchiveFormat,
) -> Result<ArchiveSummary, BundleError> {
    if bundle.scope != VerifyScope::All {
        return Err(BundleError::InvalidSource(
            "archives are written only from bundles verified with VerifyScope::All".into(),
        ));
    }
    let manifest = &bundle.manifest;
    let root = bundle_root_name(&manifest.version, manifest.target);
    let mut members = vec![Member {
        name: format!("{root}/{MANIFEST_FILE_NAME}"),
        source: bundle.dir.join(MANIFEST_FILE_NAME),
        mode: 0o644,
    }];
    if crate::read_signature(&bundle.dir)?.is_some() {
        members.push(Member {
            name: format!("{root}/{}", crate::SIGNATURE_FILE_NAME),
            source: bundle.dir.join(crate::SIGNATURE_FILE_NAME),
            mode: 0o644,
        });
    }
    for file in &manifest.files {
        members.push(Member {
            name: format!("{root}/{}", file.path),
            source: join_relative(&bundle.dir, &file.path),
            mode: if file.executable { 0o755 } else { 0o644 },
        });
    }
    members.sort_by(|a, b| a.name.cmp(&b.name));
    let mtime = u64::try_from(manifest.created_at.unix_millis().div_euclid(1000)).unwrap_or(0);

    let temporary = temp_sibling(out, "partial");
    let written = match format {
        ArchiveFormat::Zip => zip_format::write(&temporary, &root, &members, mtime),
        ArchiveFormat::TarGz => tar_format::write(&temporary, &root, &members, mtime),
    }
    .and_then(|()| {
        fs::rename(&temporary, out).map_err(|error| {
            BundleError::io(format!("cannot move archive to `{}`", out.display()), error)
        })
    });
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    let (sha256, size) = sha256_file(out)
        .map_err(|error| BundleError::io(format!("cannot read `{}`", out.display()), error))?;
    Ok(ArchiveSummary {
        path: out.to_path_buf(),
        sha256,
        size,
        entries: members.len() + 1,
    })
}

/// Limits applied while extracting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtractLimits {
    pub max_entries: usize,
    pub max_total_bytes: u64,
    pub max_file_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: 16_384,
            max_total_bytes: 4 * 1024 * 1024 * 1024,
            max_file_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

/// Extract `archive` into the empty directory `destination` and return the bundle
/// directory (the archive's single top-level directory, which must hold `bundle.json`).
/// The extracted files are not verified here; install verifies them against the manifest.
/// `destination` is not created, so nothing is written in its place if its drive is removed.
pub fn extract_archive(
    archive: &Path,
    destination: &Path,
    limits: &ExtractLimits,
) -> Result<PathBuf, BundleError> {
    extract_archive_metered(archive, destination, limits, &mut |_| true)
}

/// [`extract_archive`] that `meter` follows (by extracted bytes) and can stop.
pub fn extract_archive_metered(
    archive: &Path,
    destination: &Path,
    limits: &ExtractLimits,
    meter: Meter<'_>,
) -> Result<PathBuf, BundleError> {
    let format = ArchiveFormat::detect(archive).ok_or_else(|| unknown_format(archive))?;
    let mut sink = Extractor {
        destination: destination.to_path_buf(),
        limits: *limits,
        entries: 0,
        total_bytes: 0,
        root: None,
        seen: HashSet::new(),
        meter,
    };
    match format {
        ArchiveFormat::Zip => zip_format::extract(archive, &mut sink)?,
        ArchiveFormat::TarGz => tar_format::extract(archive, &mut sink)?,
    }
    let root = sink
        .root
        .ok_or_else(|| BundleError::Archive("the archive is empty".into()))?;
    let bundle_dir = destination.join(&root);
    if !bundle_dir.join(MANIFEST_FILE_NAME).is_file() {
        return Err(BundleError::Archive(format!(
            "`{root}/{MANIFEST_FILE_NAME}` is missing"
        )));
    }
    Ok(bundle_dir)
}

/// `bundle.json` and `bundle.sig` as an archive holds them. Nothing about them was checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveHead {
    pub manifest: Vec<u8>,
    pub signature: Option<Vec<u8>>,
}

/// Read what `archive` says about itself without writing anything. It is for showing a
/// package before it is installed; extraction and verification look at everything again.
pub fn read_head(archive: &Path, limits: &ExtractLimits) -> Result<ArchiveHead, BundleError> {
    let mut manifest = None;
    let mut signature = None;
    let mut visit = |name: &str, size: u64, reader: &mut dyn Read| {
        let (slot, limit) = match name.split_once('/') {
            Some((_, MANIFEST_FILE_NAME)) => (&mut manifest, MAX_MANIFEST_BYTES),
            Some((_, SIGNATURE_FILE_NAME)) => (&mut signature, MAX_SIGNATURE_BYTES),
            _ => return Ok(true),
        };
        if size > limit {
            return Err(BundleError::ArchiveLimit(format!(
                "`{name}` is larger than {limit} bytes"
            )));
        }
        let mut bytes = Vec::new();
        reader
            .take(limit)
            .read_to_end(&mut bytes)
            .map_err(|error| BundleError::Archive(format!("cannot read `{name}`: {error}")))?;
        *slot = Some(bytes);
        Ok(manifest.is_none() || signature.is_none())
    };
    match ArchiveFormat::detect(archive) {
        Some(ArchiveFormat::Zip) => zip_format::visit_files(archive, limits, &mut visit)?,
        Some(ArchiveFormat::TarGz) => tar_format::visit_files(archive, limits, &mut visit)?,
        None => return Err(unknown_format(archive)),
    }
    Ok(ArchiveHead {
        manifest: manifest.ok_or_else(|| {
            BundleError::Archive(format!("there is no `{MANIFEST_FILE_NAME}` in the archive"))
        })?,
        signature,
    })
}

/// Called with the name, size, and content of every regular file until it says `false`.
type Visitor<'a> = &'a mut dyn FnMut(&str, u64, &mut dyn Read) -> Result<bool, BundleError>;

fn unknown_format(archive: &Path) -> BundleError {
    BundleError::Archive(format!(
        "`{}` is not a .zip or .tar.gz file",
        archive.display()
    ))
}

fn too_many_entries(limits: &ExtractLimits) -> BundleError {
    BundleError::ArchiveLimit(format!("more than {} entries", limits.max_entries))
}

/// How many bytes `archive` holds when it is unpacked, for progress and a check of the
/// free space: what a `.zip` declares, or roughly what the end of a `.tar.gz` says.
/// `None` when it cannot be read; [`extract_archive`] then says why.
pub fn unpacked_bytes(archive: &Path) -> Option<u64> {
    match ArchiveFormat::detect(archive)? {
        ArchiveFormat::Zip => zip_format::unpacked_bytes(archive),
        ArchiveFormat::TarGz => tar_format::unpacked_bytes(archive),
    }
}

/// An entry refused as unsafe (traversal, absolute path, link, special file, ...).
pub(crate) fn unsafe_entry(name: &str, reason: impl Into<String>) -> BundleError {
    BundleError::ArchiveEntry {
        name: name.to_owned(),
        reason: reason.into(),
    }
}

/// Validating writer shared by both formats.
pub(crate) struct Extractor<'a> {
    destination: PathBuf,
    limits: ExtractLimits,
    entries: usize,
    total_bytes: u64,
    root: Option<String>,
    seen: HashSet<String>,
    meter: Meter<'a>,
}

impl Extractor<'_> {
    fn admit(&mut self, raw: &str) -> Result<PathBuf, BundleError> {
        self.entries += 1;
        if self.entries > self.limits.max_entries {
            return Err(too_many_entries(&self.limits));
        }
        validate_bundle_path(raw).map_err(|reason| unsafe_entry(raw, reason))?;
        let (root, _) = raw.split_once('/').unwrap_or((raw, ""));
        match &self.root {
            None => self.root = Some(root.to_owned()),
            Some(existing) if existing == root => {}
            Some(existing) => {
                return Err(unsafe_entry(
                    raw,
                    format!(
                        "entries must share one top-level directory (`{existing}` and `{root}`)"
                    ),
                ));
            }
        }
        if !self.seen.insert(fold(raw)) {
            return Err(unsafe_entry(
                raw,
                "appears more than once (names are compared case-insensitively)",
            ));
        }
        Ok(join_relative(&self.destination, raw))
    }

    pub(crate) fn directory(&mut self, raw: &str) -> Result<(), BundleError> {
        let raw = raw.strip_suffix('/').unwrap_or(raw);
        self.admit(raw)?;
        self.create_folder(raw, raw)
    }

    /// Create `folder`, which the entry `raw` is or is in.
    fn create_folder(&self, folder: &str, raw: &str) -> Result<(), BundleError> {
        match create_dirs_below(&self.destination, Path::new(folder)) {
            Ok(_) => Ok(()),
            // Only this archive writes here.
            Err(BundleError::Drive(DriveError::UnsafeComponent(_))) => Err(unsafe_entry(
                raw,
                "is in a folder where the archive has a file",
            )),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn file(
        &mut self,
        raw: &str,
        declared_size: u64,
        reader: &mut dyn Read,
    ) -> Result<(), BundleError> {
        let path = self.admit(raw)?;
        let Some((folder, _)) = raw.rsplit_once('/') else {
            return Err(unsafe_entry(
                raw,
                "is not inside the bundle's top-level directory",
            ));
        };
        if declared_size > self.limits.max_file_bytes
            || self.total_bytes + declared_size > self.limits.max_total_bytes
        {
            return Err(BundleError::ArchiveLimit(format!(
                "`{raw}` ({declared_size} bytes) exceeds the limits of {} bytes per file and {} bytes in total",
                self.limits.max_file_bytes, self.limits.max_total_bytes
            )));
        }
        self.create_folder(folder, raw)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                // Windows refuses access to a folder that is opened as a file.
                if error.kind() == ErrorKind::AlreadyExists || path.is_dir() {
                    unsafe_entry(raw, "is a file where the archive has a folder")
                } else {
                    BundleError::io(format!("cannot create `{}`", path.display()), error)
                }
            })?;
        let written = copy_metered(
            &mut reader.take(declared_size + 1),
            &mut output,
            self.meter,
            &|error| BundleError::Archive(format!("cannot extract `{raw}`: {error}")),
            &|error| BundleError::io(format!("cannot write `{}`", path.display()), error),
        )?;
        if written != declared_size {
            return Err(BundleError::Archive(format!(
                "`{raw}` holds {written} bytes but declares {declared_size}"
            )));
        }
        self.total_bytes += written;
        Ok(())
    }
}
