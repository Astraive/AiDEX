import type { VolumeInfo } from "../dto/drive";
import type { HostProfile } from "../dto/host";
import type { DriveInspection, InitReport } from "../dto/installer";

/**
 * The installer's Tauri commands (apps/installer/src-tauri/src/commands.rs) with their arguments and
 * results. These run in the installer itself, not in the daemon, so they are not part of `RpcMethods`.
 */
export type InstallerCommands = {
  list_drives: { params: undefined; result: VolumeInfo[] };
  inspect_drive: { params: { root: string }; result: DriveInspection };
  init_drive: { params: { root: string }; result: InitReport };
  inspect_normal_target: { params: undefined; result: DriveInspection };
  init_normal_target: { params: undefined; result: InitReport };
  host_profile: { params: undefined; result: HostProfile };
};
