//! What one turn of a conversation changed, from the checkpoints its file tools left.
//!
//! A checkpoint holds a file as it was before one change and the digest of the file after
//! it. The text after the turn is therefore taken from the next checkpoint of the file, or
//! from the workspace while the file still has that digest. When neither has it, the file
//! was edited by something else since, and the change is shown up to the file as it is now
//! and marked `edited_later`.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
};

use aidex_core::{EntityId, WorkspacePath};
use aidex_native_sessions::{Checkpoint, Run, SessionDetail, digest};
use aidex_tools::scm::{
    ChangeKind, FileChange, FileDiff, FileList, MAX_PATCH_BYTES, TextFile, expect_digest,
    text_change, text_diff,
};
use aidex_workspace::Access;
use serde::Deserialize;

use super::{refusal, tool_error};
use crate::{
    errors::{ErrorCode, RpcError},
    methods::native::native_error,
    services::Services,
};

/// Digest a checkpoint gives a file that is not there.
const ABSENT: &str = "absent";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TurnTarget {
    #[serde(rename = "kind")]
    _kind: String,
    session_id: String,
    run_id: String,
}

/// Params of `scm.diff` for a turn.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiffParams {
    target: TurnTarget,
    #[serde(default)]
    ignore_whitespace: bool,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    digest: Option<String>,
}

/// Params of `scm.diff_file` for a turn.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileParams {
    target: TurnTarget,
    path: String,
    #[serde(default, rename = "orig_path")]
    _orig_path: Option<String>,
    #[serde(default)]
    ignore_whitespace: bool,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    digest: Option<String>,
}

/// A file as the workspace has it now.
enum Current {
    Absent,
    Content(Vec<u8>),
    /// Too large, or not a file that can be read.
    Unreadable,
}

/// The state of a file after a turn.
#[derive(Debug, Eq, PartialEq)]
enum After {
    Absent,
    Content(Vec<u8>),
    Unknown,
}

/// The first and the last checkpoint a turn left of one file.
struct Changed<'a> {
    path: &'a str,
    before: Option<&'a str>,
    /// Position of the last one among the checkpoints of the session.
    last: usize,
}

/// The runs of a turn: the one that answered the message and those it started.
fn runs_of<'a>(runs: &'a [Run], run_id: &'a str) -> HashSet<&'a str> {
    let mut found = HashSet::from([run_id]);
    loop {
        let known = found.len();
        for run in runs {
            let parent = run.parent_run_id.as_deref();
            if parent.is_some_and(|parent| found.contains(parent)) {
                found.insert(&run.id);
            }
        }
        if found.len() == known {
            return found;
        }
    }
}

/// The files a turn changed, by path.
fn changed_files<'a>(
    checkpoints: &'a [Checkpoint],
    runs: &HashSet<&str>,
) -> BTreeMap<&'a str, Changed<'a>> {
    let mut files: BTreeMap<&str, Changed<'_>> = BTreeMap::new();
    for (index, checkpoint) in checkpoints.iter().enumerate() {
        if runs.contains(checkpoint.run_id.as_str()) {
            files
                .entry(&checkpoint.path)
                .or_insert(Changed {
                    path: &checkpoint.path,
                    before: checkpoint.before.as_deref(),
                    last: index,
                })
                .last = index;
        }
    }
    files
}

/// The file after the turn, and whether something else edited it since.
fn after(
    checkpoints: &[Checkpoint],
    changed: &Changed<'_>,
    current: impl FnOnce() -> Current,
) -> (After, bool) {
    let wanted = checkpoints[changed.last].after_digest.as_str();
    if wanted == ABSENT {
        return (After::Absent, false);
    }
    let kept = checkpoints[changed.last + 1..]
        .iter()
        .filter(|checkpoint| checkpoint.path == changed.path)
        .filter_map(|checkpoint| checkpoint.before.as_ref())
        .find(|text| digest(text.as_bytes()) == wanted);
    if let Some(text) = kept {
        return (After::Content(text.clone().into_bytes()), false);
    }
    match current() {
        Current::Content(bytes) => {
            let same = digest(&bytes) == wanted;
            (After::Content(bytes), !same)
        }
        Current::Absent => (After::Absent, true),
        Current::Unreadable => (After::Unknown, true),
    }
}

