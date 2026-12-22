//! Git subcommand classification.

use super::{
    lexer::Dialect,
    loading, net,
    options::{Spec, permuted},
    programs::{Ctx, classify_words, has_flag, operands, short_flags},
    shell::ShellRisk,
};
use crate::Action;

/// Global options that consume the following word.
const GLOBAL_WITH_VALUE: [&str; 7] = [
    "--attr-source",
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--config-env",
];

/// Global options without a separate value. After any other one, the word taken for the
/// subcommand may be that option's value.
const GLOBAL_FLAGS: [&str; 22] = [
    "-p",
    "-P",
    "-h",
    "-v",
    "--paginate",
    "--no-pager",
    "--help",
    "--version",
    "--bare",
    "--no-replace-objects",
    "--no-lazy-fetch",
    "--no-optional-locks",
    "--no-advice",
    "--literal-pathspecs",
    "--glob-pathspecs",
    "--noglob-pathspecs",
    "--icase-pathspecs",
    "--exec-path",
    "--html-path",
    "--man-path",
    "--info-path",
    "--list-cmds",
];

const EXECUTES: &str = "configures a command git will execute";

pub(super) fn classify(program: &str, args: &[String], ctx: &mut Ctx<'_>) -> bool {
    if program != "git" {
        return false;
    }
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        if !arg.starts_with('-') {
            break;
        }
        index += 1;
        let configures = match arg.as_str() {
            "-c" => args
                .get(index)
                .is_some_and(|value| executable_key(value) && !selects_plain_pager(value)),
            "--config-env" => args.get(index).is_some_and(|value| executable_key(value)),
            _ => {
                arg.starts_with("--exec-path=")
                    || arg
                        .strip_prefix("--config-env=")
                        .is_some_and(executable_key)
            }
        };
        if configures {
            ctx.raise(ShellRisk::High, EXECUTES);
        }
        if GLOBAL_WITH_VALUE.contains(&arg.as_str()) {
            index += 1;
        } else if !GLOBAL_FLAGS.contains(&arg.as_str())
            && !arg.split_once('=').is_some_and(|(name, _)| {
                GLOBAL_WITH_VALUE.contains(&name) || GLOBAL_FLAGS.contains(&name)
            })
        {
            ctx.raise(ShellRisk::High, "uses an unrecognized git option");
        }
    }
    let Some(sub) = args.get(index) else {
        ctx.raise(ShellRisk::Low, "shows git help");
        return true;
    };
    let (sub, rest) = (sub.to_ascii_lowercase(), &args[index + 1..]);
    if runs_helper(&sub, rest) {
        ctx.raise(ShellRisk::High, "makes git run another command");
    }
    subcommand(&sub, rest, ctx);
    true
}

/// Options that make an otherwise read-only subcommand run a command. Git accepts
/// unambiguous prefixes of long options.
fn runs_helper(sub: &str, rest: &[String]) -> bool {
    let mut options = rest.iter().take_while(|arg| *arg != "--");
    match sub {
        "grep" => options.any(|arg| {
            arg.starts_with("--op")
                || (arg.starts_with('-')
                    && !arg.starts_with("--")
                    // Letters after these are the option's value.
                    && arg.chars().skip(1).take_while(|ch| !"efmABC".contains(*ch)).any(|ch| ch == 'O'))
        }),
        "ls-remote" => options.any(|arg| arg.starts_with("--up") || arg.starts_with("--ex")),
        _ => options.any(|arg| arg.len() >= 5 && "--ext-diff".starts_with(arg.as_str())),
    }
}

/// Whether an option starting with `prefix` abbreviates (or is) the long option `name`:
/// git accepts unambiguous prefixes. Words after `--` are paths.
fn long_flag(rest: &[String], prefix: &str, name: &str) -> bool {
    rest.iter()
        .take_while(|arg| *arg != "--")
        .map(|arg| arg.split('=').next().unwrap_or(arg))
        .any(|arg| arg.starts_with(prefix) && name.starts_with(arg))
}

/// `core.pager=cat` and `pager.<command>=<boolean or plain pager>`.
fn selects_plain_pager(setting: &str) -> bool {
    setting.split_once('=').is_some_and(|(key, value)| {
        let key = key.to_ascii_lowercase();
        let per_command = key.starts_with("pager.");
        (per_command || key == "core.pager") && loading::plain_pager(value)
            || per_command && matches!(value, "true" | "false")
    })
}

