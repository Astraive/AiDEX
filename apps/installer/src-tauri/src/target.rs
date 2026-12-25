//! Where AiDEX is installed: the root of a removable drive, or a folder of the current user.
//! TypeScript mirrors: `packages/client/src/dto/installer.ts`.
//!
//! Inspecting creates nothing that stays. Preparing calls `aidex_drive::init_with`, which
//! creates the folders and the manifest and never formats, repartitions, or deletes anything.

use crate::error::SetupError;
use aidex_bundle::{
    daemon_is_running, journal_path, layout, read_manifest, CurrentPointer, Target as Host,
    TargetPointer, UpdateJournal,
};
use aidex_core::ServiceErrorCode;
use aidex_drive::{
    available_bytes, create_private_dir, init_with, resolve_root, status_with, volume_for,
    writable_probe, DriveError, DrivePaths, DriveStatus, InitOptions, StatusOptions, VolumeInfo,
    CURRENT_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// The folder of a standard install, inside the user's local application data.
const STANDARD_FOLDER: &str = "AiDEX";

/// What the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    /// The root of a removable drive.
    Portable { root: PathBuf },
    /// A folder of the current user on this computer.
    Standard,
}

/// `inspect_target`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TargetInspection {
    pub root: String,
    pub volume: VolumeInfo,
    pub eligible: bool,
    pub ineligible_reason: Option<String>,
    pub health: Option<DriveHealth>,
    pub health_error: Option<SetupError>,
    pub installation: Option<Installation>,
}

/// `aidex_drive::DriveStatus` in UI terms (same shape as the desktop's).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DriveHealth {
    pub writable: bool,
    pub free_bytes: Option<u64>,
    pub schema_version: Option<u32>,
    pub current_schema_version: u32,
    pub migration_required: bool,
    pub migration_advice: Option<String>,
}

/// What is installed at a target for this kind of computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Installation {
    /// The version that starts, if there is one.
    pub version: Option<String>,
    /// The version before it, which stays as the way back.
    pub previous: Option<String>,
    /// The active version has the desktop app.
    pub desktop: bool,
    /// What starts it.
    pub launcher: Option<String>,
    /// An install or update was interrupted. The next install puts it in order.
    pub unfinished: bool,
    /// AiDEX is running from this target.
    pub running: bool,
}

impl TargetInspection {
    /// What keeps an install from using this target. Creates a file for a moment to see
    /// whether that works.
    pub fn problem(&self) -> Option<SetupError> {
        if let Some(reason) = &self.ineligible_reason {
            return Some(not_eligible(reason.clone()));
        }
        if let Some(error) = &self.health_error {
            return Some(error.clone());
        }
        let folder = Path::new(&self.root).ancestors().find(|at| at.is_dir())?;
        writable_probe(folder).err().map(SetupError::from)
    }
}

impl From<&DriveStatus> for DriveHealth {
    fn from(status: &DriveStatus) -> Self {
        Self {
            writable: status.writable,
            free_bytes: status.free_bytes,
            schema_version: status.schema_version,
            current_schema_version: CURRENT_SCHEMA_VERSION,
            migration_required: status.migration_required(),
            migration_advice: status.migration_advice(),
        }
    }
}

/// Inspect `target`. `local_data` is the user's folder for application data.
pub fn inspect(target: &Target, local_data: Option<&Path>) -> Result<TargetInspection, SetupError> {
    match target {
        Target::Portable { root } => inspect_portable(root),
        Target::Standard => inspect_standard(local_data.ok_or_else(no_local_data)?),
    }
}

/// Create the folders and the manifest of `target`, unless they are there, and return its
/// root. Refuses what [`inspect`] calls not eligible.
pub fn prepare(target: &Target, local_data: Option<&Path>) -> Result<PathBuf, SetupError> {
    match target {
        Target::Portable { root } => prepare_portable(root),
        Target::Standard => prepare_standard(local_data.ok_or_else(no_local_data)?),
    }
}

/// The entry of the active version for `host` at the initialized target `paths`.
pub fn active_version(paths: &DrivePaths, host: Host) -> Option<TargetPointer> {
    let pointer = CurrentPointer::load(&layout::pointer_path(paths)).ok()??;
    pointer.get(host).cloned()
}

