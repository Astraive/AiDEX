# Setup steps

Four steps, in order. `App.tsx` owns the choices and gives each step what it shows; steps compose only `@aidex/ui`. The work happens in Setup's own process: the commands in `src-tauri/src/commands.rs`, wrapped by `@aidex/client/installer`.

1. `location/TargetStep` (Location): Portable, on a removable drive, or Standard, in the folder of the current user. Portable is chosen first (`DEFAULT_INSTALL_MODE` in `../lib/target.ts`). Drives come from `list_drives`; the system drive and internal disks cannot be chosen, and Setup never chooses a drive on its own. `inspect_target` then says what is there already.
2. `package/PackageStep` (Package): the package next to Setup (`find_package`), or a file from the system's dialog (`choose_package`). It shows the version, the signer, what it includes, and the size, all read from the signed `bundle.json`.
3. `review/ReviewStep` (Review): `check_install` checks the location, the signature, the version, and the free space, and writes nothing but a probe file that it deletes. What an interrupted install left counts as free, because the next one deletes it first. Install is off while there is a problem.
4. `install/InstallStep` (Install): `start_install` checks again, creates the AiDEX folders, and starts an install job (`crates/updater/README.md`, Install jobs). Setup follows it with `install_status` and can stop it with `cancel_install`. A window that is loaded again goes on with the job (`current_install`). Closing the window cancels it and waits until the location is in order.

Setup never formats a drive and never deletes files that are not its own. Models, agents, and accounts are set up in AiDEX itself.

## How it can end

| What happened | What Setup shows |
| --- | --- |
| Installed, upgraded, or repaired | "AiDEX x is installed", "was upgraded to x", or "x was repaired", what starts it, the version that stays as the way back, and Open AiDEX (`launch_installed`) if the package has the desktop app |
| The same version is there and intact | "AiDEX x is complete". Its files are only read, so a full drive is no obstacle |
| The same version is there, and there is no room for another copy | "Setup can check AiDEX here, but there is not enough free space to replace damaged files." on Review. If it is damaged, "The installation did not finish" with what a repair needs, and "AiDEX x is installed …, but it is damaged" |
| Another build of the same version is there | "This package is another build of the version that is installed." on Review, and "Nothing had to be installed" if that one is intact, with Choose another package. A damaged one is repaired |
| The package is not signed, damaged, for another computer, or signed by a key that Setup does not trust | The reason on Package; Continue stays there |
| No key is built in, so no package can be trusted | "This build of AiDEX has no release key, so it cannot install anything." on Package |
| The location cannot be written | "AiDEX cannot write to this drive." on Review; Install is off, and nothing was written |
| Not enough free space for a new version | "The drive does not have enough free space.", with what it needs and what is free, on Review; Install is off |
| A newer version is there | Both versions on Review; Install is off |
| A problem that comes up while installing, such as a drive that is unplugged or fills up | "The installation did not finish", the reason with technical details, what is installed now, Try again, and Back to review |
| The location cannot be read after that | "Setup cannot look at the drive now." instead of what is installed, and Check again |
| Cancelled | "The installation was cancelled", what is installed now, and Install again. The copy that was started is deleted |
| Cancelled while the new version is activated | Cancel is off; the install finishes |
| Setup, the computer, or the drive was lost in the middle | The next time the location is chosen: "An earlier installation … did not finish", with the version that still works. Installing again puts it in order |
| AiDEX did not start | The reason and the file to open yourself; Open AiDEX can be pressed again. What AiDEX wrote is in a new `logs/setup-launch.log` |
