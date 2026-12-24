//! Committing what is staged.

use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Call, Effect, RepositoryState, ScmProblem, ScmTool,
    diff::empty_tree,
    identity::{Identity, identity},
    label, owned,
    repository::{COMMIT_HOOKS, Operation, has_message, skipped_hooks},
    repository_only,
    snapshot::{Snapshot, StatusEntry, Untracked, tree_digest},
};
use crate::{InputError, ToolError};

/// Longest commit message, in bytes.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Longest name or email, in bytes.
const MAX_IDENTITY_BYTES: usize = 256;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CommitInput {
    expected: RepositoryState,
    /// Commit message (subject line, optional body).
    message: String,
    /// Who the commit is by; default: the name and email the repository configures.
    #[serde(default)]
    author: Option<Identity>,
    /// Commit although no branch is checked out.
    #[serde(default)]
    allow_detached: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CommitOutput {
    /// The new commit.
    oid: String,
    state: RepositoryState,
    /// Hooks of this repository that did not run.
    skipped_hooks: Vec<String>,
}

fn validate(input: &CommitInput) -> Result<(), ToolError> {
    let message = &input.message;
    if message.trim().is_empty() || message.len() > MAX_MESSAGE_BYTES || message.contains('\0') {
        return Err(ToolError::invalid(
            "message",
            InputError::InvalidValue,
            "write a message of at most 64 KiB",
        ));
    }
    let Some(author) = &input.author else {
        return Ok(());
    };
    for (field, value) in [
        ("author.name", &author.name),
        ("author.email", &author.email),
    ] {
        if value.trim().is_empty()
            || value.len() > MAX_IDENTITY_BYTES
            || value.contains(|ch: char| ch.is_control() || matches!(ch, '<' | '>'))
        {
            return Err(ToolError::invalid(
                field,
                InputError::InvalidValue,
                "at most 256 bytes on one line, without `<` and `>`",
            ));
        }
    }
    Ok(())
}

pub(super) fn commit_tool() -> Result<ScmTool<CommitInput, CommitOutput>, ToolError> {
    ScmTool::new(
        "scm.commit",
        "Commit exactly what is staged. Repository hooks do not run.",
        Effect::change(Action::GitCommit),
        |ctx, input| {
            validate(input)?;
            let subject = input.message.trim().lines().next().unwrap_or_default();
            repository_only(ctx, format!("commit the staged changes: {subject}"))
        },
        commit,
    )
}

fn commit(call: &Call<'_>, input: CommitInput) -> Result<CommitOutput, ToolError> {
    validate(&input)?;
    let snapshot = Snapshot::expect(call, &input.expected, Untracked::None)?;
    snapshot.refuse_conflicts()?;
    let operation = Operation::in_progress(call.ctx);
    if let Some(operation @ (Operation::Rebase | Operation::Bisect)) = operation {
        return Err(ScmProblem::OperationInProgress.with(format!(
            "Finish or abort {} in a terminal first.",
            operation.describe()
        )));
    }
    if snapshot.state.branch.is_none() && !input.allow_detached {
        return Err(ScmProblem::DetachedHead.with(
            "No branch is checked out, so the commit would belong to none. Create a branch first.",
        ));
    }
    // A merge may leave nothing staged and still needs its commit.
    if operation.is_none() && !snapshot.entries.iter().any(StatusEntry::is_staged) {
        return Err(ScmProblem::NoChanges.with("Nothing is staged."));
    }
    let author = input.author.as_ref();
    if author.is_none() && identity(call)?.is_none() {
        return Err(ScmProblem::IdentityUnknown
            .with("Enter the name and email the commit is by; this repository sets none."));
    }
    let env: Vec<(&str, &str)> = author.map_or_else(Vec::new, |author| {
        vec![
            ("GIT_AUTHOR_NAME", author.name.trim()),
            ("GIT_AUTHOR_EMAIL", author.email.trim()),
            ("GIT_COMMITTER_NAME", author.name.trim()),
            ("GIT_COMMITTER_EMAIL", author.email.trim()),
        ]
    });
    let found = &snapshot.state;
    let oid = if operation.is_some() || has_message(call.ctx) {
        finish(call, input.message, &env)?
    } else {
        commit_state(call, found, &input.message, &env)?
    };
    Ok(CommitOutput {
        oid,
        state: Snapshot::read(call, Untracked::None)?.state,
        skipped_hooks: skipped_hooks(call.ctx, &COMMIT_HOOKS),
    })
}

/// Commit the staged changes of `state` and no others, on top of its commit. Another
/// program can stage, commit, or switch while this runs: what it staged stays staged, and
/// a branch it moved is left alone.
fn commit_state(
    call: &Call<'_>,
    state: &RepositoryState,
    message: &str,
    env: &[(&str, &str)],
) -> Result<String, ToolError> {
    let stale = || {
        ScmProblem::Stale
            .with("The repository changed just now. Nothing was done; look again first.")
    };
    let head = state.head.as_deref();
    // From here on, the index does not matter any more.
    let tree = call.write_as(owned(&["write-tree"]), None, &[])?;
    let base = match head {
        Some(head) => head.to_owned(),
        None => empty_tree(call)?,
    };
    if tree_digest(call, head, &base, &tree)? != state.index_digest {
        return Err(stale());
    }
    // Signing would run `gpg.program`, which has no keys in the sandbox.
    let mut args = owned(&["commit-tree", "--no-gpg-sign", "-F", "-"]);
    args.extend(head.into_iter().flat_map(|head| owned(&["-p", head])));
    args.push(tree);
    let message = tidy(message);
    let subject = label(message.lines().next().unwrap_or_default());
    let oid = call.write_as(args, Some(message.into_bytes()), env)?;

    let mut args = owned(&["update-ref", "--no-deref", "-m"]);
    args.push(match head {
        Some(_) => format!("commit: {subject}"),
        None => format!("commit (initial): {subject}"),
    });
    args.push(match &state.branch {
        Some(branch) => format!("refs/heads/{branch}"),
        None => "HEAD".to_owned(),
    });
    // Git moves the branch only if it is still where it was; zeros mean that it is new.
    let old = head.map_or_else(|| "0".repeat(oid.len()), str::to_owned);
    args.extend([oid.clone(), old]);
    call.write(args, None).map_err(|error| match error {
        ToolError::ProcessFailed { stderr, .. }
            if ["but expected", "already exists", "unable to resolve"]
                .iter()
                .any(|phrase| stderr.contains(phrase)) =>
        {
            stale()
        }
        other => other,
    })?;
    Ok(oid)
}

/// Commit what is staged as the end of a merge or similar, which git keeps notes about:
/// further parents, the author of a picked commit.
fn finish(call: &Call<'_>, message: String, env: &[(&str, &str)]) -> Result<String, ToolError> {
    let args = owned(&[
        "commit",
        "--quiet",
        "--no-verify",
        "--no-gpg-sign",
        "--no-edit",
        "--no-status",
        "--cleanup=whitespace",
        "--file=-",
    ]);
    call.write_as(args, Some(message.into_bytes()), env)?;
    Ok(call.commit_id("HEAD")?.unwrap_or_default())
}

/// `message` without spaces at the ends of lines, blank lines around it, and more than one
/// blank line in a row, as `git commit --cleanup=whitespace` has it.
fn tidy(message: &str) -> String {
    let mut tidy = String::with_capacity(message.len() + 1);
    let mut blank = false;
    for line in message.lines().map(|line| line.trim_ascii_end()) {
        if line.is_empty() {
            blank = !tidy.is_empty();
            continue;
        }
        if blank {
            tidy.push('\n');
            blank = false;
        }
        tidy.push_str(line);
        tidy.push('\n');
    }
    tidy
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn messages_are_tidied_like_git_does() {
        assert_eq!(
            tidy("\n \nsubject  \r\n\n\n\nbody\t\n# kept\n\n"),
            "subject\n\nbody\n# kept\n"
        );
        assert_eq!(tidy("one"), "one\n");
    }
}