fn no_local_data() -> SetupError {
    SetupError::new(
        ServiceErrorCode::Unavailable,
        "no_local_data",
        "This computer has no folder for the data of your apps.",
    )
}

fn inspect_portable(root: &Path) -> Result<TargetInspection, SetupError> {
    let root = resolve_drive(root)?;
    let volume = volume_for(&root)?;
    let reason = ineligible_reason(&root, &volume);
    Ok(report(&root, volume, reason))
}

/// The folder of a standard install may not exist yet: then only what holds it is looked at.
fn inspect_standard(local_data: &Path) -> Result<TargetInspection, SetupError> {
    let root = standard_root(local_data)?;
    let mut volume = volume_for(existing_folder(local_data)?)?;
    volume.has_aidex_manifest = false;
    volume.schema_version = None;
    let reason = standard_ineligible_reason(&volume, folder_problem(local_data, &root)?);
    Ok(report(&root, volume, reason))
}

fn report(
    root: &Path,
    mut volume: VolumeInfo,
    ineligible_reason: Option<String>,
) -> TargetInspection {
    // The system answers for the folder itself; the list of volumes can leave some out.
    let existing = root.ancestors().find(|folder| folder.is_dir());
    if let Some(free) = existing.and_then(|folder| available_bytes(folder).ok()) {
        volume.free_bytes = Some(free);
    }
    let usable = ineligible_reason.is_none();
    let (health, health_error) = if usable && aidex_drive::has_manifest(root) {
        volume.has_aidex_manifest = true;
        match status_with(root, ANY_DRIVE) {
            Ok(status) => (Some(DriveHealth::from(&status)), None),
            Err(error) => (None, Some(SetupError::from(error))),
        }
    } else {
        (None, None)
    };
    if usable {
        volume.schema_version = health.as_ref().and_then(|health| health.schema_version);
    }
    TargetInspection {
        root: display_path(root),
        eligible: usable,
        ineligible_reason,
        installation: health.as_ref().and_then(|_| installation(root)),
        volume,
        health,
        health_error,
    }
}

/// Only [`ineligible_reason`] decides which drives are accepted.
const ANY_DRIVE: StatusOptions = StatusOptions {
    require_removable: false,
};

/// What is installed at `root`; `None` if nothing ever was.
fn installation(root: &Path) -> Option<Installation> {
    let host = Host::host()?;
    let paths = DrivePaths::open(root).ok()?;
    let active = active_version(&paths, host);
    let unfinished = matches!(
        UpdateJournal::load(&journal_path(&paths)),
        Ok(Some(journal)) if !journal.state.is_terminal()
    );
    if active.is_none() && !unfinished {
        return None;
    }
    let desktop = active.as_ref().is_some_and(|active| {
        aidex_bundle::parse_pointer_dir(&active.dir)
            .ok()
            .and_then(|name| read_manifest(&layout::versions_dir(&paths).join(name)).ok())
            .is_some_and(|(manifest, _)| manifest.desktop().is_some())
    });
    let launcher = launcher(root);
    Some(Installation {
        desktop,
        launcher: launcher.is_file().then(|| display_path(&launcher)),
        unfinished,
        running: daemon_is_running(&paths),
        previous: active
            .as_ref()
            .and_then(|active| active.previous.as_ref())
            .map(|previous| previous.version.clone()),
        version: active.map(|active| active.version),
    })
}

/// What starts AiDEX from `root` on this computer.
pub fn launcher(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        layout::WINDOWS_ROOT_LAUNCHER
    } else {
        layout::UNIX_ROOT_LAUNCHER
    })
}

/// Why AiDEX is not installed at `root` on `volume`, or `None` when it can be.
fn ineligible_reason(root: &Path, volume: &VolumeInfo) -> Option<String> {
    if volume.system {
        return Some("This is the system drive that holds the operating system.".into());
    }
    if !volume.removable.is_portable() {
        return Some(match volume.removable {
            aidex_drive::RemovableStatus::Unknown => {
                "AiDEX cannot tell what kind of drive this is, so it does not use it.".into()
            }
            _ => "This is an internal disk or the disk this computer runs from. AiDEX installs only on other removable or USB drives.".into(),
        });
    }
    if !same_path(root, &volume.root) {
        return Some(format!(
            "AiDEX installs at the top of a drive. Choose {} instead.",
            display_path(&volume.root)
        ));
    }
    None
}

