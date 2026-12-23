// Typed wrappers for the installer's Tauri commands (apps/installer/src-tauri/src/commands.rs).
import { command } from "./bridge";
import type { VolumeInfo } from "./dto/drive";
import type { DriveInspection, InitReport } from "./dto/installer";
import type { InstallerCommands } from "./methods/installer";

type Result<C extends keyof InstallerCommands> = InstallerCommands[C]["result"];

/** `list_drives`: mounted volumes with capacity, attachment, and AiDEX manifest state. */
export function listDrives(): Promise<VolumeInfo[]> {
  return command<Result<"list_drives">>("list_drives");
}

/** `inspect_drive`: whether `root` can be initialized and what AiDEX state it already holds. Read only. */
export function inspectDrive(root: string): Promise<DriveInspection> {
  return command<Result<"inspect_drive">>("inspect_drive", { root });
}

/** `init_drive`: create the AiDEX layout and manifest on removable `root` (never formats or deletes). */
export function initDrive(root: string): Promise<InitReport> {
  return command<Result<"init_drive">>("init_drive", { root });
}

/** `inspect_normal_target`: inspect the standard per-user AiDEX target without writing. */
export function inspectNormalTarget(): Promise<DriveInspection> {
  return command<Result<"inspect_normal_target">>("inspect_normal_target");
}

/** `init_normal_target`: create the AiDEX layout under the current user's local data directory. */
export function initNormalTarget(): Promise<InitReport> {
  return command<Result<"init_normal_target">>("init_normal_target");
}
