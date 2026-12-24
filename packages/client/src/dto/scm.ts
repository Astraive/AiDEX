// Mirrors the inputs and outputs of the source control tools (crates/tools/src/git/scm/), which the
// `scm.*` methods return as they are (crates/aidexd/src/methods/scm.rs), and the refusals listed in
// protocol/commands/scm.md. Hand-written until schema generation exists.

/** `aidex_tools::scm::RepositoryState`: pass back the one that was shown; a change made for another state is refused as `stale`. */
export type RepositoryState = {
  /** The commit HEAD is at; `null` before the first commit. */
  head: string | null;
  /** `null` when no branch is checked out. */
  branch: string | null;
  /** Digest of everything that is staged. */
  index_digest: string;
};

type Workspace = { workspace_id?: string };
/** 500 entries by default, at most 2000. */
type Paged = { offset?: number; limit?: number };
type Page = { offset: number; total: number; next_offset: number | null };

export type ScmIdentity = { name: string; email: string };

export type ScmStatusEntry = {
  path: string;
  /** Where a renamed or copied file came from. */
  orig_path: string | null;
  kind: "ordinary" | "renamed" | "copied" | "unmerged" | "untracked";
  /** Staged status letter; `.` is unchanged. */
  index: string;
  /** Working tree status letter; `.` is unchanged. */
  worktree: string;
  /** The path is another repository inside this one. */
  submodule: boolean;
  /**
   * Calls can name the path. Otherwise only everything can be staged or unstaged at once, and an
   * untracked repository not at all.
   */
  selectable: boolean;
};

export type ScmStatusParams = Workspace & Paged;
export type ScmStatus = Page & {
  state: RepositoryState;
  upstream: string | null;
  ahead: number | null;
  behind: number | null;
  /** Started and not finished. */
  operation: "merge" | "rebase" | "cherry_pick" | "revert" | "bisect" | null;
  entries: ScmStatusEntry[];
  /** Entries, not lines. `unstaged` includes untracked files. */
  staged: number;
  unstaged: number;
  conflicted: number;
  /** Who a commit is by; `null` when `scm.commit` needs an `author`. */
  identity: ScmIdentity | null;
  /** Hooks of the repository that a commit from AiDEX leaves out. */
  skipped_hooks: string[];
};

export type DiffTarget =
  /** The files against what is staged, with untracked files. */
  | { kind: "unstaged" }
  | { kind: "staged" }
  /** The commits since the branch left `base`, a branch or commit (default: `default_base` of `scm.branches`). */
  | { kind: "branch"; base?: string }
  | { kind: "commit"; rev: string }
  /** What a turn of a conversation changed. */
  | { kind: "turn"; session_id: string; run_id: string };

export type ScmFileChange = {
  path: string;
  /** Where a renamed or copied file came from. */
  orig_path: string | null;
  kind:
    | "added"
    | "modified"
    | "deleted"
    | "renamed"
    | "copied"
    /** A file became a link, or the other way round. */
    | "type_changed"
    | "conflicted"
    | "untracked";
  /** `null` when not counted (binary or very large files). */
  additions: number | null;
  deletions: number | null;
  binary: boolean;
  /** The path is another repository inside this one. */
  submodule: boolean;
  /** Calls can name the path, so `scm.diff_file` can show it. */
  selectable: boolean;
  /** Only for a turn: the file was edited again since, and those edits are part of what is shown. */
  edited_later: boolean;
};

export type ScmDiffParams = Workspace &
  Paged & {
    target: DiffTarget;
    ignore_whitespace?: boolean;
    /** The digest of the page before; refused as `stale` when the changes differ by then. */
    digest?: string;
  };
export type ScmDiff = Page & {
  /** The commit the change starts from; `null` for unstaged changes and a turn. */
  base: string | null;
  /** The branch it was compared with. */
  base_name: string | null;
  /** The commit the change ends at; `null` unless it is a branch or a commit. */
  head: string | null;
  files: ScmFileChange[];
  digest: string;
  /** There are more files than AiDEX reads. */
  truncated: boolean;
};

export type ScmHunk = {
  /** Its place in the patch, for `HunkSelection`. */
  index: number;
  old_start: number;
  old_lines: number;
  new_start: number;
  new_lines: number;
};

export type ScmDiffFileParams = Workspace & {
  target: DiffTarget;
  path: string;
  /** The `orig_path` of a renamed or copied file. */
  orig_path?: string;
  ignore_whitespace?: boolean;
  /** In bytes of the patch: 256 KiB by default, at most 512 KiB. */
  offset?: number;
  limit?: number;
  /** The digest of the part before. */
  digest?: string;
};
export type ScmDiffFile = {
  path: string;
  orig_path: string | null;
  /** Identifies the whole patch. */
  digest: string;
  /** Unified diff text; the parts put together are the whole patch. Of a binary file only its header. */
  text: string;
  offset: number;
  next_offset: number | null;
  total_bytes: number;
  /** `null` when not counted (binary and very large files, conflicts). */
  additions: number | null;
  deletions: number | null;
  binary: boolean;
  /** Larger than AiDEX shows; `text` is empty. */
  too_large: boolean;
  edited_later: boolean;
  /** The hunks that can be staged or unstaged one by one; empty when only the whole file can. */
  hunks: ScmHunk[];
};

