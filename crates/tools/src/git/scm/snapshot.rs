//! The state of the repository in one `git status`: HEAD, the branch, every change, and
//! a digest of what is staged.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    Call, Effect, MAX_OUTPUT_BYTES, Output, Page, ScmProblem, ScmTool,
    identity::{Identity, identity},
    is_selectable, owned, page,
    repository::{COMMIT_HOOKS, Operation, is_repository, skipped_hooks},
    repository_only,
};
use crate::{ToolError, fs::hex};

/// HEAD, the branch, and the staged changes at one moment. A client passes back the one
/// it showed; a change made for another state is refused.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepositoryState {
    /// The commit HEAD is at; `null` before the first commit.
    #[serde(default)]
    pub head: Option<String>,
    /// The branch that is checked out; `null` when none is.
    #[serde(default)]
    pub branch: Option<String>,
    /// Digest of the commit and everything staged on top of it.
    pub index_digest: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    Ordinary,
    Renamed,
    Copied,
    Unmerged,
    Untracked,
}

/// One changed path.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StatusEntry {
    pub path: String,
    /// Where a renamed or copied file came from.
    pub orig_path: Option<String>,
    pub kind: EntryState,
    /// Staged status letter; `.` is unchanged.
    pub index: String,
    /// Working tree status letter; `.` is unchanged.
    pub worktree: String,
    /// The path is another repository inside this one.
    pub submodule: bool,
    /// Calls can name the path. Otherwise the entry is only staged or unstaged together
    /// with the others, or not at all when it is an untracked repository.
    pub selectable: bool,
}

impl StatusEntry {
    pub fn is_staged(&self) -> bool {
        !matches!(self.kind, EntryState::Untracked | EntryState::Unmerged) && self.index != "."
    }

    /// Another repository that is no submodule. Its files are not part of this one.
    pub fn is_nested_repository(&self) -> bool {
        self.submodule && self.kind == EntryState::Untracked
    }

