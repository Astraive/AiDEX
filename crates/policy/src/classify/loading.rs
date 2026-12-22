//! What decides which code a familiar program name runs: the directory it is named
//! from, and environment variables that redirect lookup, loading, or helper commands.

use super::{
    lexer::Dialect,
    programs::{Ctx, assignment_name},
    shell::ShellRisk,
};

/// Directories whose programs are the ones the classifier's tables describe.
const SYSTEM_BIN: [&str; 11] = [
    "/bin",
    "/sbin",
    "/usr/bin",
    "/usr/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/opt/local/bin",
    "/opt/local/sbin",
    "/run/current-system/sw/bin",
];

/// Windows counterparts, lowercased with `/` separators.
const WINDOWS_BIN: [&str; 4] = [
    "c:/windows",
    "c:/windows/system32",
    "c:/windows/syswow64",
    "c:/windows/system32/windowspowershell/v1.0",
];

/// Raise the risk of a program named by path: anything outside the system directories,
/// such as `./cat`, is not the program its name suggests.
pub(super) fn program_path(word: &str, ctx: &mut Ctx<'_>) {
    if !word.contains(['/', '\\']) {
        return;
    }
    let system = match ctx.dialect {
        Dialect::Posix => word
            .rsplit_once('/')
            .is_some_and(|(directory, _)| SYSTEM_BIN.contains(&directory)),
        Dialect::Cmd | Dialect::PowerShell => word
            .replace('\\', "/")
            .to_ascii_lowercase()
            .rsplit_once('/')
            .is_some_and(|(directory, _)| WINDOWS_BIN.contains(&directory)),
    };
    if !system {
        ctx.raise(
            ShellRisk::Medium,
            "runs a program from outside the system directories",
        );
    }
}

/// Raise the risk of `NAME=value` words that change which code runs.
pub(super) fn assignments<'a>(words: impl IntoIterator<Item = &'a String>, ctx: &mut Ctx<'_>) {
    for word in words {
        let Some(name) = assignment_name(word) else {
            continue;
        };
        // `NAME+=value` appends to a value this line does not show.
        let value = word[name.len()..].strip_prefix('=');
        if !(PAGERS.contains(&name) && value.is_some_and(plain_pager)) {
            variable(name, ctx);
        }
    }
}

/// Variables that name a pager.
const PAGERS: [&str; 3] = ["PAGER", "GIT_PAGER", "MANPAGER"];

/// Whether a pager setting names a pager from the system directories and nothing else.
pub(super) fn plain_pager(value: &str) -> bool {
    matches!(value, "cat" | "less" | "more")
}

/// Raise the risk of setting the environment variable `name`.
pub(super) fn variable(name: &str, ctx: &mut Ctx<'_>) {
    // Only Windows ignores the case of variable names.
    let upper;
    let name = if ctx.dialect == Dialect::Posix {
        name
    } else {
        upper = name.to_ascii_uppercase();
        &upper
    };
    const COMMANDS: [&str; 15] = [
        "PATH",
        "PATHEXT",
        "COMSPEC",
        "PAGER",
        "MANPAGER",
        "LESSOPEN",
        "LESSCLOSE",
        "EDITOR",
        "VISUAL",
        "BROWSER",
        "BASH_ENV",
        "ENV",
        "SHELL",
        "PROMPT_COMMAND",
        "RIPGREP_CONFIG_PATH",
    ];
    const LOADERS: [&str; 4] = ["LD_", "DYLD_", "GIT_", "ACK"];
    // Read only by language runtimes and package managers, which matter to the
    // otherwise read-only `npm ls` or `pip list`.
    const RUNTIMES: [&str; 15] = [
        "NODE_",
        "NPM_CONFIG_",
        "npm_config_",
        "PYTHON",
        "PIP_",
        "PERL5",
        "RUBY",
        "GEM_",
        "BUNDLE_",
        "CARGO",
        "RUST",
        "GOFLAGS",
        "GOTOOLCHAIN",
        "JAVA_",
        "HOMEBREW_",
    ];
    if COMMANDS.contains(&name) || LOADERS.iter().any(|prefix| name.starts_with(prefix)) {
        ctx.raise(
            ShellRisk::High,
            "sets an environment variable that chooses which code runs",
        );
    } else if RUNTIMES.iter().any(|prefix| name.starts_with(prefix))
        || matches!(name, "HOME" | "XDG_CONFIG_HOME" | "USERPROFILE")
    {
        ctx.raise(
            ShellRisk::Medium,
            "sets an environment variable that configures a language runtime or tool",
        );
    }
}