/// Whether a configuration key (or `key=value`) names a command git runs, or a file
/// or directory git takes such commands from.
fn executable_key(key: &str) -> bool {
    let key = key.split('=').next().unwrap_or(key).to_ascii_lowercase();
    const PREFIXES: [&str; 17] = [
        "alias.",
        "pager.",
        "core.hookspath",
        "core.sshcommand",
        "core.fsmonitor",
        "core.pager",
        "core.editor",
        "core.askpass",
        "core.gitproxy",
        "core.alternaterefscommand",
        "sequence.editor",
        "interactive.difffilter",
        "diff.external",
        "include.path",
        "init.templatedir",
        "uploadpack.packobjectshook",
        "protocol.",
    ];
    // `section.<name>.variable` keys.
    const NAMED: [(&str, &str); 17] = [
        ("hook.", ".command"),
        ("diff.", ".command"),
        ("diff.", ".textconv"),
        ("filter.", ".clean"),
        ("filter.", ".smudge"),
        ("filter.", ".process"),
        ("merge.", ".driver"),
        ("mergetool.", ".cmd"),
        ("mergetool.", ".path"),
        ("difftool.", ".cmd"),
        ("difftool.", ".path"),
        ("gpg.", "program"),
        ("remote.", ".uploadpack"),
        ("remote.", ".receivepack"),
        ("remote.", ".vcs"),
        ("submodule.", ".update"),
        ("includeif.", ".path"),
    ];
    key.ends_with(".helper")
        || PREFIXES.iter().any(|prefix| key.starts_with(prefix))
        || NAMED
            .iter()
            .any(|(section, variable)| key.starts_with(section) && key.ends_with(variable))
}