    /// Whether `path` names this entry or a folder that holds it.
    pub fn is_at(&self, path: &str) -> bool {
        [Some(&self.path), self.orig_path.as_ref()]
            .into_iter()
            .flatten()
            .any(|own| {
                own.strip_prefix(path)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
    }
}

/// Which untracked files a snapshot lists.
#[derive(Clone, Copy, Debug)]
pub(super) enum Untracked {
    None,
    /// A folder with nothing but untracked files is one entry.
    Folders,
    Files,
}

#[derive(Debug, Default)]
pub(super) struct Snapshot {
    pub state: RepositoryState,
    pub upstream: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub entries: Vec<StatusEntry>,
}

impl Snapshot {
    pub fn read(call: &Call<'_>, untracked: Untracked) -> Result<Self, ToolError> {
        let output = call.read(owned(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--find-renames",
            match untracked {
                Untracked::None => "--untracked-files=no",
                Untracked::Folders => "--untracked-files=normal",
                Untracked::Files => "--untracked-files=all",
            },
        ]))?;
        refuse_cut(&output)?;
        let mut snapshot = Self::parse(&output.bytes);
        if matches!(untracked, Untracked::Folders) {
            for entry in &mut snapshot.entries {
                if entry.is_nested_repository() {
                    entry.submodule = is_repository(call.ctx, &entry.path);
                }
            }
        }
        Ok(snapshot)
    }

    /// The current state, refused as stale unless it is the `expected` one.
    pub fn expect(
        call: &Call<'_>,
        expected: &RepositoryState,
        untracked: Untracked,
    ) -> Result<Self, ToolError> {
        let snapshot = Self::read(call, untracked)?;
        let found = &snapshot.state;
        let changed = if found.branch != expected.branch {
            "Another branch is checked out now"
        } else if found.head != expected.head {
            "The branch has moved to another commit"
        } else if found.index_digest != expected.index_digest {
            "The staged changes are different now"
        } else {
            return Ok(snapshot);
        };
        Err(ScmProblem::Stale.with(format!("{changed}. Nothing was done; look again first.")))
    }

    pub fn conflicts(&self) -> impl Iterator<Item = &StatusEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.kind == EntryState::Unmerged)
    }

    /// Refuse while files have merge conflicts.
    pub fn refuse_conflicts(&self) -> Result<(), ToolError> {
        match self.conflicts().next() {
            Some(entry) => Err(ScmProblem::Conflicted.with(format!(
                "`{}` has merge conflicts. Resolve them first.",
                entry.path
            ))),
            None => Ok(()),
        }
    }

    /// Parse `git status --porcelain=v2 --branch -z`.
    fn parse(raw: &[u8]) -> Self {
        let mut snapshot = Self::default();
        let mut staged: BTreeMap<Vec<u8>, String> = BTreeMap::new();
        let mut records = raw.split(|byte| *byte == 0).filter(|it| !it.is_empty());
        while let Some(record) = records.next() {
            let text = String::from_utf8_lossy(record);
            if let Some(header) = text.strip_prefix("# ") {
                snapshot.header(header);
                continue;
            }
            let (kind, fields) = match record[0] {
                b'1' => (EntryState::Ordinary, 9),
                b'2' => (EntryState::Renamed, 10),
                b'u' => (EntryState::Unmerged, 11),
                b'?' => (EntryState::Untracked, 2),
                _ => continue,
            };
            let parts: Vec<&[u8]> = record.splitn(fields, |byte| *byte == b' ').collect();
            if parts.len() != fields {
                continue;
            }
            let field = |index: usize| String::from_utf8_lossy(parts[index]).into_owned();
            let path = parts[fields - 1];
            if kind == EntryState::Untracked {
                snapshot.entries.push(StatusEntry {
                    path: lossy_path(path),
                    orig_path: None,
                    kind,
                    index: "?".into(),
                    worktree: "?".into(),
                    // Git names an untracked repository like a folder even when it lists
                    // every untracked file.
                    submodule: path.ends_with(b"/"),
                    selectable: true,
                });
                continue;
            }
            let letters = field(1);
            let mut letters = letters.chars().map(String::from);
            let index = letters.next().unwrap_or_else(|| ".".into());
            let worktree = letters.next().unwrap_or_else(|| ".".into());
            let submodule = parts[2].starts_with(b"S");
            let mut entry = StatusEntry {
                path: lossy_path(path),
                orig_path: None,
                kind,
                index,
                worktree,
                submodule,
                selectable: true,
            };
            match kind {
                EntryState::Renamed => {
                    let source = records.next().unwrap_or_default();
                    entry.orig_path = Some(lossy_path(source));
                    if parts[8].starts_with(b"C") {
                        entry.kind = EntryState::Copied;
                    }
                    if entry.index == "R" {
                        // Digested like the deletion it is, so that the digest does not
                        // depend on what git takes for a rename.
                        let absent = "0".repeat(parts[7].len());
                        staged.insert(source.to_vec(), format!("000000 {absent}"));
                    }
                    if entry.index != "." {
                        staged.insert(path.to_vec(), format!("{} {}", field(4), field(7)));
                    }
                }
                EntryState::Unmerged => {
                    let stages: Vec<String> = [3, 4, 5, 7, 8, 9].map(field).to_vec();
                    staged.insert(path.to_vec(), format!("u {}", stages.join(" ")));
                }
                _ if entry.index != "." => {
                    staged.insert(path.to_vec(), format!("{} {}", field(4), field(7)));
                }
                _ => {}
            }
            // Edits inside a submodule are that repository's own changes.
            if submodule && parts[2].get(1) != Some(&b'C') {
                entry.worktree = ".".into();
            }
            if entry.index != "." || entry.worktree != "." {
                snapshot.entries.push(entry);
            }
        }
        snapshot.state.index_digest = digest(snapshot.state.head.as_deref(), &staged);
        snapshot
    }

    fn header(&mut self, header: &str) {
        let (key, value) = header.split_once(' ').unwrap_or((header, ""));
        match key {
            "branch.oid" if value != "(initial)" => self.state.head = Some(value.to_owned()),
            "branch.head" if value != "(detached)" => self.state.branch = Some(value.to_owned()),
            "branch.upstream" => self.upstream = Some(value.to_owned()),
            "branch.ab" => {
                let mut counts = value.split(' ');
                self.ahead = counts
                    .next()
                    .and_then(|it| it.strip_prefix('+')?.parse().ok());
                self.behind = counts
                    .next()
                    .and_then(|it| it.strip_prefix('-')?.parse().ok());
            }
            _ => {}
        }
    }
}

