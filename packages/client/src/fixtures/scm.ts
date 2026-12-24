import type { RpcParams, RpcResult } from "../rpc";

// One session on a scratch repository with a bare remote, in the order the calls were made. Each
// change takes the `state` of the answer before it. The remote's path is shortened.

export const scmStatus = {
  ahead: 0,
  behind: 0,
  conflicted: 0,
  entries: [
    {
      index: "R",
      kind: "renamed",
      orig_path: "old.txt",
      path: "new.txt",
      selectable: true,
      submodule: false,
      worktree: ".",
    },
    {
      index: ".",
      kind: "ordinary",
      orig_path: null,
      path: "notes.txt",
      selectable: true,
      submodule: false,
      worktree: "M",
    },
    {
      index: "?",
      kind: "untracked",
      orig_path: null,
      path: "logo.bin",
      selectable: true,
      submodule: false,
      worktree: "?",
    },
  ],
  identity: { email: "author@example.com", name: "Sample Author" },
  next_offset: null,
  offset: 0,
  operation: null,
  skipped_hooks: [],
  staged: 1,
  state: {
    branch: "main",
    head: "1a710a512e3e85257c397a95c99fd2bd6120c074",
    index_digest: "cfdbb2b095f4474628bc7ae66186d62ef2f87d2d2b187123083f7dc5fb7a556a",
  },
  total: 3,
  unstaged: 2,
  upstream: "origin/main",
} satisfies RpcResult<"scm.status">;

export const scmDiffPageParams = { limit: 1, target: { kind: "unstaged" } } satisfies RpcParams<"scm.diff">;
export const scmDiffPage = {
  base: null,
  base_name: null,
  digest: "8cafee5966e63f0b6cf4ccff796b2026b25f76e3be02091c6e772e4e6b93afb1",
  files: [
    {
      additions: 2,
      binary: false,
      deletions: 2,
      edited_later: false,
      kind: "modified",
      orig_path: null,
      path: "notes.txt",
      selectable: true,
      submodule: false,
    },
  ],
  head: null,
  next_offset: 1,
  offset: 0,
  total: 2,
  truncated: false,
} satisfies RpcResult<"scm.diff">;

export const scmDiffNextPageParams = {
  digest: "8cafee5966e63f0b6cf4ccff796b2026b25f76e3be02091c6e772e4e6b93afb1",
  offset: 1,
  target: { kind: "unstaged" },
} satisfies RpcParams<"scm.diff">;
export const scmDiffNextPage = {
  base: null,
  base_name: null,
  digest: "8cafee5966e63f0b6cf4ccff796b2026b25f76e3be02091c6e772e4e6b93afb1",
  files: [
    {
      additions: null,
      binary: true,
      deletions: null,
      edited_later: false,
      kind: "untracked",
      orig_path: null,
      path: "logo.bin",
      selectable: true,
      submodule: false,
    },
  ],
  head: null,
  next_offset: null,
  offset: 1,
  total: 2,
  truncated: false,
} satisfies RpcResult<"scm.diff">;

export const scmDiffFileParams = {
  path: "notes.txt",
  target: { kind: "unstaged" },
} satisfies RpcParams<"scm.diff_file">;
export const scmDiffFile = {
  additions: 2,
  binary: false,
  deletions: 2,
  digest: "4a286f55a7b1242439321b16c9665193e3c8e98973a4fa7d91f94ab62b9c64a5",
  edited_later: false,
  hunks: [
    {
      index: 0,
      new_lines: 5,
      new_start: 1,
      old_lines: 5,
      old_start: 1,
    },
    {
      index: 1,
      new_lines: 4,
      new_start: 9,
      old_lines: 4,
      old_start: 9,
    },
  ],
  next_offset: null,
  offset: 0,
  orig_path: null,
  path: "notes.txt",
  text: "diff --git a/notes.txt b/notes.txt\nindex 624b469cb073d1245cfe818f6622ed2fa7b74606..8e03996e6f2ac9333189cbd2bc326a127743cc90 100644\n--- a/notes.txt\n+++ b/notes.txt\n@@ -1,5 +1,5 @@\n line 1\n-line 2\n+second line\n line 3\n line 4\n line 5\n@@ -9,4 +9,4 @@ line 8\n line 9\n line 10\n line 11\n-line 12\n+last line\n",
  too_large: false,
  total_bytes: 301,
} satisfies RpcResult<"scm.diff_file">;

