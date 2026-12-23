// Mirrors the outputs of the read-only file tools (crates/tools/src/fs/{list,read,search}.rs), which
// the `workspace.files.*` methods return as they are (crates/aidexd/src/methods/workspace_live.rs).
// Paths are relative to the project and use `/`. Without `workspace_id` the selected project is used.
// Hand-written until schema generation exists.

export type FileKind = "file" | "directory" | "symlink" | "other";

export type FileEntry = {
  path: string;
  kind: FileKind;
  /** Bytes, for files only. */
  size: number | null;
};

/** Params of `workspace.files.tree`: direct children of `path` (default the project root). */
export type FileTreeParams = {
  workspace_id?: string;
  path?: string;
  recursive?: boolean;
  max_depth?: number;
  max_entries?: number;
  include_ignored?: boolean;
};

export type FileTree = {
  /** The listed directory; `""` is the project root. */
  path: string;
  entries: FileEntry[];
  truncated: boolean;
  /** Entries skipped because their names are not portable paths. */
  unsupported_names: number;
};

export type FileReadParams = {
  workspace_id?: string;
  path: string;
  /** 1-based. */
  start_line?: number;
  max_lines?: number;
  max_bytes?: number;
};

export type FileContent = {
  path: string;
  /** Bytes of the whole file. */
  size: number;
  /** Of the whole file; `null` above 256 MiB. */
  sha256: string | null;
  /** No content is returned for a binary file. */
  binary: boolean;
  lossy_utf8: boolean;
  content: string | null;
  start_line: number;
  /** `0` when no line was returned. */
  end_line: number;
  truncated: boolean;
  /** The line to continue from when truncated. */
  next_line: number | null;
};

export type FileSearchParams = {
  workspace_id?: string;
  /** Literal text unless `regex` is set. */
  pattern: string;
  path?: string;
  glob?: string;
  case_insensitive?: boolean;
  regex?: boolean;
  max_results?: number;
  /** 0-10. */
  context_lines?: number;
  include_ignored?: boolean;
};

export type FileMatch = {
  path: string;
  /** 1-based. */
  line: number;
  text: string;
  before: string[];
  after: string[];
};

export type FileSearch = {
  matches: FileMatch[];
  files_searched: number;
  /** Files left out, by reason. */
  skipped: { binary: number; too_large: number; sensitive: number; unreadable: number };
  truncated: boolean;
};
