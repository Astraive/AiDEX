// Mirrors the outputs of the read-only Git tools (crates/tools/src/git/{inspect,history}.rs), which
// the `workspace.git.*` methods return as they are (crates/aidexd/src/methods/workspace_live.rs).
// Hand-written until schema generation exists.

export type GitBranch = {
  /** `(initial)` before the first commit. */
  oid: string | null;
  /** `(detached)` when no branch is checked out. */
  head: string | null;
  upstream: string | null;
  ahead: number | null;
  behind: number | null;
};

export type GitStatusEntry = {
  path: string;
  /** Where a renamed or copied file came from. */
  orig_path: string | null;
  kind: "ordinary" | "renamed" | "copied" | "unmerged" | "untracked";
  /** Staged status letter; `.` is unchanged. */
  index: string;
  /** Working tree status letter; `.` is unchanged. */
  worktree: string;
};

export type GitStatus = { branch: GitBranch; entries: GitStatusEntry[]; truncated: boolean };

export type GitLogParams = {
  workspace_id?: string;
  /** Revision or range to start from (default `HEAD`). */
  rev?: string;
  /** 1-200, default 20. */
  max_count?: number;
  skip?: number;
  paths?: string[];
};

export type GitCommit = {
  oid: string;
  parents: string[];
  author_name: string;
  author_email: string;
  /** ISO 8601. */
  authored_at: string;
  subject: string;
};

export type GitLog = { commits: GitCommit[]; truncated: boolean };
