//! Git tools. Every invocation is a fixed argument vector (no shell) run through
//! the context's [`crate::ProcessLauncher`] with the workspace root as cwd,
//! hardening options (`core.fsmonitor=false`, hooks disabled, no pager, no colour,
//! no external diff or textconv drivers), `GIT_TERMINAL_PROMPT=0`, and
//! `GIT_CEILING_DIRECTORIES` set so git never discovers a repository above the
//! workspace root, and `GIT_WORK_TREE` set so the files it reads and writes are always
//! those of the workspace.

mod history;
mod inspect;
mod mutate;
mod remote;
pub mod scm;

use std::{fs, time::Duration};

use aidex_core::WorkspacePath;
use aidex_sandbox::{KillReason, MountAccess, SandboxError};
use aidex_workspace::Access;

pub(crate) use history::{GitDiff, GitLog, GitShow};
pub(crate) use inspect::{GitBranch, GitStatus};
pub(crate) use mutate::{GitCommit, GitPush};
pub use remote::{GitRemote, GitTransport, PushDestination};

use crate::{
    ExecutionPermit, InputError, LaunchError, LaunchOutcome, LaunchRequest, PathAccess, PlanFacts,
    PlanPath, ToolContext, ToolError, ToolPlan,
    fs::{parse_path, plan_path, resolve, stat},
    launcher, text,
};

/// Longest revision expression accepted.
const MAX_REV_BYTES: usize = 256;
/// Most pathspecs in one call.
const MAX_PATHSPECS: usize = 500;
/// Longest stderr excerpt kept in errors.
const MAX_STDERR_BYTES: usize = 2 * 1024;

/// A hooks directory that cannot exist (a device, not a directory).
const NO_HOOKS: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// How a git invocation uses the workspace.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GitRun {
    /// Writes repository state (index, objects, refs).
    pub writes: bool,
    pub network: bool,
    /// `GIT_ALLOW_PROTOCOL`: the only transports git may use; none by default.
    pub protocols: Option<&'static str>,
    /// Keep the output for the tool alone (never a `process.output` event).
    pub private: bool,
    /// Most bytes kept of each output stream, instead of the call's own bound.
    pub max_output: Option<usize>,
    /// Longest run time, instead of the call's own bound.
    pub timeout: Option<Duration>,
}

/// Configuration that makes a git tool other than `git.push` run a command despite the
/// options every call passes: content filters (and the Git LFS extensions the machine's
/// own LFS filter would run), signing programs, hooks defined in configuration (which
/// `core.hooksPath` does not disable), and the hook of the garbage collection a commit
/// may start.
const PROGRAM_KEYS: &str = r"^(filter\..*\.(clean|smudge|process)|gpg\.(.*\.)?(program|defaultkeycommand)|gc\.recentobjectshook|hook\..*\.command|lfs\.(extension\..*\.(clean|smudge)|customtransfer\..*\.path))$";

/// Options for git without its sandbox, where `PROGRAM_KEYS` cannot help: conflict
/// resolutions replayed by a commit use configured merge drivers, and a submodule's git
/// follows that submodule's own configuration.
const UNCONTAINED_OPTIONS: [&str; 4] = ["-c", "rerere.enabled=false", "-c", "diff.submodule=short"];

/// Most bytes of `git ls-files` output read to find submodules.
const MAX_LISTING_BYTES: usize = 16 * 1024 * 1024;

/// The workspace root must itself be a repository root (`.git` dir or file).
pub(crate) fn require_repository(ctx: &ToolContext) -> Result<PlanPath, ToolError> {
    let root = ctx.root.root();
    if fs::symlink_metadata(root.join(".git")).is_err() {
        return Err(ToolError::NotARepository);
    }
    Ok(plan_path(None, root, PathAccess::List, &stat(root)?, None))
}

/// Facts of a git call that needs nothing but the repository. Git runs commands named
/// by the repository's own configuration and attributes (content filters such as Git
/// LFS, signing programs), which anything that can write the workspace controls, so
/// these calls are contained; see [`run`] for hosts that cannot do that.
pub(crate) fn contained(paths: Vec<PlanPath>) -> PlanFacts {
    PlanFacts {
        paths,
        contained: true,
        ..PlanFacts::default()
    }
}

/// Whether the workspace's `.git` leads outside the workspace (a linked worktree or a
/// submodule checkout), where a contained git cannot read it.
fn repository_is_outside(ctx: &ToolContext) -> bool {
    let root = ctx.root.root();
    let git = root.join(".git");
    let target = if git.is_dir() {
        git
    } else {
        let Some(target) = fs::read_to_string(&git)
            .ok()
            .and_then(|text| Some(root.join(text.strip_prefix("gitdir:")?.trim())))
        else {
            return false;
        };
        target
    };
    !fs::canonicalize(target).is_ok_and(|target| target.starts_with(root))
}

