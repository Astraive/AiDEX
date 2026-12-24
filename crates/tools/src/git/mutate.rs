//! `git.commit` and `git.push`: repository mutations, approval-gated by policy.

use std::fs;

use aidex_events::RiskLevel;
use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    GitRun, GitTransport, PushDestination, contained, pathspec_args, pathspecs,
    refuse_repository_programs, refuse_uncontained_submodules,
    remote::{Direction, display_url, is_destination, push_destination, reroutes},
    require_repository, run, run_privately, stdout, validate_branch,
};
use crate::{
    ExecutionPermit, InputError, NetworkFacts, PathAccess, PlanFacts, PlanParts, RiskProfile, Tool,
    ToolContext, ToolDescriptor, ToolError, ToolOutput, ToolPlan,
    builtin::descriptor,
    schema::{normalized, parse_input},
};

/// Longest commit message, in bytes.
const MAX_MESSAGE_BYTES: usize = 10_000;
/// Lock key that serializes repository mutations.
const REPOSITORY_LOCK: &str = ".git";

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommitInput {
    /// Commit message (subject line, optional body).
    message: String,
    /// Workspace-relative paths to stage and commit; nothing else is committed,
    /// even if other changes are already staged.
    paths: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommitOutput {
    oid: String,
    paths: Vec<String>,
}

pub(crate) struct GitCommit {
    descriptor: ToolDescriptor,
}

impl GitCommit {
    pub(crate) fn new() -> Result<Self, ToolError> {
        Ok(Self {
            descriptor: descriptor::<CommitInput, CommitOutput>(
                "git.commit",
                1,
                "Stage the given workspace paths and commit exactly those paths with a message. \
                 Repository hooks are not run.",
                RiskProfile {
                    action: Action::GitCommit,
                    base_risk: RiskLevel::Medium,
                    reads_workspace: true,
                    writes_workspace: true,
                    spawns_process: true,
                    network: false,
                    destructive: false,
                    remote_write: false,
                },
                &["workspace:read", "repository:write", "process:git"],
            )?,
        })
    }
}

fn validate_commit(input: &CommitInput) -> Result<(), ToolError> {
    if input.message.trim().is_empty() || input.message.len() > MAX_MESSAGE_BYTES {
        return Err(ToolError::invalid(
            "message",
            InputError::InvalidValue,
            "the message must be non-blank and at most 10000 bytes",
        ));
    }
    if input.paths.is_empty() {
        return Err(ToolError::invalid(
            "paths",
            InputError::OutOfRange,
            "name at least one path to commit",
        ));
    }
    Ok(())
}

impl Tool for GitCommit {
    fn descriptor(&self) -> &ToolDescriptor {
        &self.descriptor
    }

    fn plan(&self, ctx: &ToolContext, input: Value) -> Result<ToolPlan, ToolError> {
        let input: CommitInput = parse_input(input)?;
        validate_commit(&input)?;
        let root = require_repository(ctx)?;
        let (_, mut paths) = pathspecs(ctx, &input.paths, PathAccess::Read)?;
        paths.insert(0, root);
        let subject = input.message.lines().next().unwrap_or_default();
        let summary = format!("git commit {} paths: {subject}", input.paths.len());
        ToolPlan::new(
            ctx,
            &self.descriptor,
            PlanParts::new(normalized(&input)?, summary).with_facts(contained(paths)),
        )
    }

    fn execute(
        &self,
        ctx: &ToolContext,
        plan: &ToolPlan,
        permit: &ExecutionPermit,
    ) -> Result<ToolOutput, ToolError> {
        let input: CommitInput = parse_input(plan.input().clone())?;
        validate_commit(&input)?;
        let (paths, _) = pathspecs(ctx, &input.paths, PathAccess::Read)?;
        let writes = GitRun {
            writes: true,
            ..GitRun::default()
        };
        refuse_uncontained_submodules(ctx, plan, permit, &paths)?;
        let mut add = vec!["add".to_owned(), "--all".to_owned()];
        add.extend(pathspec_args(&paths));
        run(ctx, plan, permit, add, writes, None)?;
        let mut commit: Vec<String> = [
            "commit",
            "--no-verify",
            // Signing would run `gpg.program`, which has no keys in the sandbox.
            "--no-gpg-sign",
            "--no-edit",
            "--cleanup=whitespace",
            "--file=-",
            "--only",
        ]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
        commit.extend(pathspec_args(&paths));
        run(
            ctx,
            plan,
            permit,
            commit,
            writes,
            Some(input.message.clone().into_bytes()),
        )?;
        let head = run(
            ctx,
            plan,
            permit,
            vec![
                "rev-parse".to_owned(),
                "--verify".to_owned(),
                "HEAD".to_owned(),
            ],
            GitRun::default(),
            None,
        )?;
        let oid = stdout(&head).0.trim().to_owned();
        let summary = format!("committed {} paths as {oid}", paths.len());
        ToolOutput::typed(
            summary,
            &CommitOutput {
                oid,
                paths: paths.iter().map(|path| path.as_str().to_owned()).collect(),
            },
        )
    }

    fn write_locks(&self, _plan: &ToolPlan) -> Vec<String> {
        vec![REPOSITORY_LOCK.to_owned()]
    }
}

fn default_remote() -> String {
    "origin".to_owned()
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PushInput {
    /// Configured remote name (default `origin`); URLs are not accepted.
    #[serde(default = "default_remote")]
    remote: String,
    /// Local branch to push to the same name on the remote. Force pushes are not
    /// supported.
    branch: String,
    /// Record the remote branch as the upstream.
    #[serde(default)]
    set_upstream: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PushOutput {
    remote: String,
    branch: String,
    /// `git push --porcelain` status lines.
    report: Vec<String>,
}

fn validate_push(input: &PushInput) -> Result<(), ToolError> {
    validate_remote(&input.remote)?;
    validate_branch("branch", &input.branch)
}

/// Names of remotes, never a URL or a path.
pub(crate) fn validate_remote(name: &str) -> Result<(), ToolError> {
    let valid = !name.is_empty()
        && name.len() <= 128
        && !name.starts_with(['-', '.'])
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch));
    if valid {
        Ok(())
    } else {
        Err(ToolError::invalid(
            "remote",
            InputError::InvalidValue,
            "a configured remote name is required (letters, digits, ._-)",
        ))
    }
}

/// Configuration that makes a push run a command: ssh, askpass, proxy, and credential
/// helper programs, hooks defined in configuration, remote helpers, and the programs run
/// on a local "remote" side.
const COMMAND_KEYS: &str = r"^(core\.(sshcommand|askpass|gitproxy)|credential\.(.*\.)?helper|hook\..*\.command|remote\..*\.(receivepack|uploadpack|vcs))$";

/// Configuration that makes a fetch run a further command or download from elsewhere.
const FETCH_KEYS: &str = r"^(core\.alternaterefscommand|gc\.recentobjectshook|fetch\.bundle.*)$";

/// Settings that may send a push elsewhere than its URL; [`reroutes`] picks them out.
const ROUTE_KEYS: &str = r"^(http\..*|remote\..*\.proxy.*|ssh\.variant)$";

/// How the checks before a push run git: with the arguments and environment of the push
/// itself, so that they see the same configuration.
fn push_checks(push: &PushDestination) -> GitRun {
    GitRun {
        network: true,
        protocols: Some(allowed_protocols(push, false)),
        ..GitRun::default()
    }
}

/// Check with git itself, right before a push or fetch, that the repository's
/// configuration runs no program and leads nowhere else than planned. A call that needs
/// the network cannot be contained like the other git tools. Returns how to run it.
pub(crate) fn check_transfer(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    push: &PushDestination,
    direction: Direction,
) -> Result<GitRun, ToolError> {
    check_destination(ctx, push)?;
    let (keys, name): (&[&str], _) = match direction {
        Direction::Push => (&[COMMAND_KEYS], "push"),
        Direction::Fetch => (&[COMMAND_KEYS, FETCH_KEYS], "fetch"),
    };
    for keys in keys {
        refuse_repository_programs(
            ctx,
            plan,
            permit,
            keys,
            |_| true,
            push_checks(push),
            &format!(
                "a program `git {name}` would run outside the sandbox; remove it from the \
                 repository's git configuration, or {name} yourself"
            ),
        )?;
    }
    if push.external {
        // The plan could not see these, and `git remote get-url` does not show them.
        refuse_repository_programs(
            ctx,
            plan,
            permit,
            ROUTE_KEYS,
            reroutes,
            push_checks(push),
            &format!(
                "which can send this {name} elsewhere, and configuration outside `.git/config` \
                 is in use; remove it, or {name} yourself"
            ),
        )?;
    }
    refuse_remote_group(ctx, plan, permit, push)?;
    let confirmed = confirm_destination(ctx, plan, permit, push, direction)?;
    Ok(GitRun {
        writes: true,
        network: true,
        protocols: Some(allowed_protocols(push, confirmed)),
        ..GitRun::default()
    })
}

/// `git push` with nothing the approved call does not name.
pub(crate) const PUSH_OPTIONS: [&str; 7] = [
    // Negotiation runs a second git, for which the URL is a remote's name.
    "-c",
    "push.negotiate=false",
    "push",
    "--porcelain",
    // Submodules are pushed by their own configuration, and signing runs a configured
    // program.
    "--no-recurse-submodules",
    "--no-signed",
    // Only the approved branch, whatever `push.followTags` says.
    "--no-follow-tags",
];

/// Refuse when any configuration defines a group of remotes with the remote's name: git
/// takes that name for the group and would contact its members instead.
fn refuse_remote_group(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    push: &PushDestination,
) -> Result<(), ToolError> {
    let name = &push.remote;
    let key = format!(r"^remotes\.{}$", name.replace('.', r"\."));
    let args = ["config", "--name-only", "--get-regexp", &key];
    let args = args.map(str::to_owned).to_vec();
    match run_privately(ctx, plan, permit, args, push_checks(push)) {
        Ok(_) => Err(ToolError::GitRefused(format!(
            "the git configuration has `remotes.{name}`, a group of remotes that git would \
             contact instead of the remote `{name}`; rename the group, or use a terminal"
        ))),
        // Nothing matched.
        Err(ToolError::ProcessFailed {
            exit_code: Some(1), ..
        }) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Ask git itself where the remote leads, and refuse any other destination than the planned
/// one. Returns whether the destination is confirmed; one that only `.git/config` leaves
/// open (rewrites, several URLs) is not, but the plan binds that file's hash.
fn confirm_destination(
    ctx: &ToolContext,
    plan: &ToolPlan,
    permit: &ExecutionPermit,
    push: &PushDestination,
    direction: Direction,
) -> Result<bool, ToolError> {
    if !push.is_exact() && !push.external {
        return Ok(false);
    }
    let mut args = vec!["remote".to_owned(), "get-url".to_owned()];
    if direction == Direction::Push {
        args.push("--push".to_owned());
    }
    args.extend(["--all".to_owned(), push.remote.clone()]);
    let output = run_privately(ctx, plan, permit, args, push_checks(push))?
        .output
        .stdout;
    let text = String::from_utf8_lossy(&output.bytes);
    let urls: Vec<&str> = text.split_terminator('\n').collect();
    if let (Some(planned), [url]) = (&push.resolved, urls.as_slice())
        && !output.truncated
        && is_destination(url, planned)
    {
        return Ok(true);
    }
    let found: Vec<String> = urls.iter().map(|url| display_url(url)).collect();
    let planned = push
        .resolved
        .as_ref()
        .map_or("an unknown destination", |remote| remote.display.as_str());
    let (verb, to) = match direction {
        Direction::Push => ("push", "to"),
        Direction::Fetch => ("fetch", "from"),
    };
    let hint = if push.external {
        format!(
            "; configuration outside `.git/config` (an include, `.git/commondir`, per-worktree \
             configuration, or a linked worktree) decides it, so set the remote's URL in \
             `.git/config` or {verb} yourself"
        )
    } else {
        String::new()
    };
    Err(ToolError::PlanMismatch(format!(
        "git would {verb} remote `{}` {to} {}, not {to} {planned} as planned{hint}",
        push.remote,
        found.join(", ")
    )))
}

/// Protocols git may use for `push`: the planned one, or any network protocol git
/// speaks itself when the destination is neither exactly known nor `confirmed`. Never a
/// remote helper (`ext::`), and a local repository only when it is the planned
/// destination.
fn allowed_protocols(push: &PushDestination, confirmed: bool) -> &'static str {
    match &push.resolved {
        Some(remote) if remote.exact || confirmed => match remote.transport {
            GitTransport::Https => "https",
            GitTransport::Http => "http:https",
            GitTransport::Ssh => "ssh",
            GitTransport::Git => "git",
            GitTransport::Local => "file",
        },
        _ => "https:http:ssh:git",
    }
}

/// A push to a local path runs that repository's hooks and configured programs outside
/// the sandbox, so it must not be one the workspace supplies.
pub(crate) fn check_destination(
    ctx: &ToolContext,
    push: &PushDestination,
) -> Result<(), ToolError> {
    let Some(remote) = push
        .resolved
        .as_ref()
        .filter(|remote| remote.transport == GitTransport::Local)
    else {
        return Ok(());
    };
    let refuse = |why: &str| {
        Err(ToolError::GitRefused(format!(
            "remote `{}` is the local path `{}`, {why}",
            push.remote, remote.display
        )))
    };
    let path = match remote.display.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file://") => {
            let path = &remote.display[7..];
            if path.contains('%') {
                return refuse("whose percent-encoding is not supported");
            }
            // `file:///C:/repo` names a drive on Windows.
            match path.strip_prefix('/') {
                Some(drive) if cfg!(windows) && drive.get(1..2) == Some(":") => drive,
                _ => path,
            }
        }
        _ => &remote.display,
    };
    // Git tries these spellings of a repository path in turn.
    let found: Vec<_> = ["", ".git", "/.git", ".git/.git"]
        .iter()
        .filter_map(|suffix| fs::canonicalize(ctx.root.root().join(format!("{path}{suffix}"))).ok())
        .collect();
    if found.is_empty() {
        return refuse("which does not exist");
    }
    if found.iter().any(|path| path.starts_with(ctx.root.root())) {
        return refuse(
            "inside the workspace; pushing there would run that repository's hooks outside the \
             sandbox",
        );
    }
    Ok(())
}

