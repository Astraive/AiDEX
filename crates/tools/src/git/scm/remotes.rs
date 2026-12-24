//! What fetching and pushing share: a destination the client has seen, and what git's
//! failures mean.

use super::{NETWORK_TIMEOUT, Planned, ScmProblem};
use crate::{
    NetworkFacts, PlanFacts, PushDestination, ToolContext, ToolError,
    git::{
        GitRun,
        mutate::{check_destination, validate_remote},
        remote::{Direction, destination, remote_names},
        require_repository,
    },
};

/// Options of every transfer: no background maintenance, no download from addresses the
/// remote names, and an end to a connection that has stalled.
pub(super) const TRANSFER_OPTIONS: [&str; 12] = [
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
    "-c",
    "transfer.bundleURI=false",
    // A server that speaks version 2 can answer with addresses of packs to download, which
    // git follows even when it did not ask for them.
    "-c",
    "protocol.version=0",
    "-c",
    "http.lowSpeedLimit=1000",
    "-c",
    "http.lowSpeedTime=60",
];

/// Where `remote` leads, refused unless the repository's settings leave no doubt.
pub(super) fn known_destination(
    ctx: &ToolContext,
    remote: &str,
    direction: Direction,
) -> Result<(PushDestination, String), ToolError> {
    validate_remote(remote)?;
    if !remote_names(&ctx.root).iter().any(|name| name == remote) {
        return Err(ScmProblem::RemoteNotFound
            .with(format!("There is no remote `{remote}` in `.git/config`.")));
    }
    let found = destination(&ctx.root, remote, direction);
    let url = found
        .resolved
        .as_ref()
        .filter(|remote| remote.exact)
        .map(|remote| remote.display.clone())
        .ok_or_else(|| {
            ScmProblem::UnclearDestination.with(format!(
                "This repository's git settings (a rewritten or second URL, a proxy, an included \
                 file, or a linked worktree) leave open where `{remote}` leads. Use a terminal \
                 for this remote, or give it one plain URL in `.git/config`."
            ))
        })?;
    Ok((found, url))
}

/// The plan of a call that contacts `remote`, at the `url` the client was shown.
pub(super) fn transfer_plan(
    ctx: &ToolContext,
    remote: &str,
    url: Option<&str>,
    direction: Direction,
    summary: String,
) -> Result<Planned, ToolError> {
    let root = require_repository(ctx)?;
    let (push, found) = known_destination(ctx, remote, direction)?;
    if url.is_some_and(|url| url != found) {
        return Err(ScmProblem::DestinationChanged.with(format!(
            "`{remote}` leads to {found} now. Check that this is right, then try again."
        )));
    }
    check_destination(ctx, &push)?;
    Ok(Planned {
        facts: PlanFacts {
            paths: vec![root],
            network: Some(NetworkFacts {
                targets: Vec::new(),
                unresolved: vec![format!("git remote `{remote}`")],
            }),
            push: Some(push),
            remote_write: direction == Direction::Push,
            ..PlanFacts::default()
        },
        summary: format!("{summary} ({found})"),
    })
}

/// How a transfer runs once its checks passed.
pub(super) fn transfer_options(checked: GitRun) -> GitRun {
    GitRun {
        private: true,
        timeout: Some(NETWORK_TIMEOUT),
        ..checked
    }
}

/// What git's message about a failed transfer means to the user.
pub(super) fn explain(error: ToolError, remote: &str) -> ToolError {
    let stderr = match &error {
        ToolError::ProcessFailed { stderr, .. } => stderr,
        _ => return error,
    };
    let says = |phrases: &[&str]| phrases.iter().any(|phrase| stderr.contains(phrase));
    if says(&[
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "terminal prompts disabled",
        "Permission denied (",
        "Host key verification failed",
        "returned error: 401",
        "returned error: 403",
    ]) {
        return ScmProblem::SignInRequired.with(format!(
            "`{remote}` did not accept a sign-in. Save an access token for its address in \
             Settings, or use a terminal.\n{stderr}"
        ));
    }
    if ["301", "302", "303", "307", "308"]
        .iter()
        .any(|status| stderr.contains(&format!("returned error: {status}")))
    {
        return ScmProblem::UnclearDestination.with(format!(
            "The server of `{remote}` sends git on to another address. Give the remote the \
             address its website shows, or use a terminal.\n{stderr}"
        ));
    }
    if says(&["failed to push some refs"]) {
        let why = if says(&[
            "fetch first",
            "non-fast-forward",
            "contains work",
            "is behind",
        ]) {
            "It has commits this branch does not have. Fetch and merge them first."
        } else {
            "It refused the change."
        };
        return ScmProblem::PushRejected
            .with(format!("`{remote}` did not take the push. {why}\n{stderr}"));
    }
    if says(&[
        "unable to access",
        "Could not read from remote repository",
        "Could not resolve host",
        "unable to connect",
        "Repository not found",
        "does not appear to be a git repository",
        "early EOF",
        "the remote end hung up",
    ]) {
        return ScmProblem::RemoteUnreachable
            .with(format!("`{remote}` could not be reached.\n{stderr}"));
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(stderr: &str) -> &'static str {
        let error = ToolError::ProcessFailed {
            program: "git".into(),
            exit_code: Some(128),
            stderr: stderr.into(),
        };
        explain(error, "origin").reason()
    }

    #[test]
    fn failures_of_git_have_a_reason() {
        for (stderr, expected) in [
            (
                "fatal: could not read Username for 'https://x': terminal prompts disabled",
                "sign_in_required",
            ),
            (
                "git@x: Permission denied (publickey).\nfatal: Could not read from remote repository.",
                "sign_in_required",
            ),
            (
                "fatal: unable to access 'https://x/': Could not resolve host: x",
                "remote_unreachable",
            ),
            (
                "fatal: unable to access 'http://x/': The requested URL returned error: 301",
                "unclear_destination",
            ),
            ("error: failed to push some refs to 'x'", "push_rejected"),
        ] {
            assert_eq!(reason(stderr), expected, "{stderr}");
        }
        assert_ne!(reason("fatal: something else"), "remote_unreachable");
    }
}