fn subcommand(sub: &str, rest: &[String], ctx: &mut Ctx<'_>) {
    match sub {
        "status" | "diff" | "log" | "show" | "blame" | "annotate" | "shortlog" | "describe"
        | "rev-parse" | "rev-list" | "ls-files" | "ls-tree" | "grep" | "cat-file"
        | "whatchanged" | "help" | "version" | "--version" | "name-rev" | "for-each-ref"
        | "show-ref" | "count-objects" | "fsck" | "verify-commit" | "verify-tag"
        | "request-pull" | "range-diff" | "check-ignore" | "merge-base" => read(ctx),
        "push" | "send-pack" => push(rest, ctx),
        "pull" | "fetch" | "clone" | "fetch-pack" => fetch(rest, ctx),
        "archive" if rest.iter().any(|arg| arg.starts_with("--rem")) => fetch(rest, ctx),
        "ls-remote" => {
            ctx.acc.imply(Action::GitRead);
            ctx.acc.network();
            net::remote_hosts(rest, ctx, 22);
            ctx.raise(ShellRisk::Low, "lists references in a remote repository");
        }
        "submodule" => match rest.iter().position(|arg| !arg.starts_with('-')) {
            None => read(ctx),
            Some(index) => submodule(&rest[index], &rest[index + 1..], ctx),
        },
        "bisect" if rest.first().is_some_and(|op| op == "run") => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "runs a command for each bisected commit");
            classify_words(&rest[1..], ctx);
        }
        "remote" => match rest.iter().position(|arg| !arg.starts_with('-')) {
            None => read(ctx),
            Some(index) => remote(&rest[index], &rest[index + 1..], ctx),
        },
        "config" => config(rest, ctx),
        "commit" | "add" | "mv" | "rm" | "am" | "apply" | "notes" | "revert" | "cherry-pick"
        | "merge" | "rebase" | "commit-tree" | "mktag" | "update-index" | "init" => {
            ctx.acc.imply(Action::GitCommit);
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "records changes in git");
        }
        "checkout" | "switch" => {
            ctx.acc.imply(Action::GitBranch);
            ctx.acc.writes();
            let discards = has_flag(rest, &["--", "."])
                || short_flags(rest).any(|flag| flag == 'f')
                || long_flag(rest, "--f", "--force")
                || long_flag(rest, "--di", "--discard-changes");
            if discards {
                ctx.raise(ShellRisk::High, "discards uncommitted changes");
            } else {
                ctx.raise(ShellRisk::Medium, "switches git branches");
            }
        }
        "restore" => {
            ctx.acc.writes();
            let staged = short_flags(rest).any(|flag| flag == 'S')
                || rest.iter().any(|arg| arg == "--staged");
            let worktree =
                short_flags(rest).any(|flag| flag == 'W') || long_flag(rest, "--w", "--worktree");
            if staged && !worktree {
                ctx.raise(ShellRisk::Medium, "unstages changes");
            } else {
                ctx.raise(ShellRisk::High, "discards uncommitted changes");
            }
        }
        "reset" => {
            ctx.acc.imply(Action::GitCommit);
            ctx.acc.writes();
            if long_flag(rest, "--h", "--hard") {
                ctx.raise(
                    ShellRisk::Destructive,
                    "discards uncommitted changes (git reset --hard)",
                );
            } else if long_flag(rest, "--k", "--keep") || long_flag(rest, "--me", "--merge") {
                ctx.raise(
                    ShellRisk::High,
                    "moves the branch and rewrites the working tree",
                );
            } else {
                ctx.raise(ShellRisk::Medium, "moves the branch or unstages changes");
            }
        }
        "clean" => clean(rest, ctx),
        "branch" => branch(rest, ctx),
        "tag" => {
            if operands(rest).next().is_none() || has_flag(rest, &["-l", "--list"]) {
                read(ctx);
            } else {
                ctx.acc.imply(Action::GitBranch);
                ctx.acc.writes();
                ctx.raise(ShellRisk::Medium, "creates or deletes git tags");
            }
        }
        "stash" => match rest.first().map(String::as_str) {
            Some("list" | "show") => read(ctx),
            Some("drop" | "clear") => {
                ctx.acc.writes();
                ctx.raise(ShellRisk::High, "discards stashed changes");
            }
            _ => {
                ctx.acc.imply(Action::GitCommit);
                ctx.acc.writes();
                ctx.raise(ShellRisk::Medium, "stashes or restores changes");
            }
        },
        "worktree" => {
            if rest.first().is_some_and(|op| op == "list") {
                read(ctx);
            } else {
                ctx.acc.imply(Action::GitBranch);
                ctx.acc.writes();
                ctx.raise(ShellRisk::Medium, "manages git worktrees");
            }
        }
        "reflog" => {
            if rest
                .first()
                .is_some_and(|op| op == "expire" || op == "delete")
            {
                ctx.acc.writes();
                ctx.raise(ShellRisk::High, "rewrites or prunes repository history");
            } else {
                read(ctx);
            }
        }
        "gc" | "prune" | "filter-branch" | "filter-repo" | "replace" | "update-ref"
        | "symbolic-ref" => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::High, "rewrites or prunes repository history");
        }
        "send-email" => {
            ctx.acc.imply(Action::NetworkRequest);
            ctx.acc.network();
            ctx.raise(ShellRisk::High, "sends patches by email");
        }
        "lfs" => {
            ctx.acc.network();
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "transfers large files");
        }
        _ => ctx.raise(ShellRisk::Medium, "unrecognized git subcommand"),
    }
}

fn read(ctx: &mut Ctx<'_>) {
    ctx.acc.imply(Action::GitRead);
    ctx.raise(ShellRisk::Low, "reads git history or status");
}

fn fetch(rest: &[String], ctx: &mut Ctx<'_>) {
    ctx.acc.imply(Action::GitPull);
    ctx.acc.network();
    ctx.acc.writes();
    net::remote_hosts(rest, ctx, 22);
    ctx.raise(ShellRisk::Medium, "downloads from a remote repository");
}

fn remote(operation: &str, rest: &[String], ctx: &mut Ctx<'_>) {
    let given = |names: &[&str]| rest.iter().any(|arg| names.contains(&arg.as_str()));
    match operation {
        // Queries each named remote unless told to use what is already known.
        "show" if operands(rest).next().is_some() && !given(&["-n"]) => {
            ctx.acc.network();
            net::remote_hosts(rest, ctx, 22);
            read(ctx);
        }
        "show" | "get-url" => read(ctx),
        "update" | "prune" => fetch(rest, ctx),
        "add" if given(&["-f", "--fetch"]) => fetch(rest, ctx),
        "set-head" if given(&["-a", "--auto"]) => fetch(rest, ctx),
        _ => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "changes git remote configuration");
        }
    }
}

