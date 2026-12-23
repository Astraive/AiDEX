//! Pushing one branch: first what would be sent and where, then exactly that.

use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    Call, Effect, ScmProblem, ScmTool, owned,
    remotes::{TRANSFER_OPTIONS, explain, known_destination, transfer_options, transfer_plan},
    repository::{PUSH_HOOKS, skipped_hooks},
    repository_only,
    switch::check_branch,
};
use crate::{
    ToolContext, ToolError,
    fs::hex,
    git::{
        mutate::{PUSH_OPTIONS, check_transfer, validate_remote},
        remote::{Direction, remote_names},
    },
};

/// Most commits listed in a preview.
const MAX_COMMITS: usize = 50;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewInput {
    /// Local branch (default: the one that is checked out).
    #[serde(default)]
    branch: Option<String>,
    /// Remote (default: what git would use for the branch, then `origin`).
    #[serde(default)]
    remote: Option<String>,
    /// Name of the branch on the remote (default: the same name).
    #[serde(default)]
    remote_branch: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Commit {
    oid: String,
    subject: String,
    author: String,
    /// Unix seconds.
    committed_at: Option<u64>,
}

/// Where a push goes and what it sends.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Preview {
    /// Pass this to `scm.push`, which refuses to push anything else.
    digest: String,
    remote: String,
    /// The remote's address, without credentials.
    url: String,
    branch: String,
    remote_branch: String,
    /// The commit that is sent.
    oid: String,
    /// The commit of the remote's branch as of the last fetch; `null` when the branch
    /// would be new there as far as AiDEX knows.
    remote_oid: Option<String>,
    /// Commits to send, and commits of the remote that are missing here. A remote with
    /// missing commits does not take the push.
    ahead: u32,
    behind: u32,
    /// The latest of the commits to send, at most 50.
    commits: Vec<Commit>,
    /// The push also makes the remote's branch the upstream.
    set_upstream: bool,
    /// Hooks of this repository that do not run.
    skipped_hooks: Vec<String>,
}

fn check_names(input: &PreviewInput) -> Result<(), ToolError> {
    if let Some(branch) = &input.branch {
        check_branch("branch", branch)?;
    }
    if let Some(branch) = &input.remote_branch {
        check_branch("remote_branch", branch)?;
    }
    input.remote.as_deref().map_or(Ok(()), validate_remote)
}

pub(super) fn preview_tool() -> Result<ScmTool<PreviewInput, Preview>, ToolError> {
    ScmTool::new(
        "scm.push_preview",
        "Show where a push of a branch would go and which commits it would send.",
        Effect::read(),
        |ctx, input| {
            check_names(input)?;
            repository_only(ctx, "look at what a push would send")
        },
        |call, input| preview(call, &input),
    )
}

/// One configured value, or `None`.
fn configured(call: &Call<'_>, key: &str) -> Result<Option<String>, ToolError> {
    Ok(call
        .read_optional(owned(&["config", "--get", key]))?
        .map(|value| value.line())
        .filter(|value| !value.is_empty()))
}

/// The remote git pushes `branch` to, or else `origin` or the only one there is.
fn default_remote(call: &Call<'_>, branch: &str) -> Result<String, ToolError> {
    let keys = [
        format!("branch.{branch}.pushRemote"),
        "remote.pushDefault".to_owned(),
        format!("branch.{branch}.remote"),
    ];
    let names = remote_names(&call.ctx.root);
    for key in keys {
        // `.` is this repository itself, and a URL is no remote.
        if let Some(name) = configured(call, &key)?.filter(|name| names.contains(name)) {
            return Ok(name);
        }
    }
    match names.as_slice() {
        [only] => Ok(only.clone()),
        names if names.iter().any(|name| name == "origin") => Ok("origin".to_owned()),
        [] => Err(ScmProblem::RemoteNotFound.with("This repository has no remote to push to.")),
        _ => Err(ScmProblem::RemoteNotFound.with("Choose the remote to push to.")),
    }
}

fn preview(call: &Call<'_>, input: &PreviewInput) -> Result<Preview, ToolError> {
    check_names(input)?;
    let branch = match &input.branch {
        Some(branch) => branch.clone(),
        None => call
            .read_optional(owned(&["symbolic-ref", "--quiet", "HEAD"]))?
            .and_then(|name| Some(name.line().strip_prefix("refs/heads/")?.to_owned()))
            .ok_or_else(|| {
                ScmProblem::DetachedHead.with("No branch is checked out. Choose a branch to push.")
            })?,
    };
    let oid = call.commit_id(&format!("refs/heads/{branch}"))?;
    let oid = oid.ok_or_else(|| {
        ScmProblem::BranchNotFound.with(format!("There is no branch `{branch}` with commits."))
    })?;
    let remote = match &input.remote {
        Some(remote) => remote.clone(),
        None => default_remote(call, &branch)?,
    };
    let (_, url) = known_destination(call.ctx, &remote, Direction::Push)?;
    let remote_branch = input
        .remote_branch
        .clone()
        .unwrap_or_else(|| branch.clone());
    let known = format!("refs/remotes/{remote}/{remote_branch}");
    let remote_oid = call.commit_id(&known)?;
    // For a branch that is new there, what no branch of the remote has.
    let (missing, unseen) = match &remote_oid {
        Some(there) => (format!("{there}..{oid}"), Vec::new()),
        None => (
            oid.clone(),
            owned(&["--not", &format!("--remotes={remote}")]),
        ),
    };
    let ahead = count(call, &missing, &unseen)?;
    let behind = match &remote_oid {
        Some(there) => count(call, &format!("{oid}..{there}"), &[])?,
        None => 0,
    };
    let set_upstream = configured(call, &format!("branch.{branch}.merge"))?.is_none();
    let mut hash = Sha256::new();
    for part in [
        "aidex-push-v1",
        &remote,
        &url,
        &branch,
        &remote_branch,
        &oid,
        remote_oid.as_deref().unwrap_or_default(),
        if set_upstream { "upstream" } else { "" },
    ] {
        hash.update(part);
        hash.update(b"\0");
    }
    Ok(Preview {
        digest: hex(&hash.finalize()),
        commits: commits(call, &missing, &unseen)?,
        remote,
        url,
        branch,
        remote_branch,
        oid,
        remote_oid,
        ahead,
        behind,
        set_upstream,
        skipped_hooks: skipped_hooks(call.ctx, &PUSH_HOOKS),
    })
}