export const scmStageParams = {
  expected: {
    branch: "main",
    head: "1a710a512e3e85257c397a95c99fd2bd6120c074",
    index_digest: "cfdbb2b095f4474628bc7ae66186d62ef2f87d2d2b187123083f7dc5fb7a556a",
  },
  hunks: {
    digest: "4a286f55a7b1242439321b16c9665193e3c8e98973a4fa7d91f94ab62b9c64a5",
    indices: [1],
    path: "notes.txt",
  },
} satisfies RpcParams<"scm.stage">;
export const scmStage = {
  skipped_repositories: [],
  state: {
    branch: "main",
    head: "1a710a512e3e85257c397a95c99fd2bd6120c074",
    index_digest: "5d9deccd937b839013042ea05938c70aad67c7857c1afee67d7412b824792cae",
  },
} satisfies RpcResult<"scm.stage">;

export const scmUnstageParams = {
  expected: {
    branch: "main",
    head: "1a710a512e3e85257c397a95c99fd2bd6120c074",
    index_digest: "5d9deccd937b839013042ea05938c70aad67c7857c1afee67d7412b824792cae",
  },
  paths: ["notes.txt"],
} satisfies RpcParams<"scm.unstage">;
export const scmUnstage = {
  state: {
    branch: "main",
    head: "1a710a512e3e85257c397a95c99fd2bd6120c074",
    index_digest: "cfdbb2b095f4474628bc7ae66186d62ef2f87d2d2b187123083f7dc5fb7a556a",
  },
} satisfies RpcResult<"scm.unstage">;

export const scmCommitParams = {
  expected: {
    branch: "main",
    head: "1a710a512e3e85257c397a95c99fd2bd6120c074",
    index_digest: "cfdbb2b095f4474628bc7ae66186d62ef2f87d2d2b187123083f7dc5fb7a556a",
  },
  message: "refactor: rename the file",
} satisfies RpcParams<"scm.commit">;
export const scmCommit = {
  oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
  skipped_hooks: [],
  state: {
    branch: "main",
    head: "6dc62ae849596cd655f501ec9f0f61870714bba9",
    index_digest: "37c35cf19136bc915248f6c4c54dcc445a6d4bcd88e8998babe9eaeba62ca137",
  },
} satisfies RpcResult<"scm.commit">;

export const scmBranchDiffParams = { target: { kind: "branch" } } satisfies RpcParams<"scm.diff">;
export const scmBranchDiff = {
  base: "1a710a512e3e85257c397a95c99fd2bd6120c074",
  base_name: "origin/main",
  digest: "c0fb930068bca9724bf1282e40ca93f15bfb0c7e4689de485958b2971a02cde1",
  files: [
    {
      additions: 0,
      binary: false,
      deletions: 0,
      edited_later: false,
      kind: "renamed",
      orig_path: "old.txt",
      path: "new.txt",
      selectable: true,
      submodule: false,
    },
  ],
  head: "6dc62ae849596cd655f501ec9f0f61870714bba9",
  next_offset: null,
  offset: 0,
  total: 1,
  truncated: false,
} satisfies RpcResult<"scm.diff">;

export const scmCreateBranchParams = {
  expected: {
    branch: "main",
    head: "6dc62ae849596cd655f501ec9f0f61870714bba9",
    index_digest: "37c35cf19136bc915248f6c4c54dcc445a6d4bcd88e8998babe9eaeba62ca137",
  },
  name: "topic",
  switch: false,
} satisfies RpcParams<"scm.create_branch">;
export const scmCreateBranch = {
  branch: "topic",
  oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
  state: {
    branch: "main",
    head: "6dc62ae849596cd655f501ec9f0f61870714bba9",
    index_digest: "37c35cf19136bc915248f6c4c54dcc445a6d4bcd88e8998babe9eaeba62ca137",
  },
} satisfies RpcResult<"scm.create_branch">;

