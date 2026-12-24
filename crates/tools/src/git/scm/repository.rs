//! What the repository's own files say, read without running git: an unfinished merge or
//! rebase, and the hooks AiDEX leaves out.

use std::fs;

use aidex_workspace::Access;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{ToolContext, fs::parse_path, git::remote};

/// An operation git has started and not finished.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

impl Operation {
    pub(super) fn describe(self) -> &'static str {
        match self {
            Self::Merge => "a merge",
            Self::Rebase => "a rebase",
            Self::CherryPick => "a cherry-pick",
            Self::Revert => "a revert",
            Self::Bisect => "a bisect",
        }
    }

    pub(super) fn in_progress(ctx: &ToolContext) -> Option<Self> {
        let git = ctx.root.root().join(".git");
        [
            ("rebase-merge", Self::Rebase),
            ("rebase-apply", Self::Rebase),
            ("MERGE_HEAD", Self::Merge),
            ("CHERRY_PICK_HEAD", Self::CherryPick),
            ("REVERT_HEAD", Self::Revert),
            ("BISECT_LOG", Self::Bisect),
        ]
        .into_iter()
        .find(|(name, _)| fs::symlink_metadata(git.join(name)).is_ok())
        .map(|(_, operation)| operation)
    }
}

/// Whether git has a message ready for the next commit, from a squashed merge or a change
/// that was picked without committing it. `git commit` clears it away.
pub(super) fn has_message(ctx: &ToolContext) -> bool {
    let git = ctx.root.root().join(".git");
    ["MERGE_MSG", "SQUASH_MSG"]
        .iter()
        .any(|name| fs::symlink_metadata(git.join(name)).is_ok())
}

/// Whether the untracked folder `path` is another repository. Git lists both alike when it
/// does not look into folders.
pub(super) fn is_repository(ctx: &ToolContext, path: &str) -> bool {
    let git = ctx.root.root().join(path).join(".git");
    fs::symlink_metadata(&git)
        .is_ok_and(|found| found.is_file() || fs::symlink_metadata(git.join("HEAD")).is_ok())
}

/// Hooks git would run for a commit.
pub(super) const COMMIT_HOOKS: [&str; 5] = [
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
];
/// Hooks git would run for a push.
pub(super) const PUSH_HOOKS: [&str; 1] = ["pre-push"];

/// Which of `names` this repository has. AiDEX never runs them, so clients say that they
/// were left out. A hooks directory outside the workspace is reported as
/// `core.hooksPath`, without looking into it.
pub(super) fn skipped_hooks(ctx: &ToolContext, names: &[&str]) -> Vec<String> {
    let configured = remote::hooks_path(&ctx.root);
    let directory = match configured.as_deref() {
        None => ctx.root.root().join(".git/hooks"),
        Some(path) => {
            let inside = parse_path("core.hooksPath", path.trim_end_matches('/'))
                .ok()
                .and_then(|path| ctx.root.resolve(&path, Access::Read).ok());
            match inside {
                Some(directory) => directory,
                None => return vec!["core.hooksPath".to_owned()],
            }
        }
    };
    names
        .iter()
        .filter(|name| fs::metadata(directory.join(name)).is_ok_and(|hook| runs(&hook)))
        .map(|name| (*name).to_owned())
        .collect()
}

#[cfg(unix)]
fn runs(hook: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    hook.is_file() && hook.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn runs(hook: &fs::Metadata) -> bool {
    hook.is_file()
}
