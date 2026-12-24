//! Staging and unstaging, by file or by hunk.

use aidex_core::WorkspacePath;
use aidex_policy::Action;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Call, Effect, MAX_PATHS, Planned, RepositoryState, ScmProblem, ScmTool, contained,
    diff::{DiffTarget, expect_digest, file_patch},
    entry_paths, owned, repository_only,
    snapshot::{EntryState, Snapshot, StatusEntry, Untracked},
};
use crate::{
    InputError, ToolContext, ToolError,
    fs::sha256_hex,
    git::{pathspec_args, refuse_uncontained_submodules},
};

/// Hunks of one file, from its unstaged (to stage) or staged (to unstage) patch.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HunkSelection {
    path: String,
    /// Digest of the patch the hunks were chosen from.
    digest: String,
    /// Positions of the hunks in that patch.
    indices: Vec<u32>,
}

/// What to stage or unstage: `paths`, `hunks`, or `all`.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StageInput {
    expected: RepositoryState,
    /// Changed files, or folders with all their changes.
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    hunks: Option<HunkSelection>,
    #[serde(default)]
    all: bool,
    /// Also stage files that had merge conflicts, which marks them as resolved.
    #[serde(default)]
    mark_resolved: bool,
}

/// The repository after a change.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Changed {
    pub state: RepositoryState,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Staged {
    state: RepositoryState,
    /// Other repositories in the folders that were staged. They were left out, because
    /// this one could only record which commit they are at, without their files.
    skipped_repositories: Vec<String>,
}

pub(super) fn stage_tool() -> Result<ScmTool<StageInput, Staged>, ToolError> {
    ScmTool::new(
        "scm.stage",
        "Stage files or single hunks of the working tree for the next commit.",
        Effect::change(Action::GitCommit),
        |ctx, input| plan(ctx, input, "stage"),
        |call, input| {
            let snapshot = Snapshot::expect(call, &input.expected, Untracked::Files)?;
            let skipped_repositories = match &input.hunks {
                Some(hunks) => apply(call, hunks, false).map(|()| Vec::new())?,
                None => stage_files(call, &input, &snapshot)?,
            };
            Ok(Staged {
                state: changed(call)?.state,
                skipped_repositories,
            })
        },
    )
}

pub(super) fn unstage_tool() -> Result<ScmTool<StageInput, Changed>, ToolError> {
    ScmTool::new(
        "scm.unstage",
        "Take files or single hunks out of the next commit; the files stay as they are.",
        Effect::change(Action::GitCommit),
        |ctx, input| plan(ctx, input, "unstage"),
        |call, input| {
            let snapshot = Snapshot::expect(call, &input.expected, Untracked::None)?;
            match &input.hunks {
                Some(hunks) => apply(call, hunks, true)?,
                None => unstage_files(call, &input, &snapshot)?,
            }
            changed(call)
        },
    )
}

fn plan(ctx: &ToolContext, input: &StageInput, verb: &str) -> Result<Planned, ToolError> {
    let ways = [!input.paths.is_empty(), input.hunks.is_some(), input.all];
    if ways.iter().filter(|given| **given).count() != 1 {
        return Err(ToolError::invalid(
            "paths",
            InputError::ConflictingFields,
            "give exactly one of `paths`, `hunks`, and `all`",
        ));
    }
    let (names, summary) = match &input.hunks {
        None if input.all => return repository_only(ctx, format!("{verb} every change")),
        None => {
            let count = input.paths.len();
            (input.paths.clone(), format!("{verb} {count} path(s)"))
        }
        Some(hunks) => {
            if hunks.indices.is_empty() || !hunks.indices.is_sorted_by(|a, b| a < b) {
                return Err(ToolError::invalid(
                    "hunks.indices",
                    InputError::InvalidValue,
                    "name each hunk once, in ascending order",
                ));
            }
            let count = hunks.indices.len();
            (
                vec![hunks.path.clone()],
                format!("{verb} {count} hunk(s) of {}", hunks.path),
            )
        }
    };
    let (_, paths) = entry_paths(ctx, &names)?;
    Ok(Planned {
        facts: contained(paths),
        summary,
    })
}

fn changed(call: &Call<'_>) -> Result<Changed, ToolError> {
    Ok(Changed {
        state: Snapshot::read(call, Untracked::None)?.state,
    })
}

/// The entries a call names, each of its paths matching at least one.
fn named<'a>(
    input: &StageInput,
    snapshot: &'a Snapshot,
    changed: fn(&StatusEntry) -> bool,
    nothing: &str,
) -> Result<Vec<&'a StatusEntry>, ToolError> {
    let entries: Vec<&StatusEntry> = snapshot.entries.iter().filter(|it| changed(it)).collect();
    if input.all {
        return if entries.is_empty() {
            Err(ScmProblem::NoChanges.with(nothing))
        } else {
            Ok(entries)
        };
    }
    for path in &input.paths {
        if !entries.iter().any(|entry| entry.is_at(path)) {
            return Err(ScmProblem::NoChanges.with(format!("`{path}`: {nothing}")));
        }
    }
    Ok(entries
        .into_iter()
        .filter(|entry| input.paths.iter().any(|path| entry.is_at(path)))
        .collect())
}

