import type { HostProfile } from "../dto/host";
import type { BackendCapabilities } from "../dto/sandbox";
import type { AidexStatus, DriveReport } from "../dto/status";

/**
 * The desktop's own Tauri commands (apps/desktop/src-tauri/src/commands/mod.rs) with their arguments
 * and results. The `rpc_*` commands, which carry daemon methods, are in `../rpc` and `../desktop`.
 */
export type DesktopCommands = {
  aidex_status: { params: undefined; result: AidexStatus };
  drive_status: { params: undefined; result: DriveReport };
  host_profile: { params: undefined; result: HostProfile };
  sandbox_capabilities: { params: undefined; result: BackendCapabilities };
  daemon_start: { params: undefined; result: AidexStatus };
  daemon_stop: { params: undefined; result: AidexStatus };
  select_drive: { params: { path: string }; result: AidexStatus };
  set_ui_scale: { params: { percent: number }; result: null };
};