/** Hunks of the unstaged patch of a file (to stage) or of its staged one (to unstage). */
export type HunkSelection = {
  path: string;
  /** The digest of that patch. */
  digest: string;
  /** Ascending. */
  indices: number[];
};
type Selection =
  /** Changed files, or folders with all their changes. */
  | { paths: string[]; hunks?: undefined; all?: undefined }
  | { hunks: HunkSelection; paths?: undefined; all?: undefined }
  | { all: true; paths?: undefined; hunks?: undefined };

type Change = Workspace & { expected: RepositoryState };
export type ScmStageParams = Change &
  Selection & {
    /** Also stage files that had merge conflicts, which marks them as resolved. */
    mark_resolved?: boolean;
  };
export type ScmUnstageParams = Change & Selection;
export type ScmChanged = { state: RepositoryState };
export type ScmStaged = ScmChanged & {
  /** Untracked repositories in the folders that were staged; they are left out. */
  skipped_repositories: string[];
};

export type ScmCommitParams = Change & {
  message: string;
  /** Default: the name and email the repository sets. */
  author?: ScmIdentity;
  /** Commit although no branch is checked out. */
  allow_detached?: boolean;
};
export type ScmCommit = ScmChanged & { oid: string; skipped_hooks: string[] };

export type ScmBranchesParams = Workspace &
  Paged & {
    /** Also list the branches of remotes, as of the last fetch. */
    remote?: boolean;
  };
export type ScmBranch = {
  /** `main`, or `origin/main` for a branch of a remote. */
  name: string;
  remote: boolean;
  current: boolean;
  oid: string;
  subject: string;
  /** Unix seconds. */
  committed_at: number | null;
  upstream: string | null;
  ahead: number | null;
  behind: number | null;
  upstream_gone: boolean;
};
export type ScmRemote = {
  name: string;
  /** Without credentials; `null` when the repository's settings leave open where it leads. */
  fetch_url: string | null;
  push_url: string | null;
};
export type ScmBranches = Page & {
  current: string | null;
  /** The branch a branch is compared with by default. */
  default_base: string | null;
  /** Latest commit first. */
  branches: ScmBranch[];
  truncated: boolean;
  remotes: ScmRemote[];
};

export type ScmSwitchParams = Change & { branch: string };
export type ScmSwitched = ScmChanged & { previous: string | null };

export type ScmCreateBranchParams = Change & {
  name: string;
  /** Commit or branch to start from (default: the current commit); a tag of the same name is `refs/tags/<name>`. */
  start?: string;
  /** Check it out (default `true`). */
  switch?: boolean;
};
export type ScmBranchCreated = ScmChanged & { branch: string; oid: string | null };

export type ScmFetchParams = Workspace & {
  remote: string;
  /** The `fetch_url` that was shown. */
  url: string;
};
export type ScmFetched = {
  remote: string;
  url: string;
  /** Branches at another commit than before, at most 500 of the `total`. */
  updated: { name: string; before: string | null; after: string | null }[];
  total: number;
};

export type ScmPushPreviewParams = Workspace & {
  branch?: string;
  remote?: string;
  remote_branch?: string;
};
export type ScmPushPreview = {
  /** Pass this to `scm.push`, which refuses to push anything else. */
  digest: string;
  remote: string;
  url: string;
  branch: string;
  remote_branch: string;
  oid: string;
  /** As of the last fetch; `null` when the branch would be new there. */
  remote_oid: string | null;
  ahead: number;
  /** Commits of the remote that are missing here; it does not take the push then. */
  behind: number;
  /** The latest of the commits to send, at most 50. */
  commits: { oid: string; subject: string; author: string; committed_at: number | null }[];
  /** The push also makes the remote's branch the upstream. */
  set_upstream: boolean;
  skipped_hooks: string[];
};
/** All of it from `scm.push_preview`. */
export type ScmPushParams = Workspace &
  Pick<ScmPushPreview, "branch" | "remote" | "remote_branch" | "digest">;
export type ScmPushed = Pick<
  ScmPushPreview,
  "remote" | "url" | "branch" | "remote_branch" | "oid"
> & { upstream_set: boolean };

/** `data.reason` of a refusal that a screen can do something about. */
export type ScmRefusal =
  | "stale"
  | "no_changes"
  | "conflicted"
  | "uncommitted_changes"
  | "would_overwrite"
  | "detached_head"
  | "commits_without_branch"
  | "operation_in_progress"
  | "branch_exists"
  | "branch_in_use"
  | "branch_not_found"
  | "revision_not_found"
  | "no_base"
  | "turn_not_found"
  | "identity_unknown"
  | "hunks_not_selectable"
  | "nested_repository"
  | "not_a_repository"
  | "git_refused"
  | "remote_not_found"
  | "unclear_destination"
  | "destination_changed"
  | "nothing_to_push"
  | "push_rejected"
  | "sign_in_required"
  | "remote_unreachable"
  | "offline"
  | "emergency_stop"
  | "policy_denied";
