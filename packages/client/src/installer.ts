// Typed wrappers for the installer's Tauri commands (apps/installer/src-tauri/src/commands.rs).
import { command } from "./bridge";
import type { InstallTarget } from "./dto/installer";
import type { InstallerCommands } from "./methods/installer";

function run<C extends keyof InstallerCommands>(
  name: C,
  ...[args]: InstallerCommands[C]["params"] extends undefined ? [] : [InstallerCommands[C]["params"]]
): Promise<InstallerCommands[C]["result"]> {
  return command<InstallerCommands[C]["result"]>(name, args);
}

/** Mounted volumes with capacity, attachment, and AiDEX manifest state. */
export const listDrives = () => run("list_drives");

/** Whether AiDEX can be installed at `target`, and what is there already. */
export const inspectTarget = (target: InstallTarget) => run("inspect_target", { target });

/** The package that came with Setup, or `null` if there is none. */
export const findPackage = () => run("find_package");

/** Let the user choose a package file; `null` if they close the dialog. */
export const choosePackage = () => run("choose_package");

/** What installing the package at `path` would do, and what is in the way. Writes nothing. */
export const checkInstall = (target: InstallTarget, path: string) =>
  run("check_install", { target, package: path });

/** Check once more, prepare the target, and install in the background. */
export const startInstall = (target: InstallTarget, path: string) =>
  run("start_install", { target, package: path });

/** How far an install is. */
export const installStatus = (id: string) => run("install_status", { id });

/** The install that is running, if there is one: a page that was loaded again goes on with it. */
export const currentInstall = () => run("current_install");

/** Stop an install; `false` if its version is being activated already. */
export const cancelInstall = (id: string) => run("cancel_install", { id });

/** Open the AiDEX that the finished install `id` put on its target. */
export const launchInstalled = (id: string) => run("launch_installed", { id });
