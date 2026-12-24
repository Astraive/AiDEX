//! What changed: the files of a diff, then the patch of one file at a time.

use std::{collections::HashMap, fs, io::Read};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    Call, Effect, MAX_PATCH_BYTES, Page, Planned, ScmProblem, ScmTool, TextFile,
    branches::default_base, check_commitish, contained, entry_path, entry_paths, is_selectable,
    owned, page, patch::Patch, repository_only, text_change, text_diff,
};
use crate::{
    ToolContext, ToolError,
    fs::{hex, sha256_hex},
    git::pathspec_args,
};

/// Largest untracked file whose lines are counted for a list, and most bytes read of all
/// of them for one page.
const MAX_COUNTED_BYTES: u64 = 1024 * 1024;
const COUNTED_BYTES_PER_PAGE: u64 = 32 * 1024 * 1024;
/// Most hunks offered for staging one by one.
const MAX_HUNKS: usize = 2_000;
/// Default and largest part of a patch in one result.
const DEFAULT_CHUNK: u32 = 256 * 1024;
const MAX_CHUNK: u32 = 512 * 1024;
/// Most bytes of JSON such a part may take.
const CHUNK_BYTES: usize = 640 * 1024;

/// Which changes to show.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DiffTarget {
    /// The working tree against what is staged, with untracked files.
    Unstaged {},
    /// What is staged against the last commit.
    Staged {},
    /// The commits of the current branch since it left `base` (default: the remote's
    /// main branch).
    Branch {
        #[serde(default)]
        base: Option<String>,
    },
    /// One commit against its first parent.
    Commit { rev: String },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    /// A file became a link, or the other way round.
    TypeChanged,
    Conflicted,
    Untracked,
}

/// One changed file.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileChange {
    pub path: String,
    /// Where a renamed or copied file came from.
    pub orig_path: Option<String>,
    pub kind: ChangeKind,
    /// Added and removed lines; `null` when not counted (binary or large files).
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub binary: bool,
    /// The path is another repository inside this one.
    pub submodule: bool,
    /// Calls can name the path, so its patch can be shown.
    pub selectable: bool,
    /// Only for the changes of a turn: the file was edited again since, and those edits
    /// are part of what is shown.
    #[serde(default)]
    pub edited_later: bool,
}

/// The two sides of a diff.
struct Range {
    /// Arguments of `git diff` before the paths.
    args: Vec<String>,
    /// The commit the change starts from, when it does not start from the index.
    base: Option<String>,
    base_name: Option<String>,
    /// The commit the change ends at, when it does not end at the working tree or index.
    head: Option<String>,
}

fn check_target(target: &DiffTarget) -> Result<(), ToolError> {
    match target {
        DiffTarget::Branch { base: Some(name) } => check_commitish("target.base", name),
        DiffTarget::Commit { rev } => check_commitish("target.rev", rev),
        _ => Ok(()),
    }
}

fn range(call: &Call<'_>, target: &DiffTarget) -> Result<Range, ToolError> {
    let sides = |base: String, base_name: Option<String>, head: String| Range {
        args: vec![base.clone(), head.clone()],
        base: Some(base),
        base_name,
        head: Some(head),
    };
    match target {
        DiffTarget::Unstaged {} => Ok(Range {
            args: Vec::new(),
            base: None,
            base_name: None,
            head: None,
        }),
        DiffTarget::Staged {} => Ok(Range {
            args: vec!["--cached".to_owned()],
            base: call.commit_id("HEAD")?,
            base_name: None,
            head: None,
        }),
        DiffTarget::Branch { base } => {
            let head = call.commit_id("HEAD")?.ok_or_else(|| {
                ScmProblem::RevisionNotFound.with("There are no commits on this branch yet.")
            })?;
            let (name, oid) = match base {
                Some(name) => {
                    let found = call.named_commit(name)?.ok_or_else(not_found(name))?;
                    (name.clone(), found.oid)
                }
                None => default_base(call)?.ok_or_else(|| {
                    ScmProblem::NoBase.with("There is no other branch to compare with. Choose one.")
                })?,
            };
            let from = call
                .read_optional(owned(&["merge-base", &oid, &head]))?
                .map(|output| output.line())
                .ok_or_else(|| {
                    ScmProblem::NoBase.with(format!(
                        "This branch has no history in common with `{name}`."
                    ))
                })?;
            Ok(sides(from, Some(name), head))
        }
        DiffTarget::Commit { rev } => {
            let oid = call.named_commit(rev)?.ok_or_else(not_found(rev))?.oid;
            let parent = match call.commit_id(&format!("{oid}^1"))? {
                Some(parent) => parent,
                None => empty_tree(call)?,
            };
            Ok(sides(parent, None, oid))
        }
    }
}