/// The file's patch, or `None` when the file is too large to show.
fn patch(changed: &Changed<'_>, after: &After, ignore_whitespace: bool) -> Option<String> {
    let before = changed
        .before
        .map_or(TextFile::Absent, |text| TextFile::Bytes(text.as_bytes()));
    let after = match after {
        After::Absent => TextFile::Absent,
        After::Content(bytes) => TextFile::Bytes(bytes),
        After::Unknown => return None,
    };
    Some(text_diff(changed.path, before, after, ignore_whitespace))
}

fn change(
    changed: &Changed<'_>,
    after: &After,
    edited_later: bool,
    patch: Option<&str>,
) -> FileChange {
    let (additions, deletions, binary) = patch.map_or((None, None, false), |patch| {
        let (additions, deletions, binary) = text_change(patch);
        let count = |lines| (!binary).then_some(lines);
        (count(additions), count(deletions), binary)
    });
    FileChange {
        path: changed.path.to_owned(),
        orig_path: None,
        kind: match (changed.before, after) {
            (None, _) => ChangeKind::Added,
            (_, After::Absent) => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        },
        additions,
        deletions,
        binary,
        submodule: false,
        selectable: true,
        edited_later,
    }
}

/// A conversation and the workspace it changed.
struct Turn {
    detail: SessionDetail,
    run_id: String,
    root: aidex_workspace::ConfinedRoot,
}

impl Turn {
    fn load(
        services: &Services,
        workspace: &EntityId,
        target: TurnTarget,
    ) -> Result<Self, RpcError> {
        let missing = |message: &str| {
            refusal(
                RpcError::new(ErrorCode::NotFound, message),
                "turn_not_found",
            )
        };
        let detail = services
            .native()
            .store()
            .get(&target.session_id)
            .map_err(|error| {
                let error = native_error(error.to_string());
                match error.kind() {
                    Some(ErrorCode::NotFound) => missing("There is no such conversation."),
                    _ => error,
                }
            })?;
        if detail.configuration.workspace_id.as_deref() != Some(workspace.as_str()) {
            return Err(missing("This conversation belongs to another workspace."));
        }
        if !detail.runs.iter().any(|run| run.id == target.run_id) {
            return Err(missing("This conversation has no such turn."));
        }
        let handle = services.workspaces().handle(workspace).map_err(|error| {
            refusal(
                RpcError::service(error.code(), error.to_string()),
                error.reason(),
            )
        })?;
        Ok(Self {
            detail,
            run_id: target.run_id,
            root: handle.root().clone(),
        })
    }

    fn files(&self) -> BTreeMap<&str, Changed<'_>> {
        let runs = runs_of(&self.detail.runs, &self.run_id);
        changed_files(&self.detail.checkpoints, &runs)
    }

    fn after(&self, changed: &Changed<'_>) -> (After, bool) {
        after(&self.detail.checkpoints, changed, || {
            self.current(changed.path)
        })
    }

    fn current(&self, path: &str) -> Current {
        let resolved = WorkspacePath::new(path)
            .ok()
            .and_then(|path| self.root.resolve(&path, Access::Create).ok());
        let Some(absolute) = resolved else {
            return Current::Unreadable;
        };
        match fs::symlink_metadata(&absolute) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Current::Absent,
            Ok(file) if file.is_file() && file.len() <= MAX_PATCH_BYTES as u64 => {
                fs::read(&absolute).map_or(Current::Unreadable, Current::Content)
            }
            _ => Current::Unreadable,
        }
    }
}

/// `scm.diff` for a turn.
pub(crate) fn diff(
    services: &Services,
    workspace: &EntityId,
    params: DiffParams,
) -> Result<FileList, RpcError> {
    let turn = Turn::load(services, workspace, params.target)?;
    let mut listed = Vec::new();
    let mut identity = String::new();
    for changed in turn.files().values() {
        let (after, edited_later) = turn.after(changed);
        let patch = patch(changed, &after, params.ignore_whitespace);
        if after == After::Absent && changed.before.is_none() {
            // Created and removed again.
            continue;
        }
        if let (Some(before), After::Content(after)) = (changed.before, &after)
            && before.as_bytes() == after
        {
            continue;
        }
        let state = match &after {
            After::Absent => ABSENT.to_owned(),
            After::Content(bytes) => digest(bytes),
            After::Unknown => String::new(),
        };
        identity.push_str(&format!("{}\0{state}\0{edited_later}\0", changed.path));
        listed.push(change(changed, &after, edited_later, patch.as_deref()));
    }
    let found = digest(identity.as_bytes());
    expect_digest(params.digest.as_deref(), &found).map_err(|error| tool_error(&error))?;
    let page = FileList::page(&listed, found, params.offset, params.limit, Clone::clone);
    Ok(page)
}

