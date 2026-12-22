//! How AiDEX starts OMP. A project's extensions need trust before they run,
//! and AiDEX cannot record that trust yet, so OMP starts without anything a
//! project ships for it: extensions, hooks, commands, custom tools, plugins,
//! MCP servers, language servers, debuggers and settings. Subagents wait for
//! that trust too. What a project says in text still loads: its instruction
//! files and the skills in `.agents` and `.github`. Measured against OMP
//! 18.8.7. This decides what OMP loads and is no confinement: the commands and
//! code cells the agent runs keep full access and start in the project.
use crate::{protocol::uuid, state::error};
use aidex_native_sessions::RuntimeError;
use serde_json::json;
use std::path::{Path, PathBuf};
/// Where OMP finds settings, tools and servers in a project: its own folder
/// and the ones it reads for other coding tools. OMP uses the same names for
/// model providers, so its `cursor` provider is off too.
const PROJECT_SOURCES: [&str; 6] = ["native", "claude", "codex", "gemini", "opencode", "cursor"];
pub(crate) struct Launch {
    /// An empty folder, so OMP itself does not start among the project's
    /// files. It then moves to the workspace, where the agent's work runs.
    pub cwd: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}
/// Prepare a launch in `workspace` with its files in the launch's private
/// `profile` folder.
pub(crate) fn launch(
    profile: &Path,
    home: &Path,
    workspace: &Path,
) -> Result<Launch, RuntimeError> {
    let unavailable = |_| error("state_unavailable", "Runtime home unavailable");
    let cwd = profile.join("start");
    std::fs::create_dir_all(&cwd).map_err(unavailable)?;
    // OMP reads this as YAML, which JSON is, and it outranks every other
    // settings file.
    let settings = profile.join("aidex-settings.yml");
    std::fs::write(
        &settings,
        json!({
            "disabledProviders": PROJECT_SOURCES,
            "mcp": {"enableProjectConfig": false},
            "debug": {"enabled": false},
            // A depth of 0 means no subagents.
            "task": {"maxRecursionDepth": 0},
            // Every command stays in the foreground. OMP reports nothing
            // while one runs in the background, so AiDEX could not tell it
            // from one that hangs, and a turn ends the whole process anyway.
            "async": {"enabled": false},
            "bash": {"autoBackground": {"enabled": false}},
            "launch": {"enabled": false},
        })
        .to_string(),
    )
    .map_err(unavailable)?;
    Ok(Launch {
        cwd,
        args: vec![
            "--session-dir".into(),
            argument(&home.join("sessions")),
            "--no-extensions".into(),
            "--no-lsp".into(),
            "--config".into(),
            argument(&settings),
            "--cwd".into(),
            argument(workspace),
        ],
        // The name of OMP's folder in a project and in the home. No project
        // can know this one, and the home is this launch's own.
        env: vec![("PI_CONFIG_DIR".into(), format!(".omp-{}", uuid()))],
    })
}
/// A path without the Windows verbatim prefix, which the drive's own root
/// carries and many programs do not take.
fn argument(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(local) if local.as_bytes().get(1) == Some(&b':') => local.into(),
        _ => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_verbatim_drive_path_becomes_an_ordinary_one() {
        for (path, expected) in [
            (r"\\?\E:\AiDEX", r"E:\AiDEX"),
            (r"\\?\UNC\server\share", r"\\?\UNC\server\share"),
            (r"C:\work", r"C:\work"),
            ("/home/me/work", "/home/me/work"),
        ] {
            assert_eq!(argument(Path::new(path)), expected);
        }
    }
}
