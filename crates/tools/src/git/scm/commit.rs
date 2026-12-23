//! Committing what is staged.

use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Call, Effect, RepositoryState, ScmProblem, ScmTool,
    identity::{Identity, identity},
    owned,
    repository::{COMMIT_HOOKS, Operation, skipped_hooks},
    repository_only,
    snapshot::{Snapshot, StatusEntry, Untracked},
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
    let args = owned(&[
        "commit",
        "--quiet",
        "--no-verify",
        // Signing would run `gpg.program`, which has no keys in the sandbox.
        "--no-gpg-sign",
        "--no-edit",
        "--no-status",
        "--cleanup=whitespace",
        "--file=-",
    ]);
    call.write_as(args, Some(input.message.into_bytes()), &env)?;
    let state = Snapshot::read(call, Untracked::None)?.state;
    Ok(CommitOutput {
        oid: state.head.clone().unwrap_or_default(),
        state,
        skipped_hooks: skipped_hooks(call.ctx, &COMMIT_HOOKS),
    })
}