fn not_found(rev: &str) -> impl FnOnce() -> ToolError + '_ {
    move || ScmProblem::RevisionNotFound.with(format!("There is no commit or branch `{rev}`."))
}

/// The id of the tree without files, which the first commit is compared with.
pub(super) fn empty_tree(call: &Call<'_>) -> Result<String, ToolError> {
    let format = call
        .read(owned(&["rev-parse", "--show-object-format"]))?
        .line();
    Ok(match format.as_str() {
        "sha256" => "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321",
        _ => "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
    }
    .to_owned())
}

/// `git diff` with fixed options, whatever the repository configures.
fn diff_args(output: &[&str], ignore_whitespace: bool, range: &Range) -> Vec<String> {
    // `diff` is the first argument: `run` adds options after it.
    let mut args = owned(&[
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--find-renames",
        "--submodule=short",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--full-index",
        "-O/dev/null",
    ]);
    args.extend(owned(output));
    if ignore_whitespace {
        args.push("--ignore-all-space".to_owned());
    }
    if !range.args.is_empty() {
        // A commit has the new commit of a submodule even where the repository's settings
        // ignore the submodule.
        args.push("--ignore-submodules=dirty".to_owned());
    }
    if range.args.first().is_some_and(|arg| arg == "--cached") {
        args.extend(range.args.iter().cloned());
        args.push("--end-of-options".to_owned());
    } else {
        args.push("--end-of-options".to_owned());
        args.extend(range.args.iter().cloned());
    }
    args
}

/// Parse `git diff --raw --numstat -z`: a record per file, then the counts. The two can
/// come from separate calls, between which files may have changed. `truncated` when the end
/// is missing, so that a file without counts may have some.
fn parse_files(raw: &[u8], truncated: bool) -> Vec<FileChange> {
    let mut fields = raw.split(|byte| *byte == 0).peekable();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    // The paths as git wrote them: as text, two that are not UTF-8 can be the same.
    let mut files: Vec<(&[u8], FileChange)> = Vec::new();
    while let Some(record) = fields.next_if(|field| field.first() == Some(&b':')) {
        let record = text(record);
        let parts: Vec<&str> = record[1..].split(' ').collect();
        let [old_mode, new_mode, _, _, status] = parts[..] else {
            continue;
        };
        let kind = match status.as_bytes().first() {
            Some(b'A') => ChangeKind::Added,
            Some(b'D') => ChangeKind::Deleted,
            Some(b'R') => ChangeKind::Renamed,
            Some(b'C') => ChangeKind::Copied,
            Some(b'T') => ChangeKind::TypeChanged,
            Some(b'U') => ChangeKind::Conflicted,
            _ => ChangeKind::Modified,
        };
        let first = fields.next().unwrap_or_default();
        let (path, orig_path) = match kind {
            ChangeKind::Renamed | ChangeKind::Copied => {
                (fields.next().unwrap_or_default(), Some(text(first)))
            }
            _ => (first, None),
        };
        let change = FileChange {
            path: text(path),
            orig_path,
            kind,
            additions: None,
            deletions: None,
            binary: false,
            submodule: old_mode == "160000" || new_mode == "160000",
            selectable: true,
            edited_later: false,
        };
        files.push((path, change));
    }
    // The counts of a conflicted file, which is listed twice, are those of the second entry.
    let counts: HashMap<&[u8], (String, String)> = std::iter::from_fn(|| {
        let line = fields.next().filter(|line| !line.is_empty())?;
        let mut parts = line.splitn(3, |byte| *byte == b'\t');
        let (added, removed) = (text(parts.next()?), text(parts.next()?));
        let path = match parts.next()? {
            // The two paths of a rename follow as fields of their own.
            [] => fields.nth(1)?,
            path => path,
        };
        Some((path, (added, removed)))
    })
    .collect();
    for (path, file) in &mut files {
        let Some((added, removed)) = counts.get(path) else {
            // Left out where only spaces changed and those do not count.
            let none = (!truncated).then_some(0);
            (file.additions, file.deletions) = (none, none);
            continue;
        };
        file.binary = added == "-";
        file.additions = added.parse().ok();
        file.deletions = removed.parse().ok();
    }
    merge_conflicts(files.into_iter().map(|(_, file)| file).collect())
}