/// What is staged can only be compared when all of it was read.
fn refuse_cut(output: &Output) -> Result<(), ToolError> {
    if output.truncated {
        return Err(ToolError::TooLarge {
            what: "the list of changed files".into(),
            size: output.bytes.len() as u64,
            limit: MAX_OUTPUT_BYTES as u64,
        });
    }
    Ok(())
}

fn lossy_path(path: &[u8]) -> String {
    let path = path.strip_suffix(b"/").unwrap_or(path);
    String::from_utf8_lossy(path).into_owned()
}

/// The digest the state has when `tree` is what would be committed on top of `head`. The
/// arguments are ids of this repository; `base` is the tree or commit to compare with.
pub(super) fn tree_digest(
    call: &Call<'_>,
    head: Option<&str>,
    base: &str,
    tree: &str,
) -> Result<String, ToolError> {
    let output = call.read(owned(&[
        "diff-tree",
        "-r",
        "--raw",
        "-z",
        "--no-abbrev",
        "--no-renames",
        "--ignore-submodules=none",
        base,
        tree,
    ]))?;
    refuse_cut(&output)?;
    let mut staged = BTreeMap::new();
    let mut fields = output.bytes.split(|byte| *byte == 0);
    while let (Some(record), Some(path)) = (fields.next(), fields.next()) {
        // `:100644 100755 <old id> <new id> M`
        let record = String::from_utf8_lossy(record);
        let parts: Vec<&str> = record.split(' ').collect();
        if let [_, mode, _, oid, _] = parts[..] {
            staged.insert(path.to_vec(), format!("{mode} {oid}"));
        }
    }
    Ok(digest(head, &staged))
}

