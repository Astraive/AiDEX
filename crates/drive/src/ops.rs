//! Drive root resolution plus the `init` and `status` operations.

use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    CURRENT_SCHEMA_VERSION, DriveError, DriveLayout, DriveManifest, MANIFEST_FILE_NAME,
    StoredManifest,
    migration::migrate_v1_manifest,
    paths::{Access, create_dirs_beneath},
    platform::{available_bytes, is_windows_drive_root, require_removable},
    staged::{remove_staged, sync_directory, write_staged},
};

/// Root-level staging file for a new manifest; stale copies are replaced.
pub(crate) const INIT_TEMP_FILE_NAME: &str = "aidex-drive.json.init-tmp";

pub(crate) const MIN_FREE_BYTES: u64 = 10 * 1024 * 1024;

/// Filesystem health for a resolved AiDEX drive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DriveStatus {
    /// Canonical drive root.
    pub root: PathBuf,
    /// Whether a create-new write probe succeeded and was removed.
    pub writable: bool,
    /// Available bytes when reported by the platform.
    pub free_bytes: Option<u64>,
    /// Manifest schema version; status only succeeds when it is supported.
    pub schema_version: Option<u32>,
}

impl DriveStatus {
    /// Whether the manifest uses an older supported schema that `aidex init` migrates.
    pub fn migration_required(&self) -> bool {
        self.schema_version
            .is_some_and(|version| version < CURRENT_SCHEMA_VERSION)
    }

    /// User-facing advice when [`Self::migration_required`] is true.
    pub fn migration_advice(&self) -> Option<String> {
        let version = self.schema_version.filter(|_| self.migration_required())?;
        Some(format!(
            "manifest schema v{version} can be migrated to v{CURRENT_SCHEMA_VERSION}; run `aidex init --drive {}` (the original manifest is kept as a backup)",
            self.root.display()
        ))
    }
}

/// Options for [`init_with`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InitOptions {
    /// Require the root to be a recognized removable volume (default `true`).
    ///
    /// `false` is intended only for tests, explicitly chosen developer folders, and
    /// the installer's per-user folder; AiDEX never disables the check implicitly.
    /// Manifest validation, migration, directory creation, and the free-space check
    /// still apply.
    pub require_removable: bool,
}

impl Default for InitOptions {
    fn default() -> Self {
        Self {
            require_removable: true,
        }
    }
}

/// Options for [`status_with`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatusOptions {
    /// Require the root to be a recognized removable volume (default `true`).
    ///
    /// `false` lets frontends report the health of an explicitly chosen developer
    /// folder (for example `AIDEX_DRIVE_ROOT` pointing at a temporary directory) or of
    /// a per-user install; [`status`] never skips the check.
    pub require_removable: bool,
}

impl Default for StatusOptions {
    fn default() -> Self {
        Self {
            require_removable: true,
        }
    }
}