/// Git lists a conflicted file once as such and once with its lines; keep one entry.
fn merge_conflicts(files: Vec<FileChange>) -> Vec<FileChange> {
    let mut merged: Vec<FileChange> = Vec::with_capacity(files.len());
    let mut conflicts: HashMap<String, usize> = HashMap::new();
    for file in files {
        if let Some(entry) = conflicts.get(&file.path).map(|index| &mut merged[*index]) {
            entry.additions = file.additions;
            entry.deletions = file.deletions;
            entry.binary = file.binary;
            continue;
        }
        if file.kind == ChangeKind::Conflicted {
            conflicts.insert(file.path.clone(), merged.len());
        }
        merged.push(file);
    }
    merged
}

/// Untracked files that are not ignored, `folder/` for another repository.
fn untracked_files(call: &Call<'_>, paths: &[String]) -> Result<super::Output, ToolError> {
    let mut args = owned(&["ls-files", "--others", "--exclude-standard", "-z"]);
    args.extend(paths.iter().cloned());
    call.read(args)
}

/// What git would store for the untracked file at `path`: a file's content or a link's
/// target. `None` when that cannot be read from inside the workspace or is larger than
/// `limit`.
fn untracked_content(ctx: &ToolContext, path: &str, limit: u64) -> Option<Vec<u8>> {
    let (_, absolute) = entry_path(ctx, "path", path).ok()?;
    let metadata = fs::symlink_metadata(&absolute).ok()?;
    if metadata.is_symlink() {
        let target = fs::read_link(&absolute).ok()?;
        return Some(target.to_string_lossy().into_owned().into_bytes());
    }
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    let file = fs::File::open(&absolute).ok()?;
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// One untracked file, its lines counted as long as `budget` lasts.
fn untracked_change(ctx: &ToolContext, path: &str, budget: &mut u64) -> FileChange {
    let mut change = FileChange {
        path: path.trim_end_matches('/').to_owned(),
        orig_path: None,
        kind: ChangeKind::Untracked,
        additions: None,
        deletions: None,
        binary: false,
        submodule: path.ends_with('/'),
        selectable: true,
        edited_later: false,
    };
    if !change.submodule
        && let Some(bytes) = untracked_content(ctx, path, MAX_COUNTED_BYTES.min(*budget))
    {
        *budget = budget.saturating_sub(bytes.len() as u64);
        let (additions, _, binary) = text_change(&text_diff(
            path,
            TextFile::Absent,
            TextFile::Bytes(&bytes),
            false,
        ));
        change.binary = binary;
        if !binary {
            change.additions = Some(additions);
            change.deletions = Some(0);
        }
    }
    change
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListInput {
    target: DiffTarget,
    /// Leave out changes of spaces and tabs.
    #[serde(default)]
    ignore_whitespace: bool,
    #[serde(default)]
    offset: u32,
    /// Most files to return (default 500, at most 2000).
    #[serde(default)]
    limit: Option<u32>,
    /// The digest of the page before; refused as `stale` when the changes are others now.
    #[serde(default)]
    digest: Option<String>,
}

/// The changed files of a diff, in pages.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileList {
    /// The commit the change starts from; `null` for unstaged changes and for a turn.
    pub base: Option<String>,
    /// The branch it was compared with.
    pub base_name: Option<String>,
    /// The commit the change ends at; `null` for staged and unstaged changes and for a
    /// turn.
    pub head: Option<String>,
    pub files: Vec<FileChange>,
    pub offset: u32,
    pub total: u32,
    pub next_offset: Option<u32>,
    /// Identifies this list of changes.
    pub digest: String,
    /// There are more files than AiDEX reads.
    pub truncated: bool,
}

impl FileList {
    /// The page of `files` from `offset`, read one by one with `change`.
    pub fn page<T>(
        files: &[T],
        digest: String,
        offset: u32,
        limit: Option<u32>,
        change: impl FnMut(&T) -> FileChange,
    ) -> Self {
        let page: Page<FileChange> = page(files, offset, limit, change);
        Self {
            base: None,
            base_name: None,
            head: None,
            files: page.items,
            offset: page.offset,
            total: page.total,
            next_offset: page.next_offset,
            digest,
            truncated: false,
        }
    }
}

pub(super) fn list_tool() -> Result<ScmTool<ListInput, FileList>, ToolError> {
    ScmTool::new(
        "scm.diff",
        "List the files of the unstaged or staged changes, a branch, or a commit.",
        Effect::read(),
        |ctx, input| {
            check_target(&input.target)?;
            repository_only(ctx, "list the changed files")
        },
        list,
    )
}

/// An entry before the page it is on is known.
enum Listed {
    Tracked(FileChange),
    Untracked(String),
}

fn list(call: &Call<'_>, input: ListInput) -> Result<FileList, ToolError> {
    let range = range(call, &input.target)?;
    let read = |output: &[&str], ignore_whitespace| {
        let mut args = diff_args(output, ignore_whitespace, &range);
        args.push("--".to_owned());
        call.read(args)
    };
    let output = if input.ignore_whitespace {
        // Newer versions of git leave a file out of both when only its spaces changed. It
        // is a changed file all the same, so only the lines are counted without them.
        let mut files = read(&["--raw", "-z"], false)?;
        if !files.truncated {
            let counts = read(&["--numstat", "-z"], true)?;
            files.bytes.extend(counts.bytes);
            files.truncated = counts.truncated;
        }
        files
    } else {
        read(&["--raw", "--numstat", "-z"], false)?
    };
    let mut truncated = output.truncated;
    let mut hash = Sha256::new();
    hash.update(&output.bytes);
    let mut files: Vec<Listed> = parse_files(&output.bytes, truncated)
        .into_iter()
        .map(Listed::Tracked)
        .collect();
    if matches!(input.target, DiffTarget::Unstaged {}) {
        let output = untracked_files(call, &[])?;
        truncated |= output.truncated;
        hash.update(&output.bytes);
        let mut names: Vec<&[u8]> = output.bytes.split(|byte| *byte == 0).collect();
        // Empty, or cut short.
        names.pop();
        files.extend(
            names
                .iter()
                .map(|name| Listed::Untracked(String::from_utf8_lossy(name).into_owned())),
        );
    }
    let digest = hex(&hash.finalize());
    expect_digest(input.digest.as_deref(), &digest)?;
    let mut budget = COUNTED_BYTES_PER_PAGE;
    let page = FileList::page(&files, digest, input.offset, input.limit, |file| {
        let mut change = match file {
            Listed::Tracked(file) => file.clone(),
            Listed::Untracked(path) => untracked_change(call.ctx, path, &mut budget),
        };
        let nested = change.submodule && change.kind == ChangeKind::Untracked;
        change.selectable =
            !nested && is_selectable(call.ctx, &change.path, change.orig_path.as_deref());
        change
    });
    Ok(FileList {
        base: range.base,
        base_name: range.base_name,
        head: range.head,
        truncated,
        ..page
    })
}

/// Refuse to go on with changes that are not the ones `expected` names.
pub fn expect_digest(expected: Option<&str>, found: &str) -> Result<(), ToolError> {
    if expected.is_none_or(|expected| expected == found) {
        return Ok(());
    }
    Err(ScmProblem::Stale.with("These changes are different now. Load them again."))
}

/// Which file's patch to show.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FileInput {
    target: DiffTarget,
    path: String,
    /// The `orig_path` of a renamed or copied file.
    #[serde(default)]
    orig_path: Option<String>,
    #[serde(default)]
    ignore_whitespace: bool,
    /// First byte of the patch to return.
    #[serde(default)]
    offset: u32,
    /// Most bytes to return (default 256 KiB, at most 512 KiB).
    #[serde(default)]
    limit: Option<u32>,
    /// The digest of the part before; refused as `stale` when the file changed since.
    #[serde(default)]
    digest: Option<String>,
}