/// What is staged follows from the commit and the entries that differ from it.
fn digest(head: Option<&str>, staged: &BTreeMap<Vec<u8>, String>) -> String {
    let mut hash = Sha256::new();
    hash.update(b"aidex-index-v1\0");
    hash.update(head.unwrap_or_default());
    hash.update(b"\0");
    for (path, state) in staged {
        hash.update(path);
        hash.update(b"\0");
        hash.update(state);
        hash.update(b"\0");
    }
    hex(&hash.finalize())
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StatusInput {
    /// First entry to return.
    #[serde(default)]
    offset: u32,
    /// Most entries to return (default 500, at most 2000).
    #[serde(default)]
    limit: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StatusOutput {
    /// Pass this to the calls that change something.
    state: RepositoryState,
    upstream: Option<String>,
    ahead: Option<u32>,
    behind: Option<u32>,
    /// A merge, rebase, or similar that is not finished.
    operation: Option<Operation>,
    entries: Vec<StatusEntry>,
    offset: u32,
    total: u32,
    next_offset: Option<u32>,
    /// Entries with staged changes, with unstaged changes (untracked ones included), and
    /// with merge conflicts.
    staged: u32,
    unstaged: u32,
    conflicted: u32,
    /// Who a commit is by unless `scm.commit` is given an author; `null` when the
    /// repository sets no name and email, and an author is then needed.
    identity: Option<Identity>,
    /// Hooks of this repository that a commit from AiDEX leaves out.
    skipped_hooks: Vec<String>,
}

pub(super) fn status_tool() -> Result<ScmTool<StatusInput, StatusOutput>, ToolError> {
    ScmTool::new(
        "scm.status",
        "Show the branch and every staged, unstaged, untracked, and conflicted file.",
        Effect::read(),
        |ctx, _| repository_only(ctx, "read the changed files"),
        |call, input| {
            let snapshot = Snapshot::read(call, Untracked::Folders)?;
            let count = |test: fn(&StatusEntry) -> bool| {
                let found = snapshot.entries.iter().filter(|entry| test(entry)).count();
                u32::try_from(found).unwrap_or(u32::MAX)
            };
            let staged = count(StatusEntry::is_staged);
            let conflicted = count(|entry| entry.kind == EntryState::Unmerged);
            let unstaged =
                count(|entry| entry.kind != EntryState::Unmerged && entry.worktree != ".");
            let Page {
                items,
                offset,
                total,
                next_offset,
            } = page(&snapshot.entries, input.offset, input.limit, |entry| {
                let mut entry = entry.clone();
                entry.selectable = !entry.is_nested_repository()
                    && is_selectable(call.ctx, &entry.path, entry.orig_path.as_deref());
                entry
            });
            Ok(StatusOutput {
                state: snapshot.state,
                upstream: snapshot.upstream,
                ahead: snapshot.ahead,
                behind: snapshot.behind,
                operation: Operation::in_progress(call.ctx),
                entries: items,
                offset,
                total,
                next_offset,
                staged,
                unstaged,
                conflicted,
                identity: identity(call)?,
                skipped_hooks: skipped_hooks(call.ctx, &COMMIT_HOOKS),
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZERO: &str = "0000000000000000000000000000000000000000";

    #[test]
    fn a_rename_and_its_two_halves_have_one_digest() {
        let head = "# branch.oid abc\0# branch.head main\0";
        let oid = "1".repeat(40);
        let renamed =
            format!("{head}2 R. N... 100644 100644 100644 {oid} {oid} R100 new.rs\0old.rs\0");
        let halves = format!(
            "{head}1 A. N... 000000 100644 100644 {ZERO} {oid} new.rs\0\
             1 D. N... 100644 000000 000000 {oid} {ZERO} old.rs\0"
        );
        let (one, two) = (
            Snapshot::parse(renamed.as_bytes()),
            Snapshot::parse(halves.as_bytes()),
        );
        assert_eq!(one.state, two.state);
        assert_eq!(one.entries.len(), 1);
        assert_eq!(one.entries[0].orig_path.as_deref(), Some("old.rs"));
        assert!(one.entries[0].is_at("old.rs") && !one.entries[0].is_at("ol"));
    }

    #[test]
    fn only_staged_changes_and_the_commit_move_the_digest() {
        let entry = |letters: &str, staged: &str| {
            format!("1 {letters} N... 100644 100644 100644 {ZERO} {staged} a.txt\0")
        };
        let digest = |head: &str, entry: &str| {
            let raw = format!("# branch.oid {head}\0# branch.head main\0{entry}");
            Snapshot::parse(raw.as_bytes()).state.index_digest
        };
        let clean = digest("abc", "");
        assert_eq!(clean, digest("abc", &entry(".M", ZERO)));
        assert_eq!(clean, digest("abc", "? new.txt\0"));
        assert_ne!(clean, digest("abd", ""));
        let one = digest("abc", &entry("M.", &"1".repeat(40)));
        assert_ne!(clean, one);
        assert_ne!(one, digest("abc", &entry("M.", &"2".repeat(40))));
    }

    #[test]
    fn a_submodule_with_edits_of_its_own_is_not_a_change_here() {
        let raw = format!(
            "1 .M S.MU 160000 160000 160000 {ZERO} {ZERO} lib\0\
             1 .M SC.. 160000 160000 160000 {ZERO} {ZERO} moved\0"
        );
        let snapshot = Snapshot::parse(raw.as_bytes());
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].path, "moved");
        assert!(snapshot.entries[0].submodule);
    }

    #[test]
    fn a_detached_head_has_no_branch_and_a_new_repository_no_commit() {
        let detached = Snapshot::parse(b"# branch.oid abc\0# branch.head (detached)\0");
        assert_eq!(detached.state.branch, None);
        assert_eq!(detached.state.head.as_deref(), Some("abc"));
        let new = Snapshot::parse(b"# branch.oid (initial)\0# branch.head main\0");
        assert_eq!(new.state.head, None);
        assert_eq!(new.state.branch.as_deref(), Some("main"));
    }
}
