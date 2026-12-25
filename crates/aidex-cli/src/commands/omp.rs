//! Interim agent delegation to Oh My Pi (`aidex chat`, `aidex run`).
//!
//! Kept as-is until the native AiDEX agent replaces it; this is not an AiDEX
//! sandbox or policy boundary.

use crate::exit::{CliError, Exit};
use aidex_drive::{DrivePaths, resolve_root};
use aidexd::bundled_omp::{ExecutableSource, RuntimeError, omp_for_command};
use clap::Args;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    time::{SystemTime, UNIX_EPOCH},
};

const CHAT_TOOLS: &str = "read,grep,glob,write,edit,bash";
/// Settings laid over the user's for `aidex chat`. Oh My Pi has no option that
/// turns MCP off, so this keeps it from starting the servers a project's own
/// files name.
const CHAT_SETTINGS: &str = "mcp:\n  enableProjectConfig: false\n";
/// Conventional exit status of a process interrupted by Ctrl-C.
const INTERRUPTED: i32 = 130;

#[derive(Debug, Default, Args)]
pub struct SessionOptions {
    /// Project directory to open.
    #[arg(long, value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Model selector understood by Oh My Pi.
    #[arg(long, value_name = "MODEL")]
    pub model: Option<String>,
}

/// How to get an Oh My Pi when AiDEX came without one.
pub fn install_hint() -> String {
    [
        "Install it with `bun install -g @oh-my-pi/pi-coding-agent@18.8.7`, or set AIDEX_OMP to where it is.",
        "In the AiDEX source tree, run `bun install` and then `bun run dev:cli`.",
    ]
    .join("\n")
}

/// The Oh My Pi AiDEX uses for the active drive, if there is one: a command
/// works without a drive too.
pub fn find_omp() -> Result<(PathBuf, ExecutableSource), RuntimeError> {
    let drive = resolve_root(None).and_then(DrivePaths::open).ok();
    omp_for_command(drive.as_ref())
}

/// Why Oh My Pi did not start.
pub fn omp_error(e: RuntimeError) -> CliError {
    match e.code.as_str() {
        "integrity_failed" => CliError::new(Exit::Integrity, e.message),
        "runtime_missing" => CliError::new(Exit::Failure, e.message).with_hint(install_hint()),
        _ => CliError::new(Exit::Failure, e.message),
    }
}

/// Map a delegated runtime's status onto the stable exit table.
fn delegated(status: ExitStatus) -> Exit {
    match status.code() {
        Some(0) => Exit::Success,
        Some(INTERRUPTED) | None => Exit::Cancelled,
        Some(_) => Exit::Failure,
    }
}

fn validate_cwd(cwd: &Path) -> Result<(), CliError> {
    let metadata = cwd.metadata().map_err(|error| {
        CliError::new(
            Exit::Usage,
            format!("cannot access `{}`: {error}", cwd.display()),
        )
    })?;
    if !metadata.is_dir() {
        return Err(CliError::new(
            Exit::Usage,
            format!("`{}` is not a directory", cwd.display()),
        ));
    }
    Ok(())
}

const SETTINGS_PREFIX: &str = "aidex-omp-";

/// [`CHAT_SETTINGS`] as a file for `--config`, removed when dropped. A shared
/// lock marks it as in use: a signal can end a chat before it removes its file,
/// and the next chat then removes it.
struct ChatSettings {
    path: PathBuf,
    _lock: fs::File,
}

impl ChatSettings {
    fn create() -> std::io::Result<Self> {
        // Absolute, because `--cwd` moves Oh My Pi elsewhere.
        let folder = std::path::absolute(env::temp_dir())?;
        remove_abandoned_settings(&folder);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut attempt = 0;
        loop {
            let name = format!(
                "{SETTINGS_PREFIX}{}-{nanos}-{attempt}.yml",
                std::process::id()
            );
            let path = folder.join(name);
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            // Written before it is locked: Windows refuses writes to a file
            // with a shared lock. A file system without locks leaves it
            // unmarked, and then no chat removes another's.
            let written = file.write_all(CHAT_SETTINGS.as_bytes());
            let _ = fs2::FileExt::lock_shared(&file);
            // Another chat may have taken the file before it was locked.
            if written.is_ok() && path.exists() {
                return Ok(Self { path, _lock: file });
            }
            let _ = fs::remove_file(&path);
            attempt += 1;
            if attempt == 3 {
                written?;
                return Err(std::io::Error::other("the file keeps disappearing"));
            }
        }
    }
}

