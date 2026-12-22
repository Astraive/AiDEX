// Typed wrappers for the desktop app's Tauri commands (apps/desktop/src-tauri/src/commands/mod.rs).
// Daemon methods go through `call`/`subscribe` in `./rpc`.
import { command } from "./bridge";
import type { BackendCapabilities } from "./dto/sandbox";
import type { AidexStatus, DriveReport } from "./dto/status";
import type { DesktopCommands } from "./methods/desktop";

type Result<C extends keyof DesktopCommands> = DesktopCommands[C]["result"];

/** `aidex_status`: the session drive and whether its daemon answers. */
export function aidexStatus(): Promise<AidexStatus> {
  return command<Result<"aidex_status">>("aidex_status");
}

/** `drive_status`: manifest health and volume facts for the session drive. */
export function driveStatus(): Promise<DriveReport> {
  return command<Result<"drive_status">>("drive_status");
}

/** `sandbox_capabilities`: what the OS sandbox can enforce on this host. */
export function sandboxCapabilities(): Promise<BackendCapabilities> {
  return command<Result<"sandbox_capabilities">>("sandbox_capabilities");
}

/** `daemon_start`: launch `aidexd` for the session drive (the app stops it on exit only if it started it). */
export function startDaemon(): Promise<AidexStatus> {
  return command<Result<"daemon_start">>("daemon_start");
}

/** `daemon_stop`: stop the daemon serving the session drive. */
export function stopDaemon(): Promise<AidexStatus> {
  return command<Result<"daemon_stop">>("daemon_stop");
}

/** `select_drive`: use `path` as this session's drive. Kept in memory only; nothing is written to the host. */
export function selectDrive(path: string): Promise<AidexStatus> {
  return command<Result<"select_drive">>("select_drive", { path });
}

/** `set_ui_scale`: zoom the whole window to `percent` (75-125). Nothing is saved on the host. */
export async function setUiScale(percent: number): Promise<void> {
  await command<Result<"set_ui_scale">>("set_ui_scale", { percent });
}