/// Validate pathspecs as confined workspace paths (they may name deleted files).
pub(crate) fn pathspecs(
    ctx: &ToolContext,
    raw: &[String],
    access: PathAccess,
) -> Result<(Vec<WorkspacePath>, Vec<PlanPath>), ToolError> {
    if raw.len() > MAX_PATHSPECS {
        return Err(ToolError::invalid(
            "paths",
            InputError::OutOfRange,
            "at most 500 paths",
        ));
    }
    let mut paths = Vec::with_capacity(raw.len());
    let mut facts = Vec::with_capacity(raw.len());
    for (index, value) in raw.iter().enumerate() {
        let field = format!("paths[{index}]");
        let path = parse_path(&field, value)?;
        let absolute =
            resolve(ctx, &field, &path, Access::Create).or_else(|error| match error {
                // A link leaf inside the workspace is a valid pathspec target.
                ToolError::SymlinkLeaf { .. } => resolve(ctx, &field, &path, Access::Read),
                other => Err(other),
            })?;
        facts.push(plan_path(
            Some(&path),
            &absolute,
            access,
            &stat(&absolute)?,
            None,
        ));
        paths.push(path);
    }
    Ok((paths, facts))
}

/// `-- :(literal)<path>...` so pathspecs are never globs or options.
pub(crate) fn pathspec_args(paths: &[WorkspacePath]) -> Vec<String> {
    let mut args = vec!["--".to_owned()];
    args.extend(
        paths
            .iter()
            .map(|path| format!(":(literal){}", path.as_str())),
    );
    args
}

/// Revisions: no leading `-` (never an option), a conservative character set.
pub(crate) fn validate_rev(field: &str, rev: &str, allow_range: bool) -> Result<(), ToolError> {
    let invalid = |message: &str| ToolError::invalid(field, InputError::InvalidValue, message);
    if rev.is_empty() || rev.len() > MAX_REV_BYTES {
        return Err(invalid("a revision must be 1-256 bytes"));
    }
    if rev.starts_with('-') {
        return Err(invalid("a revision must not start with `-`"));
    }
    if !rev
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "._/~^@{}-".contains(ch))
    {
        return Err(invalid(
            "a revision may only use letters, digits, and ._/~^@{}-",
        ));
    }
    if !allow_range && rev.contains("..") {
        return Err(invalid("a single revision is required, not a range"));
    }
    Ok(())
}

/// Branch names per `git check-ref-format` (conservatively).
pub(crate) fn validate_branch(field: &str, name: &str) -> Result<(), ToolError> {
    let valid = !name.is_empty()
        && name.len() <= MAX_REV_BYTES
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.contains("/.")
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._/-".contains(ch));
    if valid {
        Ok(())
    } else {
        Err(ToolError::invalid(
            field,
            InputError::InvalidValue,
            "not a valid branch name",
        ))
    }
}

