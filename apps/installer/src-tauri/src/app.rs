//! Tauri composition for the setup wizard.

use crate::{commands, install::Setup};
use aidex_updater::UpdaterConfig;
use std::{thread, time::Duration};
use tauri::{Manager, Window, WindowEvent};

/// How long closing the window waits for an install to stop and tidy up.
const STOP_PATIENCE: Duration = Duration::from_secs(60);

/// Build and run the setup app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let local_data = app.path().local_data_dir().ok();
            app.manage(Setup::new(UpdaterConfig::builtin()?, local_data));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<Setup>().is_busy() {
                    api.prevent_close();
                    stop_and_exit(window);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_drives,
            commands::inspect_target,
            commands::find_package,
            commands::choose_package,
            commands::check_install,
            commands::start_install,
            commands::install_status,
            commands::current_install,
            commands::cancel_install,
            commands::launch_installed,
            commands::host_profile,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run AiDEX setup");
}

/// Closing the window cancels a running install. Setup ends once the target is in order.
fn stop_and_exit(window: &Window) {
    let app = window.app_handle().clone();
    let setup = window.state::<Setup>().inner().clone();
    thread::spawn(move || {
        setup.stop(STOP_PATIENCE);
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use crate::commands::COMMANDS;
    use serde_json::Value;

    #[test]
    fn the_capability_grants_exactly_the_registered_commands() {
        let capability: Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let mut granted: Vec<String> = capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|permission| permission.as_str().unwrap().to_owned())
            .collect();
        granted.sort();
        let mut expected: Vec<String> = COMMANDS
            .iter()
            .map(|command| format!("allow-{}", command.replace('_', "-")))
            .collect();
        expected.sort();
        assert_eq!(granted, expected);
    }

    #[test]
    fn the_build_manifest_and_handler_list_name_every_command() {
        let build = include_str!("../build.rs");
        let app = include_str!("app.rs");
        for command in COMMANDS {
            assert!(
                build.contains(&format!("\"{command}\"")),
                "build.rs lacks {command}"
            );
            assert!(
                app.contains(&format!("commands::{command},")),
                "app.rs lacks {command}"
            );
        }
    }
}