fn standard_ineligible_reason(
    volume: &VolumeInfo,
    folder_problem: Option<String>,
) -> Option<String> {
    // The disk with the operating system stays, whatever it is attached to.
    if volume.removable.is_portable() && !volume.system {
        return Some(
            "Your app data is on a removable drive. Choose Portable to install there.".into(),
        );
    }
    folder_problem
}

/// What is in the way of the folder of a standard install.
fn folder_problem(local_data: &Path, root: &Path) -> Result<Option<String>, SetupError> {
    match fs::metadata(local_data) {
        Ok(metadata) if !metadata.is_dir() => {
            return Ok(Some(format!(
                "{} is a file, but it has to be a folder.",
                display_path(local_data)
            )));
        }
        Err(error) if error.kind() != ErrorKind::NotFound => {
            return Err(cannot("inspect", local_data, &error));
        }
        _ => {}
    }
    match fs::symlink_metadata(root) {
        Ok(metadata) if metadata.file_type().is_symlink() => Ok(Some(format!(
            "{} is a link. AiDEX installs only in a real folder.",
            display_path(root)
        ))),
        Ok(metadata) if !metadata.is_dir() => Ok(Some(format!(
            "{} is a file. Move it, then check again.",
            display_path(root)
        ))),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(cannot("inspect", root, &error)),
    }
}

fn prepare_portable(root: &Path) -> Result<PathBuf, SetupError> {
    let root = resolve_drive(root)?;
    let volume = volume_for(&root)?;
    if let Some(reason) = ineligible_reason(&root, &volume) {
        return Err(not_eligible(reason));
    }
    Ok(init_with(&root, InitOptions::default())?.root)
}

fn prepare_standard(local_data: &Path) -> Result<PathBuf, SetupError> {
    let inspection = inspect_standard(local_data)?;
    if let Some(reason) = inspection.ineligible_reason {
        return Err(not_eligible(reason));
    }
    fs::create_dir_all(local_data).map_err(|error| cannot("create", local_data, &error))?;
    let local_data =
        fs::canonicalize(local_data).map_err(|error| cannot("find", local_data, &error))?;
    let root = local_data.join(STANDARD_FOLDER);
    // Other people who use this computer must not read what AiDEX keeps here.
    match create_private_dir(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(cannot("create", &root, &error)),
    }
    // Something else may have taken its place since it was inspected.
    if let Some(reason) = folder_problem(&local_data, &root)? {
        return Err(not_eligible(reason));
    }
    let options = InitOptions {
        require_removable: false,
    };
    Ok(init_with(&root, options)?.root)
}

fn not_eligible(reason: String) -> SetupError {
    SetupError::new(ServiceErrorCode::InvalidArgument, "not_eligible", reason)
}

/// A drive that is not there any more was unplugged: only drives that are there are offered.
fn resolve_drive(root: &Path) -> Result<PathBuf, SetupError> {
    resolve_root(Some(root)).map_err(|error| match error {
        DriveError::InvalidRoot(detail) => SetupError::drive_removed(detail),
        other => other.into(),
    })
}

fn cannot(what: &str, path: &Path, error: &std::io::Error) -> SetupError {
    SetupError::writing(
        format!("AiDEX cannot {what} the folder {}.", display_path(path)),
        path,
        error,
    )
}

/// A path for display: Windows verbatim disk prefixes (`\\?\H:\`) are removed.
pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_owned(),
        _ => text.into_owned(),
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    let normalize = |path: &Path| -> PathBuf {
        let text = display_path(path);
        PathBuf::from(if cfg!(windows) {
            text.to_ascii_lowercase()
        } else {
            text
        })
    };
    normalize(left) == normalize(right)
}

