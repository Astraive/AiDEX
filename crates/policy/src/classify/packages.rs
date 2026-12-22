//! Package-manager classification: installs imply `package.install`.

use super::{
    options::{Spec, leading},
    programs::{Ctx, classify_words, has_flag},
    shell::ShellRisk,
};
use crate::Action;

/// Options `program` accepts before its subcommand: those without a value, and those
/// whose value is the next word.
fn global_options(program: &str) -> (&'static [&'static str], Spec) {
    match program {
        "npm" | "cnpm" => (
            &[
                "g",
                "global",
                "json",
                "s",
                "silent",
                "q",
                "quiet",
                "d",
                "verbose",
                "l",
                "long",
                "p",
                "parseable",
                "y",
                "yes",
                "no-color",
                "offline",
                "no-audit",
                "no-fund",
                "no-progress",
            ],
            Spec::new(
                "C:w:",
                &["prefix", "loglevel", "registry", "workspace", "cache"],
            ),
        ),
        "pnpm" => (
            &[
                "r",
                "recursive",
                "g",
                "global",
                "s",
                "silent",
                "json",
                "long",
                "parseable",
                "w",
                "workspace-root",
            ],
            Spec::new("C:F:", &["dir", "filter", "reporter", "loglevel"]),
        ),
        "yarn" => (
            &[
                "json",
                "s",
                "silent",
                "verbose",
                "offline",
                "non-interactive",
            ],
            Spec::new("", &["cwd"]),
        ),
        "bun" => (&["silent"], Spec::new("", &["cwd"])),
        "pip" | "pip3" => (
            &[
                "q",
                "quiet",
                "verbose",
                "isolated",
                "no-input",
                "no-color",
                "no-cache-dir",
                "disable-pip-version-check",
                "require-virtualenv",
            ],
            Spec::new(
                "",
                &[
                    "log",
                    "proxy",
                    "retries",
                    "timeout",
                    "cache-dir",
                    "cert",
                    "client-cert",
                    "exists-action",
                    "trusted-host",
                ],
            ),
        ),
        "poetry" => (
            &[
                "q",
                "quiet",
                "verbose",
                "n",
                "no-interaction",
                "ansi",
                "no-ansi",
                "no-plugins",
            ],
            Spec::new("C:P:", &["directory", "project"]),
        ),
        "uv" => (
            &[
                "q",
                "quiet",
                "verbose",
                "n",
                "no-cache",
                "offline",
                "no-progress",
            ],
            Spec::new("", &["directory", "project", "cache-dir", "color"]),
        ),
        "cargo" => (
            &[
                "q", "quiet", "verbose", "locked", "offline", "frozen", "list",
            ],
            Spec::new("", &["color"]),
        ),
        "composer" => (
            &[
                "q",
                "quiet",
                "verbose",
                "n",
                "no-interaction",
                "ansi",
                "no-ansi",
                "no-plugins",
            ],
            Spec::new("d:", &["working-dir"]),
        ),
        _ => (&[], Spec::new("", &[])),
    }
}

/// The subcommand and what follows it. An option before it that is not known might take
/// the apparent subcommand as its value, hiding the real one, so it raises the risk and
/// counts as network access.
fn subcommand<'a>(
    program: &str,
    args: &'a [String],
    ctx: &mut Ctx<'_>,
) -> (Option<String>, &'a [String]) {
    let (flags, values) = global_options(program);
    let options = leading(args, values);
    let known = options.given.iter().all(|(name, value)| match value {
        // Some parsers do not take a word starting with `-` as a value.
        Some(value) => {
            !value.starts_with('-')
                && (values.long.contains(name)
                    || values.short.contains(&format!("{name}:"))
                    || flags.contains(name))
        }
        None => flags.contains(name) || ["h", "help", "v", "V", "version"].contains(name),
    });
    if !known {
        ctx.acc.network();
        ctx.raise(
            ShellRisk::Medium,
            "an unrecognized option may hide the package-manager command",
        );
    }
    match options.operands.split_first() {
        Some((first, rest)) => (Some(first.to_ascii_lowercase()), rest),
        None => (None, &[]),
    }
}