fn count(call: &Call<'_>, range: &str, unseen: &[String]) -> Result<u32, ToolError> {
    let mut args = owned(&["rev-list", "--count", range]);
    args.extend(unseen.iter().cloned());
    Ok(call.read(args)?.line().parse().unwrap_or(0))
}

fn commits(call: &Call<'_>, range: &str, unseen: &[String]) -> Result<Vec<Commit>, ToolError> {
    let mut args = owned(&[
        "rev-list",
        &format!("--max-count={MAX_COMMITS}"),
        "--no-commit-header",
        "--format=%H%x00%an%x00%ct%x00%s",
        range,
    ]);
    args.extend(unseen.iter().cloned());
    let output = call.read(args)?;
    Ok(String::from_utf8_lossy(&output.bytes)
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(4, '\0');
            Some(Commit {
                oid: fields.next()?.to_owned(),
                author: fields.next()?.to_owned(),
                committed_at: fields.next()?.parse().ok(),
                subject: fields.next()?.to_owned(),
            })
        })
        .collect())
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PushInput {
    /// The names and the digest `scm.push_preview` answered with.
    branch: String,
    remote: String,
    remote_branch: String,
    digest: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PushOutput {
    remote: String,
    url: String,
    branch: String,
    remote_branch: String,
    /// The commit the remote's branch is at now.
    oid: String,
    /// The branch follows the remote's branch from now on.
    upstream_set: bool,
}

pub(super) fn push_tool() -> Result<ScmTool<PushInput, PushOutput>, ToolError> {
    ScmTool::new(
        "scm.push",
        "Push one branch as previewed. Never overwrites commits of the remote.",
        Effect::network(Action::GitPush),
        plan_push,
        push,
    )
}

fn plan_push(ctx: &ToolContext, input: &PushInput) -> Result<super::Planned, ToolError> {
    check_branch("branch", &input.branch)?;
    check_branch("remote_branch", &input.remote_branch)?;
    transfer_plan(
        ctx,
        &input.remote,
        None,
        Direction::Push,
        format!(
            "push {} to {} on {}",
            input.branch, input.remote_branch, input.remote
        ),
    )
}

fn push(call: &Call<'_>, input: PushInput) -> Result<PushOutput, ToolError> {
    let wanted = PreviewInput {
        branch: Some(input.branch),
        remote: Some(input.remote),
        remote_branch: Some(input.remote_branch),
    };
    let now = preview(call, &wanted)?;
    if now.digest != input.digest {
        return Err(ScmProblem::Stale.with(
            "The branch or the remote is different now. Nothing was pushed; look again first.",
        ));
    }
    if now.remote_oid.as_ref() == Some(&now.oid) && !now.set_upstream {
        return Err(ScmProblem::NothingToPush.with(format!(
            "`{}` already has every commit of `{}`.",
            now.remote, now.branch
        )));
    }
    let (destination, _) = known_destination(call.ctx, &now.remote, Direction::Push)?;
    if call.plan.facts().push.as_ref() != Some(&destination) {
        return Err(ToolError::PlanMismatch(format!(
            "remote `{}` was changed since the push was planned",
            now.remote
        )));
    }
    let checked = check_transfer(
        call.ctx,
        call.plan,
        call.permit,
        &destination,
        Direction::Push,
    )?;
    let mut args = owned(&TRANSFER_OPTIONS);
    args.extend(owned(&PUSH_OPTIONS));
    // The commit instead of the branch, which may move while this runs.
    args.extend(owned(&[
        "--end-of-options",
        &now.remote,
        &format!("{}:refs/heads/{}", now.oid, now.remote_branch),
    ]));
    call.git(args, transfer_options(checked))
        .map_err(|error| explain(error, &now.remote))?;
    // The commits are there whether or not this works, so it is no reason to fail.
    let upstream_set = now.set_upstream && follow(call, &now).is_ok();
    Ok(PushOutput {
        remote: now.remote,
        url: now.url,
        branch: now.branch,
        remote_branch: now.remote_branch,
        oid: now.oid,
        upstream_set,
    })
}

/// Make the pushed branch the upstream, as `git push --set-upstream` does.
fn follow(call: &Call<'_>, pushed: &Preview) -> Result<(), ToolError> {
    let branch = &pushed.branch;
    let merge = format!("refs/heads/{}", pushed.remote_branch);
    for (key, value) in [("remote", &pushed.remote), ("merge", &merge)] {
        let key = format!("branch.{branch}.{key}");
        call.write(owned(&["config", "--local", &key, value]), None)?;
    }
    Ok(())
}