/// Options for reading pathspecs from standard input, which has room for all of them.
const PATHS_FROM_STDIN: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];

fn pathspecs(paths: &[WorkspacePath]) -> Vec<String> {
    pathspec_args(paths).into_iter().skip(1).collect()
}

fn as_stdin(pathspecs: &[String]) -> Option<Vec<u8>> {
    Some(pathspecs.join("\0").into_bytes())
}

/// Stage what `input` names and return the repositories that were left out.
fn stage_files(
    call: &Call<'_>,
    input: &StageInput,
    snapshot: &Snapshot,
) -> Result<Vec<String>, ToolError> {
    let entries = named(
        input,
        snapshot,
        |entry| entry.worktree != "." || entry.kind == EntryState::Unmerged,
        "there are no changes to stage",
    )?;
    let conflict = entries.iter().find(|it| it.kind == EntryState::Unmerged);
    if let Some(entry) = conflict.filter(|_| !input.mark_resolved) {
        return Err(ScmProblem::Conflicted.with(format!(
            "`{}` has merge conflicts. Resolve them, then stage it as resolved.",
            entry.path
        )));
    }
    let nested: Vec<&String> = entries
        .iter()
        .filter(|entry| entry.is_nested_repository())
        .map(|entry| &entry.path)
        .collect();
    // One that was named, is all there is, or has a name git cannot be told to leave out.
    let refused = nested.iter().find(|path| {
        input.paths.contains(path)
            || nested.len() == entries.len()
            || path.contains(char::REPLACEMENT_CHARACTER)
    });
    if let Some(path) = refused {
        return Err(ScmProblem::NestedRepository.with(format!(
            "`{path}` is another repository, so its files cannot be committed here. Add it as a \
             submodule or to `.gitignore`."
        )));
    }
    let mut args = owned(&["add", "--all"]);
    let mut stdin = None;
    let (paths, _) = entry_paths(call.ctx, &input.paths)?;
    if input.all {
        refuse_uncontained_submodules(call.ctx, call.plan, call.permit, &[])?;
    }
    for paths in paths.chunks(100) {
        refuse_uncontained_submodules(call.ctx, call.plan, call.permit, paths)?;
    }
    if !input.all || !nested.is_empty() {
        let mut specs = if input.all {
            vec![".".to_owned()]
        } else {
            pathspecs(&paths)
        };
        specs.extend(
            nested
                .iter()
                .map(|path| format!(":(exclude,literal){path}")),
        );
        args.extend(owned(&PATHS_FROM_STDIN));
        stdin = as_stdin(&specs);
    }
    call.write(args, stdin)?;
    Ok(nested.into_iter().cloned().collect())
}

fn unstage_files(
    call: &Call<'_>,
    input: &StageInput,
    snapshot: &Snapshot,
) -> Result<(), ToolError> {
    let entries = named(
        input,
        snapshot,
        |entry| entry.is_staged() || entry.kind == EntryState::Unmerged,
        "there is nothing staged",
    )?;
    if entries.iter().any(|it| it.kind == EntryState::Unmerged) {
        snapshot.refuse_conflicts()?;
    }
    // A path keeps this from being the reset that ends a merge.
    let mut args = owned(&["reset", "--quiet"]);
    if input.all {
        args.extend(owned(&["--", "."]));
        return call.write(args, None);
    }
    let mut names = input.paths.clone();
    // Both halves of a rename.
    for entry in entries {
        if let (EntryState::Renamed, Some(source)) = (entry.kind, &entry.orig_path) {
            names.extend([source.clone(), entry.path.clone()]);
        }
    }
    names.sort();
    names.dedup();
    let mut paths = Vec::with_capacity(names.len());
    for names in names.chunks(MAX_PATHS) {
        paths.extend(entry_paths(call.ctx, names)?.0);
    }
    args.extend(owned(&PATHS_FROM_STDIN));
    call.write(args, as_stdin(&pathspecs(&paths)))
}

/// Apply the chosen hunks to the index, or take them back out of it.
fn apply(call: &Call<'_>, hunks: &HunkSelection, reverse: bool) -> Result<(), ToolError> {
    let target = if reverse {
        DiffTarget::Staged {}
    } else {
        DiffTarget::Unstaged {}
    };
    let found = file_patch(call, &target, &hunks.path, None, false)?;
    expect_digest(Some(&hunks.digest), &sha256_hex(&found.raw))?;
    let patch = found.selectable().ok_or_else(|| {
        ScmProblem::HunksNotSelectable.with(format!(
            "The changes in `{}` can only be taken as a whole.",
            hunks.path
        ))
    })?;
    let chosen: Vec<usize> = hunks.indices.iter().map(|index| *index as usize).collect();
    if chosen.last().is_some_and(|last| *last >= patch.hunks.len()) {
        return Err(ToolError::invalid(
            "hunks.indices",
            InputError::OutOfRange,
            "the file has fewer hunks",
        ));
    }
    let mut args = owned(&[
        "apply",
        "--cached",
        "--whitespace=nowarn",
        "--no-ignore-whitespace",
    ]);
    if reverse {
        args.push("--reverse".to_owned());
    }
    args.push("-".to_owned());
    call.write(args, Some(patch.select(&chosen, reverse)))
}