pub(super) fn classify(program: &str, args: &[String], ctx: &mut Ctx<'_>) -> bool {
    match program {
        "npm" | "pnpm" | "yarn" | "bun" | "cnpm" => node(program, args, ctx),
        "npx" | "bunx" | "pnpx" | "uvx" => {
            install(ctx, ShellRisk::Medium, "downloads and runs a package")
        }
        "pip" | "pip3" | "pipx" | "poetry" | "pdm" | "conda" | "mamba" | "micromamba" => {
            pip_like(program, args, ctx);
        }
        "uv" => match subcommand(program, args, ctx) {
            (Some(command), rest) if command == "pip" => pip_like("pip", rest, ctx),
            (command, _) => uv(command.as_deref(), args, ctx),
        },
        "cargo" => cargo(args, ctx),
        "gem" | "composer" | "nuget" => match subcommand(program, args, ctx).0.as_deref() {
            Some("install" | "require" | "update" | "restore" | "add") => {
                install(ctx, ShellRisk::Medium, "installs packages");
            }
            Some("search") => registry(ctx, ShellRisk::Low),
            Some("outdated" | "audit") => registry(ctx, ShellRisk::Medium),
            Some("list" | "show" | "info") => {
                if has_flag(args, &["-r", "--remote", "--latest", "--outdated"])
                    || program == "nuget"
                {
                    registry(ctx, ShellRisk::Low);
                }
                ctx.raise(ShellRisk::Low, "inspects packages");
            }
            _ => ctx.raise(ShellRisk::Medium, "runs a package-manager command"),
        },
        "go" => match subcommand(program, args, ctx).0.as_deref() {
            Some("install" | "get") => install(ctx, ShellRisk::Medium, "installs Go packages"),
            Some("mod") if has_flag(args, &["download", "tidy", "vendor"]) => {
                install(ctx, ShellRisk::Medium, "downloads Go modules");
            }
            Some("env") if go_option(args, &["w", "u"]) => {
                ctx.acc.writes();
                ctx.raise(ShellRisk::High, "changes the Go toolchain's configuration");
            }
            Some("list") if go_option(args, &["toolexec", "vettool", "overlay", "modfile"]) => {
                ctx.raise(
                    ShellRisk::High,
                    "makes the Go toolchain run another program",
                );
            }
            Some(command @ ("version" | "env" | "list" | "doc")) => {
                if command == "list" && has_flag(args, &["-u", "-versions"]) {
                    registry(ctx, ShellRisk::Low);
                }
                ctx.raise(ShellRisk::Low, "inspects the Go toolchain");
            }
            _ => ctx.raise(ShellRisk::Medium, "runs a build, test, or developer tool"),
        },
        "dotnet" => {
            if has_flag(args, &["add", "restore"])
                || (has_flag(args, &["tool"]) && has_flag(args, &["install"]))
            {
                install(ctx, ShellRisk::Medium, "installs .NET packages");
            } else {
                ctx.raise(ShellRisk::Medium, "runs a build, test, or developer tool");
            }
        }
        "rustup" => {
            let (command, rest) = subcommand(program, args, ctx);
            let action = rest.iter().find(|arg| !arg.starts_with('-'));
            match (command.as_deref(), action.map(String::as_str)) {
                (Some("run"), _) => {
                    // `rustup run [--install] <toolchain> <command>`; a toolchain may be a path.
                    ctx.raise(ShellRisk::Medium, "runs a command with a Rust toolchain");
                    let command = leading(rest, Spec::new("", &[])).operands;
                    classify_words(command.get(1..).unwrap_or_default(), ctx);
                }
                (Some("check"), _) => registry(ctx, ShellRisk::Low),
                (None | Some("show" | "which" | "doc" | "help"), _)
                | (Some("toolchain" | "target" | "component" | "override"), Some("list")) => {
                    ctx.raise(ShellRisk::Low, "inspects the Rust toolchain");
                }
                (Some("default"), None) => {
                    ctx.raise(ShellRisk::Low, "inspects the Rust toolchain");
                }
                (Some("default" | "override"), _) => {
                    ctx.acc.writes();
                    ctx.raise(ShellRisk::Medium, "changes the Rust toolchain setup");
                }
                _ => install(ctx, ShellRisk::Medium, "installs Rust toolchain components"),
            }
        }
        "apt" | "apt-get" | "aptitude" | "yum" | "dnf" | "pacman" | "zypper" | "apk" | "emerge"
        | "port" | "choco" | "winget" | "snap" | "flatpak" | "nix-env" | "pkg" | "brew"
        | "scoop" => system(program, args, ctx),
        "install-module" | "install-package" | "install-script" | "save-module"
        | "update-module" => {
            install(ctx, ShellRisk::Medium, "installs PowerShell modules");
        }
        "msiexec" | "add-appxpackage" | "installer" => {
            install(ctx, ShellRisk::High, "installs system software");
        }
        _ => return false,
    }
    true
}