fn standard_root(local_data: &Path) -> Result<PathBuf, SetupError> {
    match fs::canonicalize(local_data) {
        Ok(path) => Ok(path.join(STANDARD_FOLDER)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(local_data.join(STANDARD_FOLDER)),
        Err(error) => Err(cannot("find", local_data, &error)),
    }
}

/// The nearest folder at or above `path` that exists.
fn existing_folder(path: &Path) -> Result<PathBuf, SetupError> {
    let folder = path
        .ancestors()
        .find(|folder| folder.is_dir())
        .ok_or_else(|| cannot("find", path, &ErrorKind::NotFound.into()))?;
    fs::canonicalize(folder).map_err(|error| cannot("find", folder, &error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aidex_drive::RemovableStatus;

    fn standard(local_data: &Path) -> TargetInspection {
        inspect(&Target::Standard, Some(local_data)).unwrap()
    }

    fn volume(root: &str, removable: RemovableStatus, system: bool) -> VolumeInfo {
        VolumeInfo {
            root: root.into(),
            label: None,
            filesystem: Some("exFAT".into()),
            total_bytes: Some(64 << 30),
            free_bytes: Some(60 << 30),
            removable,
            system,
            has_aidex_manifest: false,
            schema_version: None,
        }
    }

    #[test]
    fn only_portable_non_system_volume_roots_are_eligible() {
        let root = if cfg!(windows) { r"H:\" } else { "/media/usb" };
        let usb = volume(root, RemovableStatus::UsbFixed, false);
        assert_eq!(ineligible_reason(Path::new(root), &usb), None);
        let stick = volume(root, RemovableStatus::Removable, false);
        assert_eq!(ineligible_reason(Path::new(root), &stick), None);

        let system = volume(root, RemovableStatus::UsbFixed, true);
        assert!(ineligible_reason(Path::new(root), &system)
            .unwrap()
            .contains("system drive"));
        // Every volume of the disk the computer runs from is `Fixed` as well.
        let internal = volume(root, RemovableStatus::Fixed, false);
        let reason = ineligible_reason(Path::new(root), &internal).unwrap();
        assert!(reason.contains("internal disk"), "{reason}");
        assert!(
            reason.contains("the disk this computer runs from"),
            "{reason}"
        );
        let unknown = volume(root, RemovableStatus::Unknown, false);
        assert!(ineligible_reason(Path::new(root), &unknown).is_some());

        let nested = Path::new(root).join("AiDEX");
        assert!(ineligible_reason(&nested, &stick)
            .unwrap()
            .contains("top of a drive"));
    }

    #[test]
    fn a_folder_that_is_not_a_drive_is_refused_without_writing() {
        let folder = tempfile::tempdir().unwrap();
        let target = Target::Portable {
            root: folder.path().into(),
        };
        let inspection = inspect(&target, None).unwrap();
        assert!(!inspection.eligible);
        assert!(inspection.ineligible_reason.is_some());
        assert_eq!(inspection.problem().unwrap().kind, "not_eligible");
        assert_eq!(prepare(&target, None).unwrap_err().kind, "not_eligible");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_drive_that_is_gone_was_unplugged() {
        let folder = tempfile::tempdir().unwrap();
        let target = Target::Portable {
            root: folder.path().join("stick"),
        };
        assert_eq!(inspect(&target, None).unwrap_err().kind, "drive_removed");
        assert_eq!(prepare(&target, None).unwrap_err().kind, "drive_removed");
    }

    #[test]
    fn a_standard_install_keeps_the_files_that_are_there() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("AiDEX");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("notes.txt"), "keep this file").unwrap();

        let seen = standard(data.path());
        assert!(seen.eligible, "{:?}", seen.ineligible_reason);
        assert_eq!(seen.root, display_path(&fs::canonicalize(&root).unwrap()));
        assert_eq!((seen.health, seen.installation), (None, None));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

        prepare(&Target::Standard, Some(data.path())).unwrap();
        let notes = fs::read_to_string(root.join("notes.txt")).unwrap();
        assert_eq!(notes, "keep this file");
        let seen = standard(data.path());
        let health = seen.health.unwrap();
        assert!(health.writable && !health.migration_required);
        assert_eq!(health.schema_version, Some(CURRENT_SCHEMA_VERSION));
        assert_eq!(seen.installation, None);
        // A second time changes nothing.
        prepare(&Target::Standard, Some(data.path())).unwrap();
    }

    #[test]
    fn the_folder_for_app_data_is_created_when_it_is_missing() {
        let user = tempfile::tempdir().unwrap();
        let data = user.path().join("share/data");
        let seen = standard(&data);
        assert!(seen.eligible, "{:?}", seen.ineligible_reason);
        assert_eq!(seen.problem(), None);
        assert_eq!(fs::read_dir(user.path()).unwrap().count(), 0);
        prepare(&Target::Standard, Some(&data)).unwrap();
        assert!(data.join("AiDEX/aidex-drive.json").is_file());
        let error = inspect(&Target::Standard, None).unwrap_err();
        assert_eq!(error.kind, "no_local_data");
    }

    #[cfg(unix)]
    #[test]
    fn a_new_standard_install_is_for_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let data = tempfile::tempdir().unwrap();
        prepare(&Target::Standard, Some(data.path())).unwrap();
        for folder in ["AiDEX", "AiDEX/private", "AiDEX/private/sessions"] {
            let folder = data.path().join(folder);
            let mode = fs::metadata(&folder).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{}", folder.display());
        }
    }

    #[test]
    fn a_manifest_that_cannot_be_read_is_reported_and_left_alone() {
        let data = tempfile::tempdir().unwrap();
        let manifest = data.path().join("AiDEX/aidex-drive.json");
        fs::create_dir_all(&manifest).unwrap();
        let folder = standard(data.path());
        fs::remove_dir(&manifest).unwrap();
        fs::write(&manifest, "{").unwrap();
        let text = standard(data.path());
        for seen in [folder, text] {
            assert!(seen.volume.has_aidex_manifest);
            assert_eq!(seen.health, None);
            assert_eq!(seen.problem(), seen.health_error);
            assert_eq!(seen.health_error.unwrap().kind, "corrupt_manifest");
        }
        prepare(&Target::Standard, Some(data.path())).unwrap_err();
        assert_eq!(fs::read_to_string(manifest).unwrap(), "{");
    }

    #[test]
    fn a_file_in_the_place_of_a_folder_is_refused_and_kept() {
        let user = tempfile::tempdir().unwrap();
        let root = user.path().join("AiDEX");
        fs::write(&root, "not a folder").unwrap();
        // First as the folder of AiDEX, then as the folder of all app data.
        for data in [user.path(), root.as_path()] {
            let seen = standard(data);
            assert!(!seen.eligible);
            let reason = seen.ineligible_reason.unwrap();
            assert!(reason.contains("is a file"), "{reason}");
            let error = prepare(&Target::Standard, Some(data)).unwrap_err();
            assert_eq!(error.kind, "not_eligible");
        }
        assert_eq!(fs::read_to_string(root).unwrap(), "not a folder");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_place_of_the_folder_is_not_followed() {
        let user = tempfile::tempdir().unwrap();
        let elsewhere = user.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, user.path().join("AiDEX")).unwrap();
        let reason = standard(user.path()).ineligible_reason.unwrap();
        assert!(reason.contains("is a link"), "{reason}");
        let error = prepare(&Target::Standard, Some(user.path())).unwrap_err();
        assert_eq!(error.kind, "not_eligible");
        assert_eq!(fs::read_dir(elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn a_standard_install_goes_on_the_disk_of_the_system_whatever_it_is() {
        for removable in [RemovableStatus::Removable, RemovableStatus::UsbFixed] {
            let mut volume = volume("/", removable, false);
            let reason = standard_ineligible_reason(&volume, None).unwrap();
            assert!(reason.contains("removable drive"), "{reason}");
            // Small laptops have their system on a memory card, and any computer can start
            // from a USB drive.
            volume.system = true;
            assert_eq!(standard_ineligible_reason(&volume, None), None);
        }
        let fixed = volume("/", RemovableStatus::Fixed, false);
        assert_eq!(standard_ineligible_reason(&fixed, None), None);
    }

    #[test]
    fn display_paths_drop_the_verbatim_disk_prefix_only() {
        assert_eq!(display_path(Path::new(r"\\?\H:\")), r"H:\");
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\server\share")),
            r"\\?\UNC\server\share"
        );
    }
}
