//! The environment of a shell: the user's own, without anything of AiDEX in it.

use std::ffi::{OsStr, OsString};

use aidex_sandbox::is_secret_like;

/// Names the terminal in the environment of everything that is started in it.
pub(crate) const MARK: &str = "AIDEX_TERMINAL";

/// Variables of the desktop session and of the user's SSH agent. Their names look like
/// credentials, but they only say where a service of the user listens.
const KEPT: &[&str] = &[
    "DBUS_SESSION_BUS_ADDRESS",
    "DESKTOP_SESSION",
    "SESSIONNAME",
    "SESSION_MANAGER",
    "SSH_AGENT_PID",
    "SSH_AUTH_SOCK",
    "XAUTHORITY",
    "XDG_SESSION_CLASS",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_ID",
    "XDG_SESSION_PATH",
    "XDG_SESSION_TYPE",
];

/// Variables about the terminal or shell AiDEX itself was started from.
const OF_ANOTHER_TERMINAL: &[&str] = &[
    "_",
    "COLORTERM",
    "COLUMNS",
    "LINES",
    "OLDPWD",
    "PWD",
    "SHLVL",
    "STY",
    "TERM",
    "TERMCAP",
    "TERMINFO",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TMUX",
    "TMUX_PANE",
    "VTE_VERSION",
    "WINDOWID",
    "WT_SESSION",
];

fn is_one_of(names: &[&str], name: &str) -> bool {
    names.iter().any(|known| known.eq_ignore_ascii_case(name))
}

/// Whether a shell may have the variable `name` of the program that opens the terminal.
/// Everything AiDEX names for itself is left out, and so is everything that looks like a
/// credential: AiDEX may have been started with one that is not meant for the terminal.
/// The user's own come back with the files the shell reads when it starts.
fn is_passed_on(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let is_ours = name
        .get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case("AIDEX"));
    !is_ours
        && !is_one_of(OF_ANOTHER_TERMINAL, name)
        && (is_one_of(KEPT, name) || !is_secret_like(name))
}

/// The environment of the terminal `id`, from the one of the program that opens it.
pub(crate) fn build(
    parent: impl IntoIterator<Item = (OsString, OsString)>,
    id: &str,
) -> Vec<(OsString, OsString)> {
    let mut environment: Vec<_> = parent
        .into_iter()
        .filter(|(name, _)| is_passed_on(name))
        .collect();
    // Without a locale a shell takes every character outside ASCII for several.
    if cfg!(unix)
        && !["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .any(|locale| environment.iter().any(|(name, _)| name == *locale))
    {
        let utf8 = if cfg!(target_os = "macos") {
            "UTF-8"
        } else {
            "C.UTF-8"
        };
        environment.push(("LC_CTYPE".into(), utf8.into()));
    }
    let set = [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "AiDEX"),
        ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
        (MARK, id),
    ];
    environment.extend(set.map(|(name, value)| (name.into(), value.into())));
    environment
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(parent: &[(&str, &str)]) -> Vec<(String, String)> {
        let parent = parent
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        build(parent, "term_1")
            .into_iter()
            .map(|(name, value)| (name.into_string().unwrap(), value.into_string().unwrap()))
            .collect()
    }

    fn value<'a>(environment: &'a [(String, String)], name: &str) -> Option<&'a str> {
        let mut found = environment.iter().filter(|(known, _)| known == name);
        let value = found.next().map(|(_, value)| value.as_str());
        assert!(found.next().is_none(), "{name} is there twice");
        value
    }

    #[test]
    fn nothing_of_aidex_and_no_credential_is_passed_on() {
        let environment = built(&[
            ("AIDEX_DRIVE_ROOT", "/media/drive"),
            ("aidex_token", "s3cret"),
            ("AIDEX_TERMINAL", "term_0"),
            ("OPENAI_API_KEY", "s3cret"),
            ("GITHUB_TOKEN", "s3cret"),
            ("DB_PASSWORD", "s3cret"),
            ("AWS_PROFILE", "s3cret"),
            ("PATH", "/usr/bin"),
            ("LANG", "de_DE.UTF-8"),
        ]);
        assert!(environment.iter().all(|(_, value)| value != "s3cret"));
        assert_eq!(value(&environment, "AIDEX_DRIVE_ROOT"), None);
        assert_eq!(value(&environment, MARK), Some("term_1"));
        assert_eq!(value(&environment, "PATH"), Some("/usr/bin"));
        assert_eq!(value(&environment, "LANG"), Some("de_DE.UTF-8"));
        assert_eq!(value(&environment, "LC_CTYPE"), None);
    }

    #[test]
    fn the_desktop_session_stays_and_another_terminal_does_not() {
        let environment = built(&[
            ("SSH_AUTH_SOCK", "/run/user/1000/agent"),
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
            ("XAUTHORITY", "/run/user/1000/xauth"),
            ("TERM", "dumb"),
            ("COLUMNS", "40"),
            ("TMUX", "/tmp/tmux-1000/default,1,0"),
        ]);
        for kept in ["SSH_AUTH_SOCK", "DBUS_SESSION_BUS_ADDRESS", "XAUTHORITY"] {
            assert!(value(&environment, kept).is_some(), "{kept}");
        }
        assert_eq!(value(&environment, "TERM"), Some("xterm-256color"));
        assert_eq!(value(&environment, "COLUMNS"), None);
        assert_eq!(value(&environment, "TMUX"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_without_a_locale_still_reads_utf_8() {
        let environment = built(&[("HOME", "/home/user")]);
        let locale = value(&environment, "LC_CTYPE").unwrap();
        assert!(locale.ends_with("UTF-8"));
    }
}