fn install(ctx: &mut Ctx<'_>, risk: ShellRisk, reason: &str) {
    ctx.acc.imply(Action::PackageInstall);
    ctx.acc.network();
    ctx.acc.writes();
    ctx.raise(risk, reason);
}

/// Queries a package registry: read-only, but it contacts the network.
fn registry(ctx: &mut Ctx<'_>, risk: ShellRisk) {
    ctx.acc.network();
    ctx.raise(risk, "queries a package registry");
}

fn publish(ctx: &mut Ctx<'_>) {
    ctx.acc.imply(Action::NetworkRequest);
    ctx.acc.network();
    ctx.raise(
        ShellRisk::High,
        "publishes or changes a package in a registry",
    );
}

/// Whether a Go option (`-name` or `--name`, perhaps with `=value`) is given.
fn go_option(args: &[String], names: &[&str]) -> bool {
    args.iter().any(|arg| {
        let name = arg.split('=').next().unwrap_or(arg);
        name.starts_with('-') && names.contains(&name.trim_start_matches('-'))
    })
}

fn node(program: &str, args: &[String], ctx: &mut Ctx<'_>) {
    let global =
        has_flag(args, &["-g", "--global"]) || (program == "yarn" && has_flag(args, &["global"]));
    match subcommand(program, args, ctx).0.as_deref() {
        None if program == "yarn" => install(ctx, ShellRisk::Medium, "installs project packages"),
        None => ctx.raise(ShellRisk::Low, "shows package-manager help"),
        Some(
            "install" | "i" | "add" | "ci" | "update" | "up" | "upgrade" | "in" | "isntall"
            | "rebuild" | "global",
        ) => {
            if global {
                install(ctx, ShellRisk::High, "installs packages globally");
            } else {
                install(ctx, ShellRisk::Medium, "installs project packages");
            }
        }
        Some("x" | "dlx" | "create" | "init" | "exec") => {
            install(ctx, ShellRisk::Medium, "downloads and runs a package");
        }
        Some("publish" | "unpublish" | "deprecate" | "dist-tag" | "owner") => {
            publish(ctx);
        }
        Some("login" | "adduser" | "token" | "logout") => {
            ctx.acc.credentials = true;
            ctx.acc.network();
            ctx.raise(ShellRisk::High, "manages package registry credentials");
        }
        Some("uninstall" | "remove" | "rm" | "un" | "r" | "unlink" | "prune") => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "removes project packages");
        }
        Some("version") if args.iter().filter(|arg| !arg.starts_with('-')).count() > 1 => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "runs version scripts and tags a release");
        }
        Some("ls" | "list" | "why" | "help" | "version" | "explain" | "pm") => {
            ctx.raise(ShellRisk::Low, "inspects packages");
        }
        Some("view" | "info" | "outdated" | "search") => registry(ctx, ShellRisk::Low),
        // Other package managers run project scripts of these names.
        Some("ping" | "whoami" | "doctor" | "diff" | "stars" | "access" | "team")
            if program == "npm" =>
        {
            registry(ctx, ShellRisk::Medium);
        }
        Some("audit") => {
            ctx.acc.network();
            ctx.raise(ShellRisk::Low, "audits dependencies");
        }
        _ => ctx.raise(ShellRisk::Medium, "runs project scripts"),
    }
}