/// `scm.diff_file` for a turn.
pub(crate) fn file(
    services: &Services,
    workspace: &EntityId,
    params: FileParams,
) -> Result<FileDiff, RpcError> {
    let turn = Turn::load(services, workspace, params.target)?;
    let files = turn.files();
    let changed = files.get(params.path.as_str()).ok_or_else(|| {
        refusal(
            RpcError::new(
                ErrorCode::NotFound,
                format!("This turn did not change `{}`.", params.path),
            ),
            "turn_not_found",
        )
    })?;
    let (after, edited_later) = turn.after(changed);
    let patch = patch(changed, &after, params.ignore_whitespace);
    let too_large = patch.is_none();
    let mut part = FileDiff::part(
        &params.path,
        None,
        patch.unwrap_or_default().as_bytes(),
        params.offset,
        params.limit,
    );
    expect_digest(params.digest.as_deref(), &part.digest).map_err(|error| tool_error(&error))?;
    part.edited_later = edited_later;
    if too_large {
        part.too_large = true;
        (part.additions, part.deletions) = (None, None);
    }
    Ok(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint(run: &str, path: &str, before: Option<&str>, after: Option<&str>) -> Checkpoint {
        Checkpoint {
            id: format!("{run}-{path}"),
            run_id: run.into(),
            path: path.into(),
            before: before.map(str::to_owned),
            after_digest: after.map_or(ABSENT.into(), |text| digest(text.as_bytes())),
        }
    }

    fn only<'a>(files: &'a BTreeMap<&str, Changed<'a>>) -> &'a Changed<'a> {
        assert_eq!(files.len(), 1);
        files.values().next().unwrap()
    }

    #[test]
    fn a_turn_spans_all_its_edits_of_a_file_and_no_later_ones() {
        let checkpoints = [
            checkpoint("one", "a", Some("0"), Some("1")),
            checkpoint("one", "a", Some("1"), Some("2")),
            checkpoint("two", "a", Some("2"), Some("3")),
        ];
        let files = changed_files(&checkpoints, &HashSet::from(["one"]));
        let changed = only(&files);
        assert_eq!(changed.before, Some("0"));
        // The next turn kept the text this one left.
        let found = after(&checkpoints, changed, || panic!("the file is not needed"));
        assert_eq!(found, (After::Content(b"2".to_vec()), false));
        let files = changed_files(&checkpoints, &HashSet::from(["two"]));
        let found = after(&checkpoints, only(&files), || {
            Current::Content(b"3".to_vec())
        });
        assert_eq!(found, (After::Content(b"3".to_vec()), false));
    }

    #[test]
    fn edits_since_the_turn_are_marked() {
        let checkpoints = [checkpoint("one", "a", None, Some("1"))];
        let files = changed_files(&checkpoints, &HashSet::from(["one"]));
        let changed = only(&files);
        let found = |current| after(&checkpoints, changed, || current);
        assert_eq!(
            found(Current::Content(b"mine".to_vec())),
            (After::Content(b"mine".to_vec()), true)
        );
        assert_eq!(found(Current::Absent), (After::Absent, true));
        assert_eq!(found(Current::Unreadable), (After::Unknown, true));
    }

    #[test]
    fn a_deleted_file_needs_nothing_else() {
        let checkpoints = [checkpoint("one", "a", Some("1"), None)];
        let files = changed_files(&checkpoints, &HashSet::from(["one"]));
        let changed = only(&files);
        let (state, later) = after(&checkpoints, changed, || panic!("not needed"));
        assert_eq!((&state, later), (&After::Absent, false));
        let patch = patch(changed, &state, false).unwrap();
        let change = change(changed, &state, later, Some(&patch));
        assert_eq!(change.kind, ChangeKind::Deleted);
        assert_eq!((change.additions, change.deletions), (Some(0), Some(1)));
    }
}
