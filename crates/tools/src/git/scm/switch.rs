//! Switching to a branch and creating one.

use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Call, Effect, RepositoryState, ScmProblem, ScmTool, check_commitish, label, owned,
    repository::Operation,
    repository_only,
    snapshot::{EntryState, Snapshot, Untracked},
};
use crate::{InputError, ToolError};

/// Longest branch name accepted.
const MAX_BRANCH_BYTES: usize = 200;

/// Branch names as git accepts them, characters of any script included.
pub(super) fn check_branch(field: &str, name: &str) -> Result<(), ToolError> {
    let part = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock");
    let valid = name.len() <= MAX_BRANCH_BYTES
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !matches!(name, "@" | "HEAD")
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(|ch: char| ch.is_ascii_control() || " ~^:?*[\\\u{fffd}".contains(ch))
        && name.split('/').all(part);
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

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SwitchInput {
    expected: RepositoryState,
    /// An existing local branch.
    branch: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SwitchOutput {
    state: RepositoryState,
    /// The branch that was checked out before.
    previous: Option<String>,
}

pub(super) fn switch_tool() -> Result<ScmTool<SwitchInput, SwitchOutput>, ToolError> {
    ScmTool::new(
        "scm.switch",
        "Check out another local branch; refused while files have changes.",
        Effect::change(Action::GitBranch),
        |ctx, input| {
            check_branch("branch", &input.branch)?;
            repository_only(ctx, format!("switch to the branch {}", input.branch))
        },
        |call, input| {
            check_branch("branch", &input.branch)?;
            let before = Snapshot::expect(call, &input.expected, Untracked::None)?;
            let name = &input.branch;
            if call.commit_id(&format!("refs/heads/{name}"))?.is_none() {
                return Err(
                    ScmProblem::BranchNotFound.with(format!("There is no branch `{name}`."))
                );
            }
            can_leave(call, &before)?;
            switch(call, &[name])?;
            Ok(SwitchOutput {
                state: Snapshot::read(call, Untracked::None)?.state,
                previous: before.state.branch,
            })
        },
    )
}

/// Refuse to check out another branch, even at the same commit, in the middle of a merge or
/// similar.
fn can_switch(call: &Call<'_>, snapshot: &Snapshot) -> Result<(), ToolError> {
    if let Some(operation) = Operation::in_progress(call.ctx) {
        return Err(ScmProblem::OperationInProgress.with(format!(
            "Finish or abort {} before switching.",
            operation.describe()
        )));
    }
    snapshot.refuse_conflicts()
}

/// Refuse to replace the files of the working tree while that could lose or mix up work.
fn can_leave(call: &Call<'_>, snapshot: &Snapshot) -> Result<(), ToolError> {
    can_switch(call, snapshot)?;
    let changed = snapshot
        .entries
        .iter()
        .filter(|entry| entry.kind != EntryState::Untracked)
        .count();
    if changed > 0 {
        return Err(ScmProblem::UncommittedChanges.with(format!(
            "{changed} changed file(s) are not committed. Commit or undo the changes first."
        )));
    }
    // Commits made without a branch are lost from sight once another one is checked out.
    if let (None, Some(head)) = (&snapshot.state.branch, &snapshot.state.head) {
        let kept = call.read(owned(&[
            "for-each-ref",
            "--count=1",
            &format!("--contains={head}"),
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ]))?;
        if kept.line().is_empty() {
            return Err(ScmProblem::CommitsWithoutBranch.with(
                "The current commits belong to no branch. Create a branch to keep them first.",
            ));
        }
    }
    Ok(())
}

fn switch(call: &Call<'_>, args: &[&str]) -> Result<(), ToolError> {
    // Git replaces ignored files without a word unless told not to.
    let mut full = owned(&[
        "switch",
        "--quiet",
        "--no-guess",
        "--no-progress",
        "--no-recurse-submodules",
        "--no-overwrite-ignore",
    ]);
    full.extend(owned(args));
    call.write(full, None).map_err(|error| {
        let ToolError::ProcessFailed { stderr, .. } = &error else {
            return error;
        };
        let says = |phrases: [&str; 2]| phrases.iter().any(|phrase| stderr.contains(phrase));
        if says(["would be overwritten", "would lose"]) {
            ScmProblem::WouldOverwrite.with(format!(
                "The other branch would replace files here that are not committed. Move them \
                 away first{}.",
                named(stderr)
            ))
        } else if says(["already used by worktree", "already checked out at"]) {
            ScmProblem::BranchInUse
                .with("Another working tree of this repository has this branch checked out.")
        } else {
            error
        }
    })
}

/// Most names in the message of a refusal.
const MAX_NAMES: usize = 3;

/// The files git names in `stderr`, each on a line that starts with a tab, as the end of a
/// sentence. Status leaves ignored ones out, so a message has to say which they are.
fn named(stderr: &str) -> String {
    let mut files = stderr.lines().filter_map(|line| line.strip_prefix('\t'));
    let names = files.by_ref().take(MAX_NAMES);
    let names: Vec<_> = names.map(|name| format!("`{}`", label(name))).collect();
    if names.is_empty() {
        return String::new();
    }
    let more = files.next().map_or("", |_| " and more");
    format!(": {}{more}", names.join(", "))
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateInput {
    expected: RepositoryState,
    name: String,
    /// Commit or branch to start from (default: the current commit); a name that is both a
    /// branch and a tag means the branch. Starting `topic` from
    /// `origin/topic` also makes that its upstream; no other start does, so that work is
    /// not pushed onto the branch it started from.
    #[serde(default)]
    start: Option<String>,
    /// Check the branch out (default true). Without `start` the changed files come along.
    #[serde(default = "yes")]
    switch: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateOutput {
    state: RepositoryState,
    branch: String,
    /// The commit it starts at; `null` before the first commit.
    oid: Option<String>,
}

fn check_create(input: &CreateInput) -> Result<(), ToolError> {
    check_branch("name", &input.name)?;
    input
        .start
        .as_ref()
        .map_or(Ok(()), |start| check_commitish("start", start))
}

pub(super) fn create_tool() -> Result<ScmTool<CreateInput, CreateOutput>, ToolError> {
    ScmTool::new(
        "scm.create_branch",
        "Create a branch and, by default, check it out.",
        Effect::change(Action::GitBranch),
        |ctx, input| {
            check_create(input)?;
            repository_only(ctx, format!("create the branch {}", input.name))
        },
        create,
    )
}

fn create(call: &Call<'_>, input: CreateInput) -> Result<CreateOutput, ToolError> {
    check_create(&input)?;
    let name = &input.name;
    let snapshot = Snapshot::expect(call, &input.expected, Untracked::None)?;
    if call.commit_id(&format!("refs/heads/{name}"))?.is_some() {
        return Err(ScmProblem::BranchExists.with(format!("The branch `{name}` already exists.")));
    }
    let head = snapshot.state.head.clone();
    let (oid, tracked) = match &input.start {
        None => (head.clone(), None),
        Some(start) => {
            let found = call.named_commit(start)?.ok_or_else(|| {
                ScmProblem::RevisionNotFound
                    .with(format!("There is no commit or branch `{start}`."))
            })?;
            let namesake = |branch: &String| {
                let remote = branch.strip_prefix("refs/remotes/");
                remote.and_then(|it| it.split_once('/')).map(|it| it.1) == Some(name)
            };
            (Some(found.oid), found.branch.filter(namesake))
        }
    };
    // The exact commit, or the full name of the branch to follow.
    let start = tracked.as_deref().or(oid.as_deref());
    let track = if tracked.is_some() {
        "--track"
    } else {
        "--no-track"
    };
    let in_the_way = |error| match error {
        ToolError::ProcessFailed { stderr, .. } if stderr.contains("; cannot create ") => {
            ScmProblem::BranchExists.with(format!(
                "The name of another branch is in the way of `{name}`. Choose another name."
            ))
        }
        other => other,
    };
    if input.switch {
        if oid == head {
            can_switch(call, &snapshot)?;
        } else {
            can_leave(call, &snapshot)?;
        }
        let mut args = vec!["--create", name, track];
        args.extend(start);
        switch(call, &args).map_err(in_the_way)?;
    } else {
        let Some(start) = start else {
            return Err(ScmProblem::RevisionNotFound
                .with("There are no commits yet, so a branch has nothing to start from."));
        };
        call.write(owned(&["branch", track, name, start]), None)
            .map_err(in_the_way)?;
    }
    Ok(CreateOutput {
        state: Snapshot::read(call, Untracked::None)?.state,
        branch: input.name,
        oid,
    })
}

#[cfg(test)]
mod tests {
    use super::{check_branch, named};

    #[test]
    fn a_refusal_names_a_few_files() {
        assert_eq!(named("error: x would be overwritten"), "");
        assert_eq!(named("error:\n\t.env\nAborting"), ": `.env`");
        assert_eq!(
            named("error:\n\ta\n\tb c\n\td\n\te\nAborting"),
            ": `a`, `b c`, `d` and more"
        );
    }

    #[test]
    fn branch_names_follow_the_rules_of_git() {
        for good in [
            "main",
            "feature/x-1",
            "release_2.0",
            "größe",
            "修正/一",
            "語\u{3000}",
        ] {
            assert!(check_branch("branch", good).is_ok(), "{good}");
        }
        for bad in [
            "", "-f", "a..b", "x.lock", "a.lock/b", "a//b", "/a", "a/", "a/.b", "a@{1}", "@",
            "HEAD", "a b", "a:b", "a~1", "a^", "a*", "a\\b", "a.", "a\nb",
        ] {
            assert!(check_branch("branch", bad).is_err(), "{bad:?}");
        }
    }
}