pub(super) fn pip_like(program: &str, args: &[String], ctx: &mut Ctx<'_>) {
    match subcommand(program, args, ctx).0.as_deref() {
        Some("install" | "add" | "sync" | "update" | "upgrade" | "inject" | "create") => {
            install(ctx, ShellRisk::Medium, "installs Python packages");
        }
        Some("download") => {
            ctx.acc.network();
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "downloads Python packages");
        }
        Some("uninstall" | "remove") => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "removes Python packages");
        }
        Some("publish") => publish(ctx),
        Some("search") => registry(ctx, ShellRisk::Low),
        Some("index" | "outdated") => registry(ctx, ShellRisk::Medium),
        Some("list" | "show" | "freeze" | "check" | "info" | "env") => {
            let latest = matches!(program, "poetry" | "pdm") && has_flag(args, &["-l"]);
            if latest || has_flag(args, &["-o", "-u", "--outdated", "--uptodate", "--latest"]) {
                registry(ctx, ShellRisk::Low);
            }
            ctx.raise(ShellRisk::Low, "inspects Python packages");
        }
        _ if program == "poetry" || program == "pdm" => {
            ctx.raise(ShellRisk::Medium, "runs a project command");
        }
        _ => ctx.raise(ShellRisk::Medium, "runs a package-manager command"),
    }
}

fn uv(command: Option<&str>, args: &[String], ctx: &mut Ctx<'_>) {
    match command {
        Some("add" | "sync" | "lock") => {
            install(ctx, ShellRisk::Medium, "installs project packages")
        }
        Some("tool" | "python") if has_flag(args, &["install"]) => {
            install(ctx, ShellRisk::Medium, "installs a tool package");
        }
        Some("publish") => publish(ctx),
        Some("venv") => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "creates a virtual environment");
        }
        _ => ctx.raise(ShellRisk::Medium, "runs a project command"),
    }
}

fn cargo(args: &[String], ctx: &mut Ctx<'_>) {
    match subcommand("cargo", args, ctx).0.as_deref() {
        Some("install" | "add" | "update" | "fetch" | "vendor" | "generate-lockfile") => {
            install(ctx, ShellRisk::Medium, "installs or updates Rust crates");
        }
        Some("publish" | "yank" | "owner" | "login") => {
            ctx.acc.imply(Action::NetworkRequest);
            ctx.acc.network();
            ctx.raise(
                ShellRisk::High,
                "publishes or changes a crate in a registry",
            );
        }
        Some("uninstall" | "remove" | "rm") => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "removes Rust crates");
        }
        Some("search") => registry(ctx, ShellRisk::Low),
        Some("info") => registry(ctx, ShellRisk::Medium),
        Some(
            "version" | "tree" | "metadata" | "locate-project" | "pkgid" | "verify-project"
            | "help",
        )
        | None => ctx.raise(ShellRisk::Low, "inspects a Rust project"),
        Some(
            "build" | "b" | "check" | "c" | "test" | "t" | "clippy" | "fmt" | "doc" | "d" | "run"
            | "r" | "bench" | "clean" | "fix" | "new" | "init",
        ) => ctx.raise(ShellRisk::Medium, "runs a build, test, or developer tool"),
        Some(_) => ctx.raise(ShellRisk::Medium, "runs a cargo subcommand"),
    }
}

fn system(program: &str, args: &[String], ctx: &mut Ctx<'_>) {
    let user_level = matches!(program, "brew" | "scoop");
    let lower: Vec<String> = args.iter().map(|arg| arg.to_ascii_lowercase()).collect();
    let has = |names: &[&str]| lower.iter().any(|arg| names.contains(&arg.as_str()));
    if has(&[
        "install",
        "add",
        "-s",
        "-sy",
        "-syu",
        "-su",
        "upgrade",
        "update",
        "reinstall",
        "in",
        "i",
    ]) {
        let risk = if user_level {
            ShellRisk::Medium
        } else {
            ShellRisk::High
        };
        install(ctx, risk, "installs system packages");
    } else if has(&[
        "remove",
        "uninstall",
        "purge",
        "erase",
        "autoremove",
        "-r",
        "-rs",
        "-rns",
        "del",
    ]) {
        ctx.acc.writes();
        ctx.raise(ShellRisk::High, "removes system packages");
    } else if has(&[
        "list",
        "search",
        "info",
        "show",
        "query",
        "-q",
        "-ss",
        "-qi",
        "outdated",
        "doctor",
        "--version",
        "policy",
    ]) {
        // The other managers search an index they downloaded earlier.
        let remote = matches!(
            program,
            "brew" | "choco" | "dnf" | "flatpak" | "snap" | "winget" | "yum" | "zypper"
        );
        if remote && !has(&["list", "-q", "--version"]) {
            registry(ctx, ShellRisk::Low);
        }
        ctx.raise(ShellRisk::Low, "inspects system packages");
    } else {
        ctx.raise(ShellRisk::High, "runs a system package manager");
    }
}
