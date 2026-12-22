//! Interim agent delegation to Oh My Pi (`aidex chat`, `aidex run`).
//!
//! Kept as-is until the native AiDEX agent replaces it; this is not an AiDEX
//! sandbox or policy boundary.

use crate::exit::{CliError, Exit};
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

pub fn install_hint() -> String {
    [
        "Oh My Pi is not available on PATH.",
        "From the repository root, run `bun install`, then use `bun run dev:cli`.",
        "For a global installation, run `bun install -g @oh-my-pi/pi-coding-agent@18.8.7`.",
        "Set AIDEX_OMP to the executable path to use a non-default installation.",
    ]
    .join("\n")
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

/// [`CHAT_SETTINGS`] as a file for `--config`, removed when dropped.
struct ChatSettings(PathBuf);

impl ChatSettings {
    fn create() -> std::io::Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("aidex-omp-{}-{nanos}.yml", std::process::id());
        // Absolute, because `--cwd` moves Oh My Pi elsewhere.
        let path = std::path::absolute(env::temp_dir().join(name))?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let settings = Self(path);
        file.write_all(CHAT_SETTINGS.as_bytes())?;
        Ok(settings)
    }
}

impl Drop for ChatSettings {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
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
    let mut command = omp_command();
    command.arg("--config").arg(&settings.0);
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
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(CliError::new(Exit::Failure, "could not start Oh My Pi").with_hint(install_hint()))
        }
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

pub fn omp_version() -> Result<String, String> {
    let output = omp_command()
        .arg("--version")
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return Ok(if version.is_empty() {
            "version unavailable".to_owned()
        } else {
            version
        });
    }
    let error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if error.is_empty() {
        format!("exited with status {:?}", output.status)
    } else {
        error
    })
}

fn omp_command() -> Command {
    match env::var_os("AIDEX_OMP") {
        Some(path) => Command::new(path),
        None => Command::new("omp"),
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
