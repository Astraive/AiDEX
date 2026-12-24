//! Branches and remotes as the repository lists them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Call, Effect, Page, ScmTool, label, owned, page, repository_only};
use crate::{
    ToolError,
    git::remote::{Direction, destination, remote_names},
};

/// Most remotes listed.
const MAX_REMOTES: usize = 50;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListInput {
    /// Also list the branches of remotes, as of the last fetch.
    #[serde(default)]
    remote: bool,
    #[serde(default)]
    offset: u32,
    /// Most branches to return (default 500, at most 2000).
    #[serde(default)]
    limit: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Branch {
    /// `main`, or `origin/main` for a branch of a remote.
    name: String,
    remote: bool,
    current: bool,
    oid: String,
    /// Subject and time (Unix seconds) of its last commit.
    subject: String,
    committed_at: Option<u64>,
    upstream: Option<String>,
    ahead: Option<u32>,
    behind: Option<u32>,
    /// The upstream branch no longer exists.
    upstream_gone: bool,
}

/// A remote and where it leads, without credentials.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Remote {
    name: String,
    /// Where a fetch goes; `null` when the repository's settings leave that open, and
    /// `scm.fetch` then refuses.
    fetch_url: Option<String>,
    /// Where a push goes; `null` like `fetch_url`.
    push_url: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListOutput {
    current: Option<String>,
    /// The branch others are compared with by default.
    default_base: Option<String>,
    /// Latest commit first.
    branches: Vec<Branch>,
    offset: u32,
    total: u32,
    next_offset: Option<u32>,
    truncated: bool,
    remotes: Vec<Remote>,
}

const FORMAT: &str = "--format=%(refname)%00%(HEAD)%00%(objectname)%00%(symref)%00%(upstream)%00\
                      %(upstream:track,nobracket)%00%(committerdate:unix)%00%(contents:subject)";

pub(super) fn list_tool() -> Result<ScmTool<ListInput, ListOutput>, ToolError> {
    ScmTool::new(
        "scm.branches",
        "List the branches and remotes of the repository.",
        Effect::read(),
        |ctx, _| repository_only(ctx, "list the branches"),
        |call, input| {
            let mut args = owned(&[
                "for-each-ref",
                "--sort=-committerdate",
                FORMAT,
                "refs/heads",
            ]);
            if input.remote {
                args.push("refs/remotes".to_owned());
            }
            let output = call.read(args)?;
            let text = String::from_utf8_lossy(&output.bytes);
            let mut lines: Vec<&str> = text.split('\n').collect();
            // Empty, or cut short.
            lines.pop();
            let branches: Vec<Branch> = lines.iter().filter_map(|line| parse(line)).collect();
            let Page {
                items,
                offset,
                total,
                next_offset,
            } = page(&branches, input.offset, input.limit, Clone::clone);
            Ok(ListOutput {
                current: branches
                    .iter()
                    .find(|branch| branch.current)
                    .map(|branch| branch.name.clone()),
                default_base: default_base(call)?.map(|(name, _)| name),
                branches: items,
                offset,
                total,
                next_offset,
                truncated: output.truncated,
                remotes: remotes(call),
            })
        },
    )
}

fn parse(line: &str) -> Option<Branch> {
    let fields: Vec<&str> = line.split('\0').collect();
    let [refname, head, oid, symref, upstream, track, time, subject] = fields[..] else {
        return None;
    };
    let (name, remote) = match refname.strip_prefix("refs/heads/") {
        Some(name) => (name, false),
        // `origin/HEAD` is another name for a branch that is listed itself.
        None if !symref.is_empty() => return None,
        None => (refname.strip_prefix("refs/remotes/")?, true),
    };
    let count = |word: &str| {
        track
            .split(',')
            .find_map(|part| part.trim().strip_prefix(word)?.trim().parse().ok())
    };
    let gone = track.trim() == "gone";
    let tracked = !upstream.is_empty() && !gone;
    Some(Branch {
        name: name.to_owned(),
        remote,
        current: head == "*",
        oid: oid.to_owned(),
        subject: label(subject),
        committed_at: time.parse().ok(),
        upstream: (!upstream.is_empty()).then(|| {
            ["refs/remotes/", "refs/heads/"]
                .iter()
                .find_map(|prefix| upstream.strip_prefix(prefix))
                .unwrap_or(upstream)
                .to_owned()
        }),
        ahead: count("ahead").or(tracked.then_some(0)),
        behind: count("behind").or(tracked.then_some(0)),
        upstream_gone: gone,
    })
}

fn remotes(call: &Call<'_>) -> Vec<Remote> {
    let root = &call.ctx.root;
    let url = |name: &str, direction| {
        destination(root, name, direction)
            .resolved
            .filter(|remote| remote.exact)
            .map(|remote| remote.display)
    };
    remote_names(root)
        .into_iter()
        .take(MAX_REMOTES)
        .map(|name| Remote {
            fetch_url: url(&name, Direction::Fetch),
            push_url: url(&name, Direction::Push),
            name,
        })
        .collect()
}

/// The branch a branch's work is compared with, and its commit: the main branch of the
/// remote `origin`, or else a local one. Never the current branch.
pub(super) fn default_base(call: &Call<'_>) -> Result<Option<(String, String)>, ToolError> {
    let output = call.read(owned(&[
        "for-each-ref",
        "--format=%(refname)%00%(HEAD)%00%(symref)%00%(objectname)",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
        "refs/remotes/origin/master",
        "refs/heads/main",
        "refs/heads/master",
    ]))?;
    let text = String::from_utf8_lossy(&output.bytes);
    let refs: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split('\0').collect())
        .filter(|fields: &Vec<&str>| fields.len() == 4 && fields[1] != "*")
        .collect();
    let find = |name: &str| refs.iter().find(|fields| fields[0] == name);
    let short = |name: &str| {
        ["refs/remotes/", "refs/heads/"]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix))
            .unwrap_or(name)
            .to_owned()
    };
    if let Some(head) = find("refs/remotes/origin/HEAD").filter(|fields| !fields[2].is_empty()) {
        return Ok(Some((short(head[2]), head[3].to_owned())));
    }
    Ok([
        "refs/remotes/origin/main",
        "refs/remotes/origin/master",
        "refs/heads/main",
        "refs/heads/master",
    ]
    .into_iter()
    .find_map(find)
    .map(|fields| (short(fields[0]), fields[3].to_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_line_becomes_a_branch() {
        let line = "refs/heads/feat\0*\0abc\0\0refs/remotes/origin/feat\0ahead 2, behind 1\0\
                    1700000000\0add it";
        let branch = parse(line).unwrap();
        assert!(branch.current && !branch.remote);
        assert_eq!(branch.upstream.as_deref(), Some("origin/feat"));
        assert_eq!((branch.ahead, branch.behind), (Some(2), Some(1)));
        assert_eq!(branch.committed_at, Some(1_700_000_000));
        let gone = parse("refs/heads/old\0 \0abc\0\0refs/remotes/origin/old\0gone\09\0x").unwrap();
        assert!(gone.upstream_gone && gone.ahead.is_none());
        let level = parse("refs/heads/m\0 \0abc\0\0refs/remotes/origin/m\0\09\0x").unwrap();
        assert_eq!((level.ahead, level.behind), (Some(0), Some(0)));
        assert!(
            parse("refs/remotes/origin/HEAD\0 \0abc\0refs/remotes/origin/m\0\0\09\0x").is_none()
        );
    }
}
