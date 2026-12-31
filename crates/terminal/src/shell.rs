//! Which shell a terminal starts.

use std::{ffi::OsString, path::Path};

use portable_pty::CommandBuilder;

/// The user's shell in `folder` with exactly `environment`, and the name to show for it.
pub(crate) fn command(
    environment: Vec<(OsString, OsString)>,
    folder: &Path,
) -> (CommandBuilder, String) {
    let mut command = default_shell(&environment);
    command.env_clear();
    for (name, value) in environment {
        command.env(name, value);
    }
    command.cwd(folder);
    let program = match command.get_argv().first() {
        Some(program) => program.to_string_lossy().into_owned(),
        None => command.get_shell(),
    };
    (command, name(&program))
}

/// The login shell: `SHELL`, or else the one the system has for the user.
#[cfg(unix)]
fn default_shell(_environment: &[(OsString, OsString)]) -> CommandBuilder {
    CommandBuilder::new_default_prog()
}

/// PowerShell where it is installed, then the Windows PowerShell every Windows has, then
/// `ComSpec`.
#[cfg(windows)]
fn default_shell(environment: &[(OsString, OsString)]) -> CommandBuilder {
    let value = |wanted: &str| {
        let mut named = environment.iter();
        named
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value)
    };
    let installed = value("PATH")
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|folder| folder.join("pwsh.exe"));
    let built_in = value("SystemRoot")
        .map(|root| Path::new(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    let found = installed
        .chain(built_in)
        .find(|program| program.is_absolute() && program.is_file());
    match found {
        Some(program) => {
            let mut command = CommandBuilder::new(program);
            command.arg("-NoLogo");
            command
        }
        None => CommandBuilder::new_default_prog(),
    }
}

/// `/usr/bin/zsh` is `zsh`, and `C:\Windows\System32\cmd.exe` is `cmd`.
fn name(program: &str) -> String {
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let file = program.rsplit(separators).next().unwrap_or(program);
    match file
        .len()
        .checked_sub(4)
        .and_then(|at| file.split_at_checked(at))
    {
        Some((stem, end)) if cfg!(windows) && end.eq_ignore_ascii_case(".exe") => stem.to_owned(),
        _ => file.to_owned(),
    }
}