impl Drop for ChatSettings {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Remove the settings files of chats that ended without removing them.
fn remove_abandoned_settings(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Only plain files; nothing else is opened.
        if !name.starts_with(SETTINGS_PREFIX)
            || !name.ends_with(".yml")
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        if let Ok(file) = fs::File::open(entry.path())
            && fs2::FileExt::try_lock_exclusive(&file).is_ok()
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// `aidex` / `aidex chat`: Oh My Pi's interactive TUI with approval prompts.
pub fn chat(options: &SessionOptions, prompt: &[String]) -> Result<Exit, CliError> {
    if let Some(cwd) = options.cwd.as_deref() {
        validate_cwd(cwd)?;
    }
    let settings = ChatSettings::create().map_err(|error| {
        CliError::new(
            Exit::Failure,
            format!("cannot write the settings for Oh My Pi: {error}"),
        )
    })?;
    let (omp, _) = find_omp().map_err(omp_error)?;
    let mut command = Command::new(&omp);
    command.arg("--config").arg(&settings.path);
    command.args([
        "--no-session",
        "--no-title",
        "--no-extensions",
        "--no-lsp",
        "--no-skills",
        "--approval-mode",
        "always-ask",
        "--tools",
        CHAT_TOOLS,
    ]);
    if let Some(cwd) = options.cwd.as_deref() {
        command.arg("--cwd").arg(cwd);
    }
    if let Some(model) = options.model.as_deref() {
        command.arg("--model").arg(model);
    }
    if !prompt.is_empty() {
        command.arg("--").arg(prompt.join(" "));
    }
    match command.status() {
        Ok(status) => Ok(delegated(status)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(CliError::new(
            Exit::Failure,
            format!(
                "could not start Oh My Pi: there is no program at `{}`",
                omp.display()
            ),
        )
        .with_hint(install_hint())),
        Err(error) => Err(CliError::new(
            Exit::Failure,
            format!("could not start Oh My Pi: {error}"),
        )),
    }
}

/// The runner in the source tree this development build was compiled from.
#[cfg(debug_assertions)]
fn source_runner() -> Option<PathBuf> {
    Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/cli/src/run.ts"))
}

/// Release builds are copied to other computers and carry no build paths.
#[cfg(not(debug_assertions))]
fn source_runner() -> Option<PathBuf> {
    None
}

/// `aidex run`: headless, read-only Oh My Pi SDK session.
pub fn run(options: &SessionOptions, prompt: &[String]) -> Result<Exit, CliError> {
    if let Some(cwd) = options.cwd.as_deref() {
        validate_cwd(cwd)?;
    }
    let runner = env::var_os("AIDEX_RUNNER")
        .map(PathBuf::from)
        .or_else(source_runner)
        .ok_or_else(|| {
            CliError::new(Exit::Failure, "`aidex run` is not included in this build")
                .with_hint("Set AIDEX_RUNNER to the Oh My Pi runner script, or use `aidex chat`.")
        })?;
    if !runner.is_file() {
        return Err(CliError::new(
            Exit::Failure,
            format!(
                "Oh My Pi SDK runner not found at `{}`; set AIDEX_RUNNER to its path",
                runner.display()
            ),
        ));
    }
    let mut command = match env::var_os("AIDEX_BUN") {
        Some(path) => Command::new(path),
        None => Command::new("bun"),
    };
    command.arg("run").arg(runner).arg("--");
    if let Some(cwd) = options.cwd.as_deref() {
        command.arg("--cwd").arg(cwd);
    }
    if let Some(model) = options.model.as_deref() {
        command.arg("--model").arg(model);
    }
    command.arg("--").arg(prompt.join(" "));
    match command.status() {
        Ok(status) => Ok(delegated(status)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(CliError::new(
            Exit::Failure,
            "Bun is required for the read-only Oh My Pi SDK runner",
        )
        .with_hint("Install Bun and run `bun install` from the repository root.")),
        Err(error) => Err(CliError::new(
            Exit::Failure,
            format!("could not start Oh My Pi SDK runner: {error}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_working_directory_is_a_usage_error() {
        let missing = std::env::temp_dir().join("aidex-cli-missing-cwd-for-test");
        let options = SessionOptions {
            cwd: Some(missing),
            model: None,
        };
        assert_eq!(chat(&options, &[]).unwrap_err().exit, Exit::Usage);
        assert_eq!(run(&options, &["x".into()]).unwrap_err().exit, Exit::Usage);
    }
}