/// Resolve an explicit drive root or `AIDEX_DRIVE_ROOT` from a portable launcher.
pub fn resolve_root(explicit: Option<&Path>) -> Result<PathBuf, DriveError> {
    let root = match explicit {
        Some(path) => path.to_path_buf(),
        None => std::env::var_os("AIDEX_DRIVE_ROOT")
            .map(PathBuf::from)
            .ok_or_else(|| {
                DriveError::Discovery(
                    "no active drive; pass `--drive PATH` or set AIDEX_DRIVE_ROOT in the portable launcher"
                        .into(),
                )
            })?,
    };
    if is_windows_drive_root(&root) && !cfg!(windows) {
        return Err(DriveError::InvalidRoot(format!(
            "Windows drive path `{}` cannot be accessed on this host",
            root.display()
        )));
    }
    let metadata = fs::metadata(&root)
        .map_err(|error| DriveError::InvalidRoot(format!("{}: {error}", root.display())))?;
    if !metadata.is_dir() {
        return Err(DriveError::InvalidRoot(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    fs::canonicalize(&root)
        .map_err(|error| DriveError::InvalidRoot(format!("{}: {error}", root.display())))
}

/// Initialize manifest-declared directories on a removable drive without replacing
/// existing content. A valid schema-v1 manifest is explicitly migrated to v2 first.
/// Safe to retry after interruption; malformed or unsupported manifests are never changed.
pub fn init(root: impl AsRef<Path>) -> Result<DriveStatus, DriveError> {
    init_with(root, InitOptions::default())
}

/// [`init`] with explicit options; see [`InitOptions::require_removable`].
pub fn init_with(root: impl AsRef<Path>, options: InitOptions) -> Result<DriveStatus, DriveError> {
    let root = resolve_root(Some(root.as_ref()))?;
    if options.require_removable {
        require_removable(&root)?;
    }
    let free = available_bytes(&root)?;
    // The manifest comes last, so where one is, the folders were created.
    let stored = read_stored_manifest(&root.join(MANIFEST_FILE_NAME));
    let initialized = matches!(stored, Ok((StoredManifest::V2(_), _)));
    if free < MIN_FREE_BYTES && !initialized {
        return Err(DriveError::LowSpace {
            available: free,
            required: MIN_FREE_BYTES,
        });
    }
    initialize_at(&root)?;
    status_at(&root, true, Some(free))
}

/// Inspect drive health without creating directories or repairing a manifest.
/// A schema-v1 drive succeeds and reports [`DriveStatus::migration_required`].
pub fn status(root: impl AsRef<Path>) -> Result<DriveStatus, DriveError> {
    status_with(root, StatusOptions::default())
}

/// [`status`] with explicit options; see [`StatusOptions::require_removable`].
/// Never creates directories or repairs a manifest.
pub fn status_with(
    root: impl AsRef<Path>,
    options: StatusOptions,
) -> Result<DriveStatus, DriveError> {
    let root = resolve_root(Some(root.as_ref()))?;
    if options.require_removable {
        require_removable(&root)?;
    }
    let writable = writable_probe(&root).is_ok();
    let free_bytes = available_bytes(&root).ok();
    status_at(&root, writable, free_bytes)
}

pub(crate) fn initialize_at(root: &Path) -> Result<(), DriveError> {
    let manifest_path = root.join(MANIFEST_FILE_NAME);
    let manifest = match read_stored_manifest(&manifest_path) {
        Ok((StoredManifest::V2(manifest), _)) => manifest,
        Ok((StoredManifest::V1(legacy), original)) => {
            writable_probe(root)?;
            migrate_v1_manifest(root, &original, &legacy)?
        }
        Err(DriveError::MissingManifest(_)) => DriveManifest::current(),
        Err(error) => return Err(error),
    };
    writable_probe(root)?;

    for (name, relative) in manifest.layout.entries() {
        let access = if DriveLayout::is_private(name) {
            Access::Owner
        } else {
            Access::Default
        };
        create_dirs_beneath(root, relative.as_str().split('/').map(OsStr::new), access)?;
    }

    install_manifest(root, &manifest, &mut |staged, live| {
        fs::rename(staged, live)
    })
}

/// Write `manifest` unless the drive has one by now (it did before, or another `init` won):
/// staged, synced, then renamed, so an interruption leaves no manifest or a whole one.
fn install_manifest(
    root: &Path,
    manifest: &DriveManifest,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), DriveError> {
    let manifest_path = root.join(MANIFEST_FILE_NAME);
    let staged = root.join(INIT_TEMP_FILE_NAME);
    let json = manifest
        .to_json()
        .map_err(|error| DriveError::Io(format!("cannot serialize manifest: {error}")))?;
    let stored = || match read_stored_manifest(&manifest_path) {
        Ok((StoredManifest::V2(_), _)) => Ok(true),
        Ok((StoredManifest::V1(_), _)) => Err(DriveError::MigrationRequired(root.to_path_buf())),
        Err(DriveError::MissingManifest(_)) => Ok(false),
        Err(error) => Err(error),
    };
    if stored()? {
        return Ok(());
    }
    write_staged(&staged, json.as_bytes())?;
    // Removable filesystems offer no rename that refuses to replace, so look again.
    let result = match stored() {
        Ok(true) => Ok(()),
        Ok(false) => match rename(&staged, &manifest_path) {
            Ok(()) => {
                sync_directory(root);
                return Ok(());
            }
            // A concurrent `init` may have renamed the staging file first.
            Err(_) if matches!(stored(), Ok(true)) => Ok(()),
            Err(error) => Err(DriveError::Io(format!(
                "cannot create manifest `{}`: {error}",
                manifest_path.display()
            ))),
        },
        Err(error) => Err(error),
    };
    remove_staged(&staged);
    result
}

fn status_at(
    root: &Path,
    writable: bool,
    free_bytes: Option<u64>,
) -> Result<DriveStatus, DriveError> {
    let (manifest, _) = read_stored_manifest(&root.join(MANIFEST_FILE_NAME))?;
    Ok(DriveStatus {
        root: root.to_path_buf(),
        writable,
        free_bytes,
        schema_version: Some(manifest.schema_version()),
    })
}

/// Read and decode a regular-file manifest at any supported schema version, returning
/// the exact bytes alongside it. Never modifies the file.
pub(crate) fn read_stored_manifest(path: &Path) -> Result<(StoredManifest, Vec<u8>), DriveError> {
    let corrupt = |reason: String| DriveError::CorruptManifest(path.to_path_buf(), reason);
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(DriveError::MissingManifest(path.to_path_buf()));
        }
        Err(error) => return Err(corrupt(error.to_string())),
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(corrupt("manifest is not a regular file".into()));
    }
    let bytes = fs::read(path).map_err(|error| corrupt(error.to_string()))?;
    let content =
        std::str::from_utf8(&bytes).map_err(|_| corrupt("manifest is not valid UTF-8".into()))?;
    let manifest =
        StoredManifest::from_json(content).map_err(|error| corrupt(error.to_string()))?;
    Ok((manifest, bytes))
}

/// Whether files can be created in the existing folder `root`: it creates one and deletes
/// it. A full volume is [`DriveError::LowSpace`], any other refusal [`DriveError::ReadOnly`].
pub fn writable_probe(root: &Path) -> Result<(), DriveError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = root.join(format!(".aidex-write-probe-{}-{stamp}", std::process::id()));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut file| file.write_all(b"aidex"))
        .map_err(|error| {
            // A full drive takes the name of the file, but not its content.
            let _ = fs::remove_file(&path);
            match DriveError::writing(root, String::new(), &error) {
                DriveError::Io(_) => DriveError::ReadOnly(format!("{}: {error}", root.display())),
                typed => typed,
            }
        })?;
    fs::remove_file(&path).map_err(|error| {
        DriveError::ReadOnly(format!("cannot remove temporary write probe: {error}"))
    })
}

#[cfg(test)]
#[path = "ops_tests.rs"]
mod tests;