pub(crate) struct GitPush {
    descriptor: ToolDescriptor,
}

impl GitPush {
    pub(crate) fn new() -> Result<Self, ToolError> {
        Ok(Self {
            descriptor: descriptor::<PushInput, PushOutput>(
                "git.push",
                1,
                "Push one local branch to the same branch on a configured remote (no force). \
                 Uploads commits to a remote system; requires approval under every profile.",
                RiskProfile {
                    action: Action::GitPush,
                    base_risk: RiskLevel::High,
                    reads_workspace: true,
                    writes_workspace: false,
                    spawns_process: true,
                    network: true,
                    destructive: false,
                    remote_write: true,
                },
                &["repository:read", "network:remote", "process:git"],
            )?,
        })
    }
}

impl Tool for GitPush {
    fn descriptor(&self) -> &ToolDescriptor {
        &self.descriptor
    }

    fn plan(&self, ctx: &ToolContext, input: Value) -> Result<ToolPlan, ToolError> {
        let input: PushInput = parse_input(input)?;
        validate_push(&input)?;
        let root = require_repository(ctx)?;
        let push = push_destination(&ctx.root, &input.remote);
        check_destination(ctx, &push)?;
        let summary = format!("git push {} {}", input.remote, input.branch);
        let facts = PlanFacts {
            paths: vec![root],
            network: Some(NetworkFacts {
                targets: Vec::new(),
                unresolved: vec![format!("git remote `{}`", input.remote)],
            }),
            push: Some(push),
            remote_write: true,
            ..PlanFacts::default()
        };
        ToolPlan::new(
            ctx,
            &self.descriptor,
            PlanParts::new(normalized(&input)?, summary).with_facts(facts),
        )
    }