/// Where a hunk is in its file, and its place in the patch for staging it.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HunkRange {
    pub index: u32,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
}

/// Part of the patch of one file.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileDiff {
    pub path: String,
    pub orig_path: Option<String>,
    /// Identifies the whole patch; hunks are staged with it.
    pub digest: String,
    /// Unified diff text; the parts put together are the whole patch.
    pub text: String,
    pub offset: u32,
    pub next_offset: Option<u32>,
    pub total_bytes: u32,
    /// Added and removed lines; `null` for binary files, conflicts, and a patch larger
    /// than AiDEX reads.
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub binary: bool,
    /// The patch is larger than AiDEX shows; `text` is empty.
    pub too_large: bool,
    /// See [`FileChange::edited_later`].
    #[serde(default)]
    pub edited_later: bool,
    /// The hunks that can be staged or unstaged one by one; empty when only the whole
    /// file can.
    pub hunks: Vec<HunkRange>,
}

impl FileDiff {
    /// The part of `patch` from `offset`, with at most `limit` bytes and ending after a
    /// line when it can.
    pub fn part(
        path: &str,
        orig_path: Option<String>,
        patch: &[u8],
        offset: u32,
        limit: Option<u32>,
    ) -> Self {
        let parsed = Patch::parse(patch);
        let binary = parsed.has("Binary files");
        // The patch of a conflict compares with both sides at once.
        let conflict = parsed.has("diff --cc ") || parsed.has("* Unmerged path ");
        let counts = (!binary && !conflict).then(|| parsed.counts());
        let too_large = patch.len() > MAX_PATCH_BYTES;
        let text = if too_large {
            String::new()
        } else {
            String::from_utf8_lossy(patch).into_owned()
        };
        let mut start = (offset as usize).min(text.len());
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut length = limit.unwrap_or(DEFAULT_CHUNK).clamp(1024, MAX_CHUNK) as usize;
        let part = loop {
            let part = cut(&text[start..], length);
            // Control characters take six bytes of JSON each.
            let encoded = serde_json::to_vec(part).map_or(0, |json| json.len());
            if encoded <= CHUNK_BYTES {
                break part.to_owned();
            }
            length /= 2;
        };
        let end = start + part.len();
        let count = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        Self {
            path: path.to_owned(),
            orig_path,
            digest: sha256_hex(patch),
            text: part,
            offset: count(start),
            next_offset: (end < text.len()).then(|| count(end)),
            total_bytes: count(if too_large { patch.len() } else { text.len() }),
            additions: counts.map(|(added, _)| added),
            deletions: counts.map(|(_, removed)| removed),
            binary,
            too_large,
            edited_later: false,
            hunks: Vec::new(),
        }
    }
}

