import type { VolumeInfo } from "../dto/drive";
import type { HostProfile } from "../dto/host";
import type {
  InstallJob,
  InstallPlan,
  InstallTarget,
  PackageReport,
  TargetInspection,
} from "../dto/installer";

/**
 * The installer's Tauri commands (apps/installer/src-tauri/src/commands.rs) with their arguments and
 * results. These run in the installer itself, not in the daemon, so they are not part of `RpcMethods`.
 */
export type InstallerCommands = {
  list_drives: { params: undefined; result: VolumeInfo[] };
  inspect_target: { params: { target: InstallTarget }; result: TargetInspection };
  find_package: { params: undefined; result: PackageReport | null };
  choose_package: { params: undefined; result: PackageReport | null };
  check_install: { params: { target: InstallTarget; package: string }; result: InstallPlan };
  start_install: { params: { target: InstallTarget; package: string }; result: InstallJob };
  install_status: { params: { id: string }; result: InstallJob };
  current_install: { params: undefined; result: InstallJob | null };
  cancel_install: { params: { id: string }; result: boolean };
  launch_installed: { params: { id: string }; result: null };
  host_profile: { params: undefined; result: HostProfile };
};