    fn execute(
        &self,
        ctx: &ToolContext,
        plan: &ToolPlan,
        permit: &ExecutionPermit,
    ) -> Result<ToolOutput, ToolError> {
        let input: PushInput = parse_input(plan.input().clone())?;
        validate_push(&input)?;
        // Git resolves the remote again, so it must still be what was planned.
        let push = push_destination(&ctx.root, &input.remote);
        if plan.facts().push.as_ref() != Some(&push) {
            return Err(ToolError::PlanMismatch(format!(
                "the push destination of remote `{}` changed since it was planned",
                input.remote
            )));
        }
        let options = check_transfer(ctx, plan, permit, &push, Direction::Push)?;
        let mut args = PUSH_OPTIONS.map(str::to_owned).to_vec();
        if input.set_upstream {
            args.push("--set-upstream".to_owned());
        }
        args.push("--end-of-options".to_owned());
        args.push(input.remote.clone());
        args.push(format!("refs/heads/{0}:refs/heads/{0}", input.branch));
        let outcome = run(ctx, plan, permit, args, options, None)?;
        let report: Vec<String> = stdout(&outcome)
            .0
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect();
        let summary = format!("pushed {} to {}", input.branch, input.remote);
        ToolOutput::typed(
            summary,
            &PushOutput {
                remote: input.remote,
                branch: input.branch,
                report,
            },
        )
    }

    fn write_locks(&self, _plan: &ToolPlan) -> Vec<String> {
        vec![REPOSITORY_LOCK.to_owned()]
    }
}