/// The longest prefix of at most `max` bytes that ends a line, or a character when the
/// line is longer.
fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end]
        .rfind('\n')
        .map_or(&text[..end], |line_end| &text[..=line_end])
}

pub(super) fn file_tool() -> Result<ScmTool<FileInput, FileDiff>, ToolError> {
    ScmTool::new(
        "scm.diff_file",
        "Show the patch of one changed file in parts.",
        Effect::read(),
        |ctx, input| {
            check_target(&input.target)?;
            let mut names = vec![input.path.clone()];
            names.extend(input.orig_path.clone());
            let (_, paths) = entry_paths(ctx, &names)?;
            Ok(Planned {
                facts: contained(paths),
                summary: format!("show the changes in {}", input.path),
            })
        },
        |call, input| {
            let patch = file_patch(
                call,
                &input.target,
                &input.path,
                input.orig_path.as_deref(),
                input.ignore_whitespace,
            )?;
            let mut diff = FileDiff::part(
                &input.path,
                input.orig_path,
                &patch.raw,
                input.offset,
                input.limit,
            );
            expect_digest(input.digest.as_deref(), &diff.digest)?;
            diff.too_large |= patch.is_too_large();
            if patch.truncated {
                (diff.additions, diff.deletions) = (None, None);
            }
            let in_index = matches!(
                input.target,
                DiffTarget::Unstaged {} | DiffTarget::Staged {}
            );
            if in_index && !input.ignore_whitespace {
                diff.hunks = patch.selectable().map_or_else(Vec::new, |patch| {
                    (0..)
                        .zip(&patch.hunks)
                        .map(|(index, hunk)| HunkRange {
                            index,
                            old_start: hunk.old_start,
                            old_lines: hunk.old_lines,
                            new_start: hunk.new_start,
                            new_lines: hunk.new_lines,
                        })
                        .collect()
                });
            }
            Ok(diff)
        },
    )
}

