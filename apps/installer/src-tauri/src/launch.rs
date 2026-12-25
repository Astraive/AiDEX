//! Opening AiDEX after it was installed.

use crate::{
    error::SetupError,
    target::{display_path, launcher},
};
use aidex_core::ServiceErrorCode;
use aidex_drive::DrivePaths;
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The names that the log of a start can have. The first one is taken again each time; the
/// others are for a log that cannot be deleted because AiDEX still has it open.
const LOG_FILES: [&str; 4] = [
    "setup-launch.log",
    "setup-launch-2.log",
    "setup-launch-3.log",
    "setup-launch-4.log",
];
/// How long to look whether it stops again right away. The launcher first checks every file,
/// so on a slow drive a later failure is not seen here.
const LOOK: Duration = Duration::from_secs(4);
const MAX_LOG_BYTES: usize = 2000;

/// Start what is installed at `root` and leave it running.
pub fn open(root: &Path) -> Result<(), SetupError> {
    // Windows cannot start a program in a folder that is named in its verbatim form.
    let root = Path::new(&display_path(root)).to_path_buf();
    let program = launcher(&root);
    let failed = |detail: String| {
        SetupError::new(
            ServiceErrorCode::Unavailable,
            "launch_failed",
            format!(
                "AiDEX did not start. You can try to open {} yourself.",
                display_path(&program)
            ),
        )
        .detailed(detail)
    };
    let logs = DrivePaths::open(&root)
        .and_then(|paths| paths.ensure_dir(&paths.logs()))
        .map_err(|error| failed(error.to_string()))?;
    let (log, output) = new_log(&logs).map_err(|error| failed(error.to_string()))?;
    let mut command = Command::new(&program);
    command
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(output));
    detach(&mut command);
    let mut child = command.spawn().map_err(|error| failed(error.to_string()))?;
    let deadline = Instant::now() + LOOK;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(failed(reason(status, &log))),
            // Still running, or it cannot be asked: either way there is nothing to report.
            Err(_) => return Ok(()),
            Ok(None) if Instant::now() >= deadline => {
                // Collect its end if Setup is still open then.
                thread::spawn(move || child.wait());
                return Ok(());
            }
            Ok(None) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// A new file in `logs` for what AiDEX writes while it starts. What has its name already is
/// deleted and never written to, whatever it is.
fn new_log(logs: &Path) -> io::Result<(PathBuf, File)> {
    let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
    for name in LOG_FILES {
        let path = logs.join(name);
        // If that fails, the name is still taken, and the next one is tried.
        let _ = fs::remove_file(&path);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Closing Setup, or the terminal it was started from, must not end AiDEX.
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

fn reason(status: ExitStatus, log: &Path) -> String {
    let text = fs::read(log).unwrap_or_default();
    let end = &text[text.len().saturating_sub(MAX_LOG_BYTES)..];
    let said = String::from_utf8_lossy(end);
    match said.trim() {
        "" => status.to_string(),
        said => format!("{status}: {said}"),
    }
}