fn base_args() -> Vec<String> {
    [
        "--no-pager",
        "-c",
        "core.fsmonitor=false",
        "-c",
        &format!("core.hooksPath={NO_HOOKS}"),
        "-c",
        "color.ui=false",
        "-c",
        "core.quotePath=false",
        "-c",
        "log.showSignature=false",
        "-c",
        "diff.suppressBlankEmpty=false",
        // If `.git` is broken, git would take a repository laid out in the workspace root
        // itself, whose configuration nothing here has looked at.
        "-c",
        "safe.bareRepository=explicit",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect()
}

/// Whether `plan` is contained but this host cannot enforce that.
fn lacks_sandbox(ctx: &ToolContext, plan: &ToolPlan) -> Result<bool, ToolError> {
    Ok(plan.facts().contained && !ctx.launcher()?.can_contain())
}

/// Run `git <args>` for `plan`; a non-zero exit is [`ToolError::ProcessFailed`].
///
/// A contained plan runs in the `restricted` sandbox. On a host without one it runs at
/// the level policy chose, but only if the repository configures no program git would run.
pub(crate) fn run(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    args: Vec<String>,
    options: GitRun,
    stdin: Option<Vec<u8>>,
) -> Result<LaunchOutcome, ToolError> {
    run_with_env(ctx, plan, permit, args, options, stdin, &[])
}

/// [`run`] with further fixed, non-secret environment variables.
pub(crate) fn run_with_env(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    mut args: Vec<String>,
    options: GitRun,
    stdin: Option<Vec<u8>>,
    env: &[(&str, &str)],
) -> Result<LaunchOutcome, ToolError> {
    let uncontained = lacks_sandbox(ctx, plan)?;
    if uncontained {
        refuse_repository_programs(
            ctx,
            plan,
            permit,
            PROGRAM_KEYS,
            |_| true,
            GitRun {
                private: options.private,
                ..GitRun::default()
            },
            "a program git would run, and this host has no sandbox to run it in; remove it from \
             the repository's git configuration, or run git yourself",
        )?;
        if matches!(args.first().map(String::as_str), Some("status" | "diff")) {
            args.insert(1, "--ignore-submodules=dirty".to_owned());
        }
        args.splice(0..0, UNCONTAINED_OPTIONS.map(str::to_owned));
    }
    let mut request = request(ctx, plan, permit, args, options, stdin)?;
    for (name, value) in env {
        request = request.with_env(*name, *value);
    }
    let contained = plan.facts().contained && !uncontained;
    launch(
        ctx,
        if contained {
            request
        } else {
            request.uncontained()
        },
        contained,
    )
}

/// Run `git <args>` for a plan that is not contained, without publishing its output.
pub(crate) fn run_privately(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    args: Vec<String>,
    options: GitRun,
) -> Result<LaunchOutcome, ToolError> {
    let request = request(ctx, plan, permit, args, options, None)?.with_private_output();
    launch(ctx, request, plan.facts().contained)
}

/// Refuse when the repository's own configuration (includes and per-worktree files too)
/// sets a key matching `keys` and `refused`, which `why` describes. The machine's configuration and
/// what the broker injects are not the repository's and stay allowed.
pub(crate) fn refuse_repository_programs(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    keys: &str,
    refused: fn(&str) -> bool,
    options: GitRun,
    why: &str,
) -> Result<(), ToolError> {
    // Names only: values may hold credentials.
    let args = [
        "config",
        "--null",
        "--show-scope",
        "--name-only",
        "--get-regexp",
        keys,
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect();
    // Reading configuration runs nothing, so this needs no sandbox itself.
    let request = request(ctx, plan, permit, args, options, None)?.uncontained();
    let outcome = match launch(ctx, request, false) {
        Ok(outcome) => outcome,
        // Nothing matched.
        Err(ToolError::ProcessFailed {
            exit_code: Some(1), ..
        }) => return Ok(()),
        Err(error) => return Err(error),
    };
    let (listed, truncated) = stdout(&outcome);
    let mut fields = listed.split('\0');
    while let (Some(scope), Some(key)) = (fields.next(), fields.next()) {
        if !matches!(scope, "system" | "global" | "command") && refused(key) {
            return Err(ToolError::GitRefused(format!(
                "this repository's configuration sets `{key}`, {why}"
            )));
        }
    }
    if truncated {
        return Err(ToolError::GitRefused(
            "the repository's git configuration is too large to check for programs git would run"
                .into(),
        ));
    }
    Ok(())
}

/// Without the sandbox, refuse to stage a checked-out submodule: `git add` runs git
/// inside it to look for changes, under the submodule's own configuration.
pub(crate) fn refuse_uncontained_submodules(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    paths: &[WorkspacePath],
) -> Result<(), ToolError> {
    if !lacks_sandbox(ctx, plan)? {
        return Ok(());
    }
    let mut args = ["ls-files", "--stage", "-z"].map(str::to_owned).to_vec();
    args.extend(pathspec_args(paths));
    let request = request(ctx, plan, permit, args, GitRun::default(), None)?
        .uncontained()
        .with_private_output()
        .with_max_output_bytes(MAX_LISTING_BYTES);
    let output = launch(ctx, request, false)?.output.stdout;
    let checked_out = output
        .bytes
        .split(|byte| *byte == 0)
        .filter_map(|entry| entry.strip_prefix(b"160000 "))
        .map(|entry| {
            let path = entry.splitn(2, |byte| *byte == b'\t').nth(1);
            String::from_utf8_lossy(path.unwrap_or_default()).into_owned()
        })
        .find(|path| {
            path.contains(char::REPLACEMENT_CHARACTER)
                || fs::symlink_metadata(ctx.root.root().join(path).join(".git")).is_ok()
        });
    if let Some(path) = checked_out {
        return Err(ToolError::GitRefused(format!(
            "`{path}` is a submodule; staging it would run git under the submodule's own \
             configuration, and this host has no sandbox to do that in; name other paths, or \
             commit it yourself"
        )));
    }
    if output.truncated {
        return Err(ToolError::GitRefused(
            "the paths hold too many files to check for submodules; name fewer".into(),
        ));
    }
    Ok(())
}

/// The launch of `git <args>` with the options and environment every call has.
fn request(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    args: Vec<String>,
    options: GitRun,
    stdin: Option<Vec<u8>>,
) -> Result<LaunchRequest, ToolError> {
    let mut full = base_args();
    if plan.facts().contained && !options.writes && ctx.root.root().join(".git/lfs").is_dir() {
        // Git LFS copies a changed file into its storage even to compare it. The
        // workspace is read-only here, so it uses the launcher's scratch home instead.
        full.push("--config-env=lfs.storage=HOME".to_owned());
    }
    if options.network {
        // Only the planned address was judged, so a server cannot send git on to another.
        full.extend(["-c".to_owned(), "http.followRedirects=false".to_owned()]);
    }
    full.extend(args);
    let root = ctx.root.display_root();
    let mut request = LaunchRequest::new(ctx, plan, permit, "git", full)?
        .with_workspace_access(if options.writes {
            MountAccess::ReadWrite
        } else {
            MountAccess::ReadOnly
        })
        .with_network(options.network)
        .with_env("GIT_TERMINAL_PROMPT", "0")
        .with_env("GCM_INTERACTIVE", "never")
        .with_env("GIT_PAGER", "cat")
        .with_env("PAGER", "cat")
        .with_env("LC_ALL", "C")
        .with_env("GIT_ALLOW_PROTOCOL", options.protocols.unwrap_or("none"))
        // The workspace is the working tree, whatever folder the repository configures.
        .with_env("GIT_WORK_TREE", ".")
        // A partial clone would fetch missing objects, which runs configured programs.
        .with_env("GIT_NO_LAZY_FETCH", "1");
    if !options.writes {
        request = request.with_env("GIT_OPTIONAL_LOCKS", "0");
    }
    if let Some(parent) = root.parent() {
        request = request.with_env("GIT_CEILING_DIRECTORIES", parent.display().to_string());
    }
    if let Some(bytes) = stdin {
        request = request.with_stdin(bytes);
    }
    if options.private {
        request = request.with_private_output();
    }
    if let Some(bytes) = options.max_output {
        request = request.with_max_output_bytes(bytes);
    }
    if let Some(timeout) = options.timeout {
        request = request.with_timeout(timeout);
    }
    Ok(request)
}

fn launch(
    ctx: &ToolContext,
    request: LaunchRequest,
    contained: bool,
) -> Result<LaunchOutcome, ToolError> {
    let outcome = launcher::launch(ctx, &request).map_err(|error| match error {
        ToolError::Launch(LaunchError::Sandbox(
            error @ (SandboxError::Unsupported { .. }
            | SandboxError::HelperUnavailable(_)
            | SandboxError::EnforcementFailed { .. }
            | SandboxError::NotSupported(_)),
        )) if contained => ToolError::SandboxRequired(error.to_string()),
        other => other,
    })?;
    if outcome.status.killed_by == Some(KillReason::WallTimeout) {
        return Err(ToolError::TimedOut {
            program: "git".into(),
            after_ms: u64::try_from(outcome.status.elapsed.as_millis()).unwrap_or(u64::MAX),
        });
    }
    if !outcome.status.success() {
        let stderr = text::process_text(&outcome.output.stderr.bytes);
        let stderr = text::truncate(stderr.trim(), MAX_STDERR_BYTES);
        if contained && repository_is_outside(ctx) {
            return Err(ToolError::GitRefused(format!(
                "`.git` leads outside the workspace (a linked worktree or submodule), which the \
                 sandbox git runs in does not reach; open the main repository instead: {stderr}"
            )));
        }
        if stderr.contains("not a git repository") {
            return Err(ToolError::NotARepository);
        }
        return Err(ToolError::ProcessFailed {
            program: "git".into(),
            exit_code: outcome.status.code,
            stderr,
        });
    }
    Ok(outcome)
}

/// Lossy, redacted stdout and whether it was cut by the output bound.
pub(crate) fn stdout(outcome: &LaunchOutcome) -> (String, bool) {
    (
        text::process_text(&outcome.output.stdout.bytes),
        outcome.output.stdout.truncated,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_cannot_be_options_or_odd_syntax() {
        assert!(validate_rev("rev", "HEAD~2", false).is_ok());
        assert!(validate_rev("rev", "main..feature", true).is_ok());
        assert!(validate_rev("rev", "main..feature", false).is_err());
        assert!(validate_rev("rev", "--output=/tmp/x", true).is_err());
        assert!(validate_rev("rev", "HEAD:secret", true).is_err());
        assert!(validate_rev("rev", "a b", true).is_err());
    }

    #[test]
    fn branch_names_follow_ref_rules() {
        for good in ["main", "feature/x-1", "release_2.0"] {
            assert!(validate_branch("branch", good).is_ok(), "{good}");
        }
        for bad in [
            "-f", "a..b", "x.lock", "a//b", "a@{1}", "", "a b", "+main", "a:b",
        ] {
            assert!(validate_branch("branch", bad).is_err(), "{bad}");
        }
    }
}
