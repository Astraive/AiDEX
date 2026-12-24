//! Fetching from a remote.

use std::collections::BTreeMap;

use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Call, Effect, ScmTool, is_object_id, owned,
    remotes::{TRANSFER_OPTIONS, explain, known_destination, transfer_options, transfer_plan},
};
use crate::{
    ToolError,
    git::{mutate::check_transfer, remote::Direction},
};

/// Most changed branches named in a result.
const MAX_UPDATES: usize = 500;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FetchInput {
    /// Name of the remote.
    remote: String,
    /// The `fetch_url` that `scm.branches` showed for it; refused as
    /// `destination_changed` when the remote leads elsewhere by now.
    url: String,
}

/// A branch of the remote that is at another commit than before.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    /// `origin/main`.
    name: String,
    /// `null` when the branch is new.
    before: Option<String>,
    /// `null` when the branch is gone.
    after: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FetchOutput {
    remote: String,
    url: String,
    /// The branches that changed (at most 500 of them).
    updated: Vec<Update>,
    total: u32,
}

pub(super) fn fetch_tool() -> Result<ScmTool<FetchInput, FetchOutput>, ToolError> {
    ScmTool::new(
        "scm.fetch",
        "Download the commits of a remote. Local branches and files do not change.",
        Effect::network(Action::GitPull),
        |ctx, input| {
            transfer_plan(
                ctx,
                &input.remote,
                Some(&input.url),
                Direction::Fetch,
                format!("fetch from {}", input.remote),
            )
        },
        fetch,
    )
}

fn fetch(call: &Call<'_>, input: FetchInput) -> Result<FetchOutput, ToolError> {
    let remote = &input.remote;
    let (destination, url) = known_destination(call.ctx, remote, Direction::Fetch)?;
    if call.plan.facts().push.as_ref() != Some(&destination) {
        return Err(ToolError::PlanMismatch(format!(
            "remote `{remote}` was changed since the fetch was planned"
        )));
    }
    let checked = check_transfer(
        call.ctx,
        call.plan,
        call.permit,
        &destination,
        Direction::Fetch,
    )?;
    refuse_local_targets(call, remote)?;
    let before = tracked(call)?;
    let mut args = owned(&TRANSFER_OPTIONS);
    args.extend(owned(&[
        "fetch",
        "--quiet",
        "--no-recurse-submodules",
        "--no-prune-tags",
        "--no-auto-maintenance",
        "--no-write-commit-graph",
        "--end-of-options",
        remote,
    ]));
    call.git(args, transfer_options(checked))
        .map_err(|error| explain(error, remote))?;
    let mut after = tracked(call)?;
    let mut updated = Vec::new();
    for (name, old) in before {
        let new = after.remove(&name);
        if new.as_ref() != Some(&old) {
            updated.push(Update {
                name,
                before: Some(old),
                after: new,
            });
        }
    }
    updated.extend(after.into_iter().map(|(name, new)| Update {
        name,
        before: None,
        after: Some(new),
    }));
    let total = u32::try_from(updated.len()).unwrap_or(u32::MAX);
    updated.truncate(MAX_UPDATES);
    Ok(FetchOutput {
        url,
        updated,
        total,
        remote: input.remote,
    })
}

/// The commit of every branch AiDEX knows of a remote. All remotes, because the
/// configuration decides under which name a fetch keeps the branches.
fn tracked(call: &Call<'_>) -> Result<BTreeMap<String, String>, ToolError> {
    let output = call.read(owned(&[
        "for-each-ref",
        "--format=%(refname:lstrip=2)%00%(objectname)%00%(symref)",
        "refs/remotes/",
    ]))?;
    Ok(String::from_utf8_lossy(&output.bytes)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let (name, oid) = (fields.next()?, fields.next()?);
            (fields.next() == Some("")).then(|| (name.to_owned(), oid.to_owned()))
        })
        .collect())
}

/// Refuse a remote whose configuration has a fetch move something else than the copies
/// of its branches and tags, or ask for a commit by its id. Such a fetch needs no list of
/// branches, so git goes on with a server that answers in version 2 of the protocol (see
/// [`TRANSFER_OPTIONS`]).
fn refuse_local_targets(call: &Call<'_>, remote: &str) -> Result<(), ToolError> {
    let key = format!("remote.{remote}.fetch");
    let Some(output) = call.read_optional(owned(&["config", "--null", "--get-all", &key]))? else {
        return Ok(());
    };
    let refspecs = String::from_utf8_lossy(&output.bytes);
    let own = |refspec: &str| {
        refspec.split_once(':').is_none_or(|(_, target)| {
            target.is_empty()
                || target.starts_with("refs/remotes/")
                || target.starts_with("refs/tags/")
        })
    };
    let names_commit = |refspec: &&str| {
        let source = refspec.split(':').next().unwrap_or_default();
        is_object_id(source.trim_start_matches('+'))
    };
    if let Some(refspec) = refspecs.split_terminator('\0').find(names_commit) {
        return Err(ToolError::GitRefused(format!(
            "this repository sets `{key}` to `{refspec}`, a single commit instead of branches; \
             fetch in a terminal instead"
        )));
    }
    match refspecs.split_terminator('\0').find(|it| !own(it)) {
        Some(refspec) => Err(ToolError::GitRefused(format!(
            "this repository sets `{key}` to `{refspec}`, so a fetch would change more than the \
             copies of the remote's branches; fetch in a terminal instead"
        ))),
        None => Ok(()),
    }
}
