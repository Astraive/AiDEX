//! `#[tauri::command]` adapters. Each hands its work to a blocking worker (volume queries
//! run PowerShell on Windows) and returns `SetupError` on failure.

use crate::{
    error::SetupError,
    install::{InstallPlan, Setup},
    package::{self, PackageReport},
    target::{Target, TargetInspection},
};
use aidex_drive::VolumeInfo;
use aidex_host::HostProfile;
use aidex_updater::jobs::InstallJob;
use std::path::PathBuf;
use tauri::{State, Window};
use tauri_plugin_dialog::DialogExt;

/// Every command; tests check `build.rs`, `app.rs`, and the capability file against it.
#[cfg(test)]
pub const COMMANDS: &[&str] = &[
    "list_drives",
    "inspect_target",
    "find_package",
    "choose_package",
    "check_install",
    "start_install",
    "install_status",
    "current_install",
    "cancel_install",
    "launch_installed",
    "host_profile",
];

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, SetupError> + Send + 'static,
) -> Result<T, SetupError> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|error| SetupError::internal(format!("setup worker failed: {error}")))?
}

/// Mounted volumes with capacity, attachment, and AiDEX manifest state.
#[tauri::command]
pub async fn list_drives() -> Result<Vec<VolumeInfo>, SetupError> {
    blocking(|| aidex_drive::list_volumes().map_err(SetupError::from)).await
}

/// Whether AiDEX can be installed at `target`, and what is there already.
#[tauri::command]
pub async fn inspect_target(
    setup: State<'_, Setup>,
    target: Target,
) -> Result<TargetInspection, SetupError> {
    let setup = setup.inner().clone();
    blocking(move || setup.inspect(&target)).await
}

/// The package that came with Setup, if there is one.
#[tauri::command]
pub async fn find_package(setup: State<'_, Setup>) -> Result<Option<PackageReport>, SetupError> {
    let setup = setup.inner().clone();
    blocking(move || {
        let program = std::env::current_exe()
            .map_err(|error| SetupError::internal(format!("cannot find Setup itself: {error}")))?;
        Ok(package::find(&program, setup.config()))
    })
    .await
}

/// Let the user choose a package file; `None` if they close the dialog.
#[tauri::command]
pub async fn choose_package(
    window: Window,
    setup: State<'_, Setup>,
) -> Result<Option<PackageReport>, SetupError> {
    let setup = setup.inner().clone();
    let dialog = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose an AiDEX package")
        .add_filter("AiDEX package", &["zip", "gz", "tgz"]);
    blocking(move || {
        let Some(file) = dialog.blocking_pick_file() else {
            return Ok(None);
        };
        let path = file
            .into_path()
            .map_err(|error| SetupError::internal(format!("cannot open this file: {error}")))?;
        Ok(Some(package::report(&path, setup.config())))
    })
    .await
}

/// What installing `package` at `target` would do, and what is in the way. Writes nothing.
#[tauri::command]
pub async fn check_install(
    setup: State<'_, Setup>,
    target: Target,
    package: PathBuf,
) -> Result<InstallPlan, SetupError> {
    let setup = setup.inner().clone();
    blocking(move || setup.check(&target, &package)).await
}

/// Check once more, prepare the target, and install in the background.
#[tauri::command]
pub async fn start_install(
    setup: State<'_, Setup>,
    target: Target,
    package: PathBuf,
) -> Result<InstallJob, SetupError> {
    let setup = setup.inner().clone();
    blocking(move || setup.start(&target, &package)).await
}

/// How far an install is.
#[tauri::command]
pub async fn install_status(setup: State<'_, Setup>, id: String) -> Result<InstallJob, SetupError> {
    setup.status(&id)
}

/// The install that is running, if there is one.
#[tauri::command]
pub async fn current_install(setup: State<'_, Setup>) -> Result<Option<InstallJob>, SetupError> {
    let setup = setup.inner().clone();
    blocking(move || Ok(setup.current())).await
}

/// Stop an install; `false` if its version is being activated already.
#[tauri::command]
pub async fn cancel_install(setup: State<'_, Setup>, id: String) -> Result<bool, SetupError> {
    Ok(setup.cancel(&id))
}

/// Open the AiDEX that a finished install put on its target.
#[tauri::command]
pub async fn launch_installed(setup: State<'_, Setup>, id: String) -> Result<(), SetupError> {
    let setup = setup.inner().clone();
    blocking(move || setup.launch(&id)).await
}

/// Read-only host facts (`aidex-host`).
#[tauri::command]
pub async fn host_profile() -> Result<HostProfile, SetupError> {
    blocking(|| Ok(HostProfile::current())).await
}
