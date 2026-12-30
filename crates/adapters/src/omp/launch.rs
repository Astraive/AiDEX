//! How AiDEX starts OMP: in a home of its own on the drive, with an
//! environment made from a list and never the daemon's, and with nothing a
//! project ships for it until a person trusts that. A project's extensions,
//! hooks, commands, custom tools, MCP servers and settings stay off until
//! then, and so do subagents; its plugins, language servers and debuggers stay
//! off in any case. What a project says in text still loads: its instruction
//! files and the skills in `.agents` and `.github`, and with them the model it
//! names for a role in `.omp/config.yml`. Measured against OMP 18.8.7. This
//! decides what OMP loads and is no confinement: the commands and code cells
//! the agent runs keep full access and start in the project.
use super::credentials::proxy_secrets;
use super::home::{Home, Opening, Session};
use crate::state::error;
use aidex_native_sessions::{PermissionMode, RuntimeError};
use serde_json::json;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;
/// Where OMP finds settings, tools and servers in a project: its own folder
/// and the ones it reads for other coding tools. OMP uses the same names for
/// model providers, so its `cursor` provider is off too.
const PROJECT_SOURCES: [&str; 6] = ["native", "claude", "codex", "gemini", "opencode", "cursor"];
/// Those a trusted project has not either: `trust.rs` lists nothing of them.
const OTHER_SOURCES: [&str; 6] = [
    "codex", "gemini", "opencode", "cursor", "vscode", "windsurf",
];
/// The variables of the host with the address of a proxy.
const PROXIES: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
];
/// The other variables of the host OMP gets besides the sandbox's own list: how
/// to reach the network, and on Windows where Git installed the shell OMP uses.
const HOST_VARIABLES: [&str; 10] = [
    "NO_PROXY",
    "no_proxy",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "TERM",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "ProgramData",
];
pub(crate) struct Launch {
    /// An empty folder, where OMP settles its own settings before it sees a
    /// project. It then moves to the workspace, where the agent's work runs.
    pub cwd: PathBuf,
    /// OMP's home on the drive.
    pub home: PathBuf,
    /// The conversation that takes it to the workspace.
    pub session: Session,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub host_variables: Vec<&'static str>,
    /// What those variables have in them that no file may keep.
    pub secrets: Vec<Zeroizing<String>>,
}
/// Prepare a launch in `workspace` with the files of the process itself in
/// `temporary`, the launch's private folder on the host. Only in a `trusted`
/// workspace does OMP load what the project brings. Under every `permission`
/// but full access it asks before it runs a tool that can change something. The
/// agent can ask questions only when the process is `live`: when a person
/// follows it, who can answer.
pub(crate) fn launch(
    home: Home,
    temporary: &Path,
    workspace: &Path,
    trusted: bool,
    permission: PermissionMode,
    live: bool,
    opening: &Opening,
) -> Result<Launch, RuntimeError> {
    let unavailable = |_| error("state_unavailable", "Runtime home unavailable");
    home.prepare()?;
    let settings_folder = home.settings_folder()?;
    if let Some(place) = stand_in(workspace, &settings_folder) {
        return Err(error(
            "launch_failed",
            &format!(
                "OMP would take {} for its own settings. Remove it and try again.",
                argument(&place)
            ),
        ));
    }
    let cwd = temporary.join("start");
    std::fs::create_dir_all(&cwd).map_err(unavailable)?;
    // OMP reads this as YAML, which JSON is, and it outranks every other
    // settings file.
    let settings = temporary.join("aidex-settings.yml");
    let mut overlay = json!({
        "disabledProviders": if trusted { OTHER_SOURCES } else { PROJECT_SOURCES },
        "mcp": {"enableProjectConfig": trusted},
        "debug": {"enabled": false},
        // Every command stays in the foreground. OMP reports nothing
        // while one runs in the background, so AiDEX could not tell it
        // from one that hangs, and a turn ends the whole process anyway.
        "async": {"enabled": false},
        "bash": {"autoBackground": {"enabled": false}},
        // Nothing that outlives this process or serves another one.
        "launch": {"enabled": false},
        "lsp": {"shared": false},
        // AiDEX sets OMP up and decides what is installed.
        "startup": {"setupWizard": false},
        // AiDEX shows the question. OMP would call the terminal it has not.
        "ask": {"notify": "off"},
        "marketplace": {"autoUpdate": "off"},
    });
    if !trusted {
        // A depth of 0 means no subagents.
        overlay["task"] = json!({"maxRecursionDepth": 0});
    }
    if !script_cells(workspace, trusted) {
        overlay["eval"] = json!({"js": false});
    }
    let asks = permission != PermissionMode::FullAccess;
    if asks {
        // Rules in OMP's own settings, which a trusted project can bring too,
        // would answer in the person's place.
        overlay["tools"] = json!({"approval": null});
        overlay["bash"]["patterns"] = json!([]);
    }
    std::fs::write(&settings, overlay.to_string()).map_err(unavailable)?;
    let session = Session::open(
        home.clone(),
        &settings_folder,
        temporary,
        &argument(workspace),
        opening,
    )?;
    let mut args = vec![
        "--cwd".into(),
        argument(&cwd),
        "--session-dir".into(),
        argument(&session.folder),
        "--resume".into(),
        argument(&session.file),
        "--no-lsp".into(),
        "--config".into(),
        argument(&settings),
        "--approval-mode".into(),
        if asks { "always-ask" } else { "yolo" }.into(),
    ];
    if live {
        // The same protocol. The last mode counts.
        args.extend(["--mode".into(), "rpc-ui".into()]);
    }
    if !trusted {
        args.push("--no-extensions".into());
    }
    Ok(Launch {
        args,
        env: environment(&home, &settings_folder, temporary),
        host_variables: [PROXIES.as_slice(), &HOST_VARIABLES].concat(),
        secrets: PROXIES
            .iter()
            .filter_map(|name| std::env::var(name).ok().map(Zeroizing::new))
            .flat_map(|proxy| proxy_secrets(&proxy))
            .collect(),
        home: home.path(),
        cwd,
        session,
    })
}
/// Whether the agent has JavaScript cells. They run in Bun with the settings
/// the project has for it, which are the project's own as long as nobody
/// trusts the workspace.
pub(crate) fn script_cells(workspace: &Path, trusted: bool) -> bool {
    trusted || std::fs::symlink_metadata(workspace.join("bunfig.toml")).is_err()
}
/// The variables that keep OMP's lasting files on the drive and the others in
/// `temporary`. The sandbox sets the home and the folder for temporary files.
/// Every other variable that moves a part of OMP's files is left unset.
fn environment(home: &Home, settings_folder: &str, temporary: &Path) -> Vec<(String, String)> {
    let natives = if programs_run_in(&home.natives()) {
        home.natives()
    } else {
        temporary.join("natives")
    };
    let mut variables = vec![
        ("PI_CONFIG_DIR", settings_folder.to_owned()),
        ("PI_NATIVES_DIR", argument(&natives)),
        ("PI_AUTO_QA", "0".into()),
        ("OMP_SKIP_SETUP", "1".into()),
        // OMP uses it because it has an `omp` folder in it.
        ("XDG_STATE_HOME", argument(&temporary.join("state"))),
        ("XDG_CONFIG_HOME", argument(&home.path().join(".config"))),
        // Bun, which runs OMP's npm package, keeps no cache beside it.
        ("BUN_RUNTIME_TRANSPILER_CACHE_PATH", "0".into()),
    ];
    if cfg!(windows)
        && let home = argument(&home.path())
        && let Some((drive, path)) = home.split_at_checked(2)
        && drive.ends_with(':')
    {
        variables.push(("HOMEDRIVE", drive.into()));
        variables.push(("HOMEPATH", path.into()));
    }
    variables
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}
/// Whether the system runs programs and loads libraries from `folder`. Linux
/// can mount a drive so that it does not.
fn programs_run_in(folder: &Path) -> bool {
    if !cfg!(target_os = "linux") {
        return true;
    }
    std::fs::read_to_string("/proc/self/mountinfo")
        .ok()
        .and_then(|mounts| mount_options(&mounts, folder))
        .is_none_or(|options| !options.split(',').any(|option| option == "noexec"))
}
/// The options of the mount `folder` is on, from the system's list: the fifth
/// field is where it is mounted, with spaces and the like as `\040`, and the
/// sixth holds the options. A later mount covers an earlier one.
fn mount_options(mounts: &str, folder: &Path) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    for line in mounts.lines() {
        let mut fields = line.split(' ').skip(4);
        let (Some(place), Some(options)) = (fields.next(), fields.next()) else {
            continue;
        };
        let place = ["\\040", "\\011", "\\012", "\\134"]
            .iter()
            .zip([" ", "\t", "\n", "\\"])
            .fold(place.to_owned(), |place, (code, text)| {
                place.replace(code, text)
            });
        let length = Path::new(&place).components().count();
        if folder.starts_with(&place) && best.is_none_or(|(longest, _)| length >= longest) {
            best = Some((length, options));
        }
    }
    best.map(|(_, options)| options.to_owned())
}
/// A folder with the name of OMP's own settings folder in `workspace` or above
/// it. OMP would load plugins from there. The name is random, so only
/// something that read it from the home can have made one.
fn stand_in(workspace: &Path, settings_folder: &str) -> Option<PathBuf> {
    workspace
        .ancestors()
        .map(|folder| folder.join(settings_folder))
        .find(|place| std::fs::symlink_metadata(place).is_ok())
}
/// A path without the Windows verbatim prefix, which the drive's own root
/// carries and many programs do not take.
pub(super) fn argument(path: &Path) -> String {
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
    #[test]
    fn the_nearest_mount_decides_whether_programs_run() {
        let mounts = "\
22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw
40 22 8:17 / /media/me/My\\040Drive rw,nosuid,nodev,noexec shared:2 - exfat /dev/sdb1 rw
41 22 8:18 / /media/me/tools rw,nosuid shared:3 - ext4 /dev/sdb2 rw
";
        for (folder, expected) in [
            ("/home/me", "rw,relatime"),
            ("/media/me/My Drive/AiDEX", "rw,nosuid,nodev,noexec"),
            ("/media/me/My Drive2", "rw,relatime"),
            ("/media/me/tools", "rw,nosuid"),
        ] {
            let options = mount_options(mounts, Path::new(folder));
            assert_eq!(options.as_deref(), Some(expected), "{folder}");
        }
        assert!(programs_run_in(Path::new("/proc/self")) || cfg!(target_os = "linux"));
    }
    #[test]
    fn a_folder_that_poses_as_the_settings_folder_is_found() {
        let project = tempfile::tempdir().unwrap();
        let workspace = project.path().join("a/b");
        std::fs::create_dir_all(&workspace).unwrap();
        let name = ".omp-0123456789abcdef";
        assert_eq!(stand_in(&workspace, name), None);
        let place = project.path().join(name);
        std::fs::create_dir(&place).unwrap();
        assert_eq!(stand_in(&workspace, name), Some(place));
    }
}