fn submodule(operation: &str, rest: &[String], ctx: &mut Ctx<'_>) {
    match operation {
        "status" | "summary" => read(ctx),
        "update" | "add" | "sync" | "init" => {
            ctx.acc.imply(Action::GitPull);
            ctx.acc.network();
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "downloads submodules");
        }
        "foreach" => {
            ctx.raise(ShellRisk::Medium, "runs a command in each submodule");
            let skip = rest.iter().take_while(|arg| arg.starts_with('-')).count();
            ctx.nested(&rest[skip..].join(" "), Dialect::Posix);
        }
        _ => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "changes submodules");
        }
    }
}

fn push(rest: &[String], ctx: &mut Ctx<'_>) {
    ctx.acc.imply(Action::GitPush);
    ctx.acc.network();
    net::remote_hosts(rest, ctx, 22);
    let rewrites = short_flags(rest).any(|flag| flag == 'f' || flag == 'd')
        || rest.iter().any(|arg| {
            // Longer spellings of `--force` (`--force-with-lease`) count too.
            arg.starts_with("--for")
                || (arg.starts_with('+') && arg.len() > 1)
                || (arg.starts_with(':') && arg.len() > 1)
        })
        || [
            ("--m", "--mirror"),
            ("--de", "--delete"),
            ("--pru", "--prune"),
        ]
        .iter()
        .any(|(prefix, name)| long_flag(rest, prefix, name));
    if rewrites {
        ctx.raise(
            ShellRisk::Destructive,
            "force-pushes or deletes remote history",
        );
    } else {
        ctx.raise(ShellRisk::High, "uploads commits to a remote repository");
    }
}

fn config(rest: &[String], ctx: &mut Ctx<'_>) {
    let reads = has_flag(
        rest,
        &[
            "--get",
            "--get-all",
            "--get-regexp",
            "--list",
            "-l",
            "--show-origin",
            "--get-urlmatch",
        ],
    ) || operands(rest).count() == 1;
    if reads {
        read(ctx);
        return;
    }
    ctx.acc.writes();
    if rest.iter().any(|key| executable_key(key)) {
        ctx.raise(ShellRisk::High, EXECUTES);
    } else {
        ctx.raise(ShellRisk::Medium, "changes git configuration");
    }
}

fn clean(rest: &[String], ctx: &mut Ctx<'_>) {
    // `-e` takes a pattern, whose letters are not flags.
    let (options, _) = permuted(rest, Spec::new("e:", &["exclude"]));
    let dry_run = options.has(&["n", "dry-run"])
        && !options
            .given
            .iter()
            .any(|(name, _)| name.starts_with("no-"));
    if dry_run {
        ctx.raise(ShellRisk::Low, "lists untracked files (dry run)");
    } else {
        // Without `-f` this still deletes when `clean.requireForce` is off.
        ctx.acc.writes();
        ctx.raise(
            ShellRisk::Destructive,
            "permanently deletes untracked files (git clean)",
        );
    }
}

fn branch(rest: &[String], ctx: &mut Ctx<'_>) {
    let short = |letter: char| short_flags(rest).any(|flag| flag == letter);
    let force_delete = short('D')
        || ((short('d') || long_flag(rest, "--d", "--delete"))
            && (short('f') || long_flag(rest, "--forc", "--force")));
    let modifies = has_flag(
        rest,
        &[
            "-d",
            "--delete",
            "-m",
            "-M",
            "-c",
            "-C",
            "--move",
            "--copy",
            "-u",
            "--set-upstream-to",
        ],
    );
    if force_delete {
        ctx.acc.imply(Action::GitBranch);
        ctx.acc.writes();
        ctx.raise(ShellRisk::High, "force-deletes a git branch");
    } else if modifies || operands(rest).next().is_some() {
        ctx.acc.imply(Action::GitBranch);
        ctx.acc.writes();
        ctx.raise(
            ShellRisk::Medium,
            "creates, renames, or deletes a git branch",
        );
    } else {
        read(ctx);
    }
}
