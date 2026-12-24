//! Opening AiDEX after it was installed.

use crate::{
    error::SetupError,
    target::{display_path, launcher},
};
use aidex_core::ServiceErrorCode;
use aidex_drive::DrivePaths;
use std::{
    fs::File,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

/// What AiDEX writes while it starts, in the target's `logs/`.
const LOG_FILE: &str = "setup-launch.log";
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
    let log = DrivePaths::open(&root)
        .and_then(|paths| paths.ensure_dir(&paths.logs()))
        .map(|logs| logs.join(LOG_FILE))
        .map_err(|error| failed(error.to_string()))?;
    let output = File::create(&log).map_err(|error| failed(error.to_string()))?;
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
    let text = std::fs::read(log).unwrap_or_default();
    let end = &text[text.len().saturating_sub(MAX_LOG_BYTES)..];
    let said = String::from_utf8_lossy(end);
    match said.trim() {
        "" => status.to_string(),
        said => format!("{status}: {said}"),
    }
}