/// The patch of one file as git printed it.
pub(super) struct FilePatch {
    pub raw: Vec<u8>,
    truncated: bool,
    untracked: bool,
}

impl FilePatch {
    fn is_too_large(&self) -> bool {
        self.truncated || self.raw.len() > MAX_PATCH_BYTES
    }

    /// The patch, when its hunks can be staged one by one.
    pub fn selectable(&self) -> Option<Patch> {
        let patch = Patch::parse(&self.raw);
        (!self.is_too_large()
            && !self.untracked
            && patch.complete
            && patch.edits_a_file()
            && (1..=MAX_HUNKS).contains(&patch.hunks.len()))
        .then_some(patch)
    }
}

pub(super) fn file_patch(
    call: &Call<'_>,
    target: &DiffTarget,
    path: &str,
    orig_path: Option<&str>,
    ignore_whitespace: bool,
) -> Result<FilePatch, ToolError> {
    let range = range(call, target)?;
    let mut names = vec![path.to_owned()];
    names.extend(orig_path.map(str::to_owned));
    let (paths, _) = entry_paths(call.ctx, &names)?;
    let mut args = diff_args(
        &["--patch", "--unified=3", "--inter-hunk-context=0"],
        ignore_whitespace,
        &range,
    );
    args.extend(pathspec_args(&paths));
    let output = call.read(args)?;
    if !output.bytes.is_empty() {
        return Ok(FilePatch {
            raw: output.bytes,
            truncated: output.truncated,
            untracked: false,
        });
    }
    if matches!(target, DiffTarget::Unstaged {}) {
        let listed = untracked_files(call, &pathspec_args(&paths[..1]))?;
        let listed = listed.bytes.strip_suffix(b"\0").unwrap_or_default();
        if listed.strip_suffix(b"/") == Some(path.as_bytes()) {
            return Err(ScmProblem::NestedRepository.with(format!(
                "`{path}` is another repository. Open it as a workspace of its own to see its \
                 changes."
            )));
        }
        if listed == path.as_bytes() {
            let content = untracked_content(call.ctx, path, MAX_PATCH_BYTES as u64);
            return Ok(FilePatch {
                truncated: content.is_none(),
                raw: content.map_or_else(Vec::new, |content| {
                    text_diff(path, TextFile::Absent, TextFile::Bytes(&content), false).into_bytes()
                }),
                untracked: true,
            });
        }
    }
    if ignore_whitespace {
        // Only spaces changed, and those were not asked for.
        return Ok(FilePatch {
            raw: Vec::new(),
            truncated: false,
            untracked: false,
        });
    }
    Err(ScmProblem::Stale.with(format!("`{path}` has no changes here any more.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_belong_to_their_files_when_others_changed_between_the_calls() {
        let raw = ["b.bin", "c.txt"].map(|path| format!(":100644 100644 1 2 M\0{path}\0"));
        let counts = "1\t0\ta.txt\0-\t-\tb.bin\x003\t2\tc.txt\0";
        let files = parse_files((raw.concat() + counts).as_bytes(), false);
        let counted: Vec<_> = files
            .iter()
            .map(|file| (file.binary, file.additions, file.deletions))
            .collect();
        assert_eq!(counted, [(true, None, None), (false, Some(3), Some(2))]);
        // Names that are the same only as text keep their own counts.
        let raw = b":1 1 1 2 M\0\xfe\0:1 1 1 2 M\0\xff\x001\t0\t\xfe\0-\t-\t\xff\0";
        let files = parse_files(raw, false);
        assert_eq!((files[0].additions, files[1].binary), (Some(1), true));
        // Without counts nothing but spaces changed, unless the end is missing.
        let raw = ":1 1 1 2 M\0b.bin\0:1 1 1 2 M\0c.txt\0";
        let zero = parse_files(raw.as_bytes(), false);
        assert_eq!(zero[1].additions, Some(0));
        let unknown = parse_files(raw.as_bytes(), true);
        assert_eq!((unknown[1].additions, unknown[1].deletions), (None, None));
    }
}
