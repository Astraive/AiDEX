//! Spawn `aidexd run --drive <root>` so it outlives its launcher.
//!
//! On Windows, `std::process::Command` always creates children with handle
//! inheritance enabled, so a daemon spawned that way would also inherit every
//! inheritable handle of the launcher, including a caller's stdout pipe
//! (`aidex daemon start --json | jq` would then never see EOF). Clearing the
//! inherit flag needs FFI, which this workspace forbids, so Windows launches go
//! through PowerShell `Start-Process` (ShellExecuteEx, no handle inheritance,
//! hidden window). Unix uses `Command` with a new process group: Unix file
//! descriptors are close-on-exec and stdio is replaced in the child.
//!
//! The daemon starts in the folder of the program that launches it, not in the one its
//! caller happens to be in.

use super::own_folder;
use std::{
    io,
    path::{self, Path, PathBuf},
    process::{Child, Command},
};

pub(super) enum Spawned {
    #[cfg_attr(windows, allow(dead_code))]
    Child(Child),
    #[cfg_attr(not(windows), allow(dead_code))]
    Pid(u32),
}

impl Spawned {
    /// `Some(status)` once the daemon is known to have exited.
    pub(super) fn exited(&mut self) -> Option<String> {
        match self {
            Self::Child(child) => child
                .try_wait()
                .ok()
                .flatten()
                .map(|status| status.to_string()),
            Self::Pid(_) => None,
        }
    }

    /// Best-effort termination of a daemon that never became ready.
    pub(super) fn kill(self) {
        match self {
            Self::Child(mut child) => {
                let _ = child.kill();
                let _ = child.wait();
            }
            Self::Pid(pid) => kill_pid(pid),
        }
    }
}

#[cfg(windows)]
fn kill_pid(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

#[cfg(not(windows))]
fn kill_pid(_pid: u32) {}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `executable` as it is found from any folder. A bare name is looked up on `PATH`.
fn found_from_anywhere(executable: &Path) -> io::Result<PathBuf> {
    match executable.components().count() {
        1 => Ok(executable.to_path_buf()),
        _ => path::absolute(executable),
    }
}

#[cfg(windows)]
pub(super) fn spawn(executable: &Path, root: &Path) -> io::Result<Spawned> {
    let output = command(executable, root)?.output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match stdout.trim().parse::<u32>() {
        Ok(pid) if output.status.success() => Ok(Spawned::Pid(pid)),
        _ => Err(io::Error::other(format!(
            "Start-Process failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
    }
}

#[cfg(windows)]
fn command(executable: &Path, root: &Path) -> io::Result<Command> {
    use std::os::windows::process::CommandExt;
    // `-WorkingDirectory` takes a pattern, so a folder such as `[tools]` is escaped.
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; $folder = [Management.Automation.WildcardPattern]::Escape($env:AIDEX_LAUNCH_FOLDER); $process = Start-Process -FilePath $env:AIDEX_LAUNCH_EXE -ArgumentList $env:AIDEX_LAUNCH_ARGS -WorkingDirectory $folder -WindowStyle Hidden -PassThru; [Console]::Out.Write($process.Id)";
    let folder = own_folder()?;
    let root = path::absolute(root)?;
    let arguments = ["run", "--drive", &root.to_string_lossy()]
        .map(quote_windows_argument)
        .join(" ");
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            SCRIPT,
        ])
        .env("AIDEX_LAUNCH_EXE", found_from_anywhere(executable)?)
        .env("AIDEX_LAUNCH_ARGS", arguments)
        .env("AIDEX_LAUNCH_FOLDER", &folder)
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

#[cfg(not(windows))]
pub(super) fn spawn(executable: &Path, root: &Path) -> io::Result<Spawned> {
    command(executable, root)?.spawn().map(Spawned::Child)
}

#[cfg(not(windows))]
fn command(executable: &Path, root: &Path) -> io::Result<Command> {
    use std::process::Stdio;
    let mut command = Command::new(found_from_anywhere(executable)?);
    command
        .arg("run")
        .arg("--drive")
        .arg(path::absolute(root)?)
        .current_dir(own_folder()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Keep terminal Ctrl-C and job-control signals away from the daemon.
        command.process_group(0);
    }
    Ok(command)
}

/// Quote one argument for the MSVC/`CommandLineToArgvW` command-line rules.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn quote_windows_argument(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return argument.to_owned();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            other => {
                quoted.push_str(&"\\".repeat(backslashes));
                quoted.push(other);
                backslashes = 0;
            }
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daemon_starts_in_the_folder_of_the_program_that_launches_it() {
        let own = std::env::current_exe().unwrap();
        let command = command(&Path::new("tools").join("aidexd"), Path::new("drive")).unwrap();
        assert_eq!(command.get_current_dir(), own.parent());
        let here = std::env::current_dir().unwrap();
        let executable = here.join("tools").join("aidexd");
        #[cfg(windows)]
        {
            let value = |wanted: &str| {
                let mut set = command.get_envs();
                set.find(|(name, _)| *name == wanted).and_then(|one| one.1)
            };
            assert_eq!(value("AIDEX_LAUNCH_EXE"), Some(executable.as_os_str()));
            assert_eq!(value("AIDEX_LAUNCH_FOLDER").map(Path::new), own.parent());
            let arguments = value("AIDEX_LAUNCH_ARGS").unwrap().to_string_lossy();
            let drive = quote_windows_argument(&here.join("drive").to_string_lossy());
            assert!(arguments.ends_with(&drive), "{arguments}");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(command.get_program(), executable);
            assert_eq!(
                command.get_args().last(),
                Some(here.join("drive").as_os_str())
            );
        }
    }

    #[test]
    fn a_bare_name_is_still_looked_up() {
        let name = Path::new("aidexd");
        assert_eq!(found_from_anywhere(name).unwrap(), name);
    }

    #[test]
    fn windows_arguments_survive_command_line_parsing_rules() {
        assert_eq!(quote_windows_argument("run"), "run");
        assert_eq!(quote_windows_argument(r"C:\plain\path"), r"C:\plain\path");
        assert_eq!(
            quote_windows_argument(r"C:\Users\A B\drive"),
            r#""C:\Users\A B\drive""#
        );
        // A trailing backslash must not escape the closing quote.
        assert_eq!(
            quote_windows_argument(r"H:\my drive\"),
            r#""H:\my drive\\""#
        );
        assert_eq!(quote_windows_argument(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_windows_argument(""), r#""""#);
    }
}