export const scmPushPreview = {
  ahead: 1,
  behind: 0,
  branch: "main",
  commits: [
    {
      author: "Sample Author",
      committed_at: 1798086997,
      oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
      subject: "refactor: rename the file",
    },
  ],
  digest: "5dd1dfa859834cef9a1396a1677bbaa2e8b46fc1ee2f9dfa0377426908bfaaa3",
  oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
  remote: "origin",
  remote_branch: "main",
  remote_oid: "1a710a512e3e85257c397a95c99fd2bd6120c074",
  set_upstream: false,
  skipped_hooks: [],
  url: "/remotes/finapp.git",
} satisfies RpcResult<"scm.push_preview">;

export const scmPushParams = {
  branch: "main",
  digest: "5dd1dfa859834cef9a1396a1677bbaa2e8b46fc1ee2f9dfa0377426908bfaaa3",
  remote: "origin",
  remote_branch: "main",
} satisfies RpcParams<"scm.push">;
export const scmPush = {
  branch: "main",
  oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
  remote: "origin",
  remote_branch: "main",
  upstream_set: false,
  url: "/remotes/finapp.git",
} satisfies RpcResult<"scm.push">;

export const scmBranchesParams = { remote: true } satisfies RpcParams<"scm.branches">;
export const scmBranches = {
  branches: [
    {
      ahead: 0,
      behind: 0,
      committed_at: 1798086997,
      current: true,
      name: "main",
      oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
      remote: false,
      subject: "refactor: rename the file",
      upstream: "origin/main",
      upstream_gone: false,
    },
    {
      ahead: null,
      behind: null,
      committed_at: 1798086997,
      current: false,
      name: "topic",
      oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
      remote: false,
      subject: "refactor: rename the file",
      upstream: null,
      upstream_gone: false,
    },
    {
      ahead: null,
      behind: null,
      committed_at: 1798086997,
      current: false,
      name: "origin/main",
      oid: "6dc62ae849596cd655f501ec9f0f61870714bba9",
      remote: true,
      subject: "refactor: rename the file",
      upstream: null,
      upstream_gone: false,
    },
  ],
  current: "main",
  default_base: "origin/main",
  next_offset: null,
  offset: 0,
  remotes: [
    {
      fetch_url: "/remotes/finapp.git",
      name: "origin",
      push_url: "/remotes/finapp.git",
    },
  ],
  total: 3,
  truncated: false,
} satisfies RpcResult<"scm.branches">;

export const scmFetchParams = { remote: "origin", url: "/remotes/finapp.git" } satisfies RpcParams<"scm.fetch">;
export const scmFetch = {
  remote: "origin",
  total: 1,
  updated: [
    {
      after: "6dc62ae849596cd655f501ec9f0f61870714bba9",
      before: null,
      name: "origin/next",
    },
  ],
  url: "/remotes/finapp.git",
} satisfies RpcResult<"scm.fetch">;

export const scmSwitchBranchParams = {
  branch: "topic",
  expected: {
    branch: "main",
    head: "6dc62ae849596cd655f501ec9f0f61870714bba9",
    index_digest: "37c35cf19136bc915248f6c4c54dcc445a6d4bcd88e8998babe9eaeba62ca137",
  },
} satisfies RpcParams<"scm.switch">;
export const scmSwitchBranch = {
  previous: "main",
  state: {
    branch: "topic",
    head: "6dc62ae849596cd655f501ec9f0f61870714bba9",
    index_digest: "37c35cf19136bc915248f6c4c54dcc445a6d4bcd88e8998babe9eaeba62ca137",
  },
} satisfies RpcResult<"scm.switch">;
