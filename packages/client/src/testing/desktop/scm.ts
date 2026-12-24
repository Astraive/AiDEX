// The repository of the mock projects: small texts in the last commit, in the index and on disk,
// changed by the rules of the daemon (protocol/commands/scm.md).
import type {
  DiffTarget,
  HunkSelection,
  RepositoryState,
  ScmBranch,
  ScmFileChange,
  ScmPushPreview,
  ScmPushPreviewParams,
  ScmRefusal,
  ScmStageParams,
  ScmStatusEntry,
} from "../../dto/scm";
import type { ScmMethods } from "../../methods/scm";
import { pageOf, refuse, type Handlers } from "../handlers";
import { middlewareChange } from "./conversationRecords";
import { bytesOf } from "./nativeView";
import { applyHunks, diffTexts } from "./scmText";
import { msAgo, type DesktopState } from "./state";

/** `null`: the file is not there. */
type File = { path: string; head: string | null; index: string | null; disk: string | null };
type Change = { path: string; before: string | null; after: string | null };
type Commit = { oid: string; subject: string; committed_at: number; changes: Change[] };
/** A branch and its commits, latest first. */
type Branch = { name: string; upstream: string | null; commits: Commit[]; files: File[] };

const REMOTE_URL = "https://github.com/example/finapp-web.git";
const author = { name: "Sample Author", email: "author@example.com" };
const tests = `import { expect, test } from "bun:test";
import { withAuth } from "./auth";

test("refreshes an expired token", async () => {
  expect((await withAuth(expired, next)).status).toBe(200);
});
`;

/** A stable stand-in for a SHA-256 digest. */
function digest(value: unknown): string {
  let hash = 0x811c9dc5;
  for (const char of JSON.stringify(value)) hash = Math.imul(hash ^ char.charCodeAt(0), 0x01000193);
  return (hash >>> 0).toString(16).padStart(8, "0").repeat(8);
}

const refused = (
  kind: Parameters<typeof refuse>[0],
  reason: ScmRefusal,
  message: string,
): never => refuse(kind, message, { reason });

function repository() {
  const commit = (oid: string, subject: string, minutesAgo: number, changes: Change[] = []): Commit => ({
    oid: oid.padEnd(40, "0"),
    subject,
    committed_at: Math.floor(msAgo(minutesAgo) / 1000),
    changes,
  });
  const usage = { path: "src/routes/usage.ts", before: null, after: "export const usage = [];\n" };
  const main = [
    commit("41be09d2", "feat(api): add usage endpoint", 1500, [usage]),
    commit("c7720ff1", "chore: update dependencies", 2900),
  ];
  const { path, before, after } = middlewareChange;
  const session = { path: "src/lib/session.ts", before: "keep = false;\n", after: "keep = true;\n" };
  const fix = commit("9f31c2a7", "fix(auth): keep the session when a refresh fails", 300, [session]);
  const branches: Branch[] = [
    {
      name: "fix/token-refresh",
      upstream: "origin/fix/token-refresh",
      commits: [fix, ...main],
      files: [
        { path, head: before, index: before, disk: after },
        { path: "src/middleware/auth.test.ts", head: null, index: tests, disk: tests },
      ],
    },
    { name: "main", upstream: "origin/main", commits: main, files: [] },
  ];
  // Branches of the remote as of the last fetch.
  const remote = new Map([
    ["fix/token-refresh", main[0].oid],
    ["main", main[0].oid],
  ]);
  return { current: branches[0], branches, remote };
}

export function scmHandlers(state: DesktopState): Handlers<ScmMethods> {
  const repo = repository();
  const files = () => repo.current.files;
  const now = (): RepositoryState => ({
    head: repo.current.commits[0].oid,
    branch: repo.current.name,
    index_digest: digest([
      repo.current.commits[0].oid,
      files().filter(({ head, index }) => head !== index),
    ]),
  });
  const open = (workspace_id?: string) => {
    if (state.empty) refuse("invalid_params", "no workspace given and none is selected");
    if (workspace_id === "wsp_01NOTES")
      refused("not_found", "not_a_repository", "the workspace is not a git repository");
  };
  /** Refuse a change that was made for another state. */
  const expect = (workspace_id: string | undefined, expected: RepositoryState) => {
    open(workspace_id);
    const found = now();
    const keys = ["head", "branch", "index_digest"] as const;
    if (keys.some((key) => found[key] !== expected[key]))
      refused("conflict", "stale", "The repository is different now. Nothing was done; look again first.");
  };
  const letter = (from: string | null, to: string | null) =>
    from === to ? "." : from === null ? "A" : to === null ? "D" : "M";
  const entries = (): ScmStatusEntry[] =>
    files().flatMap(({ path, head, index, disk }): ScmStatusEntry[] => {
      const untracked = head === null && index === null;
      if (untracked && disk === null) return [];
      const letters = untracked
        ? { index: "?", worktree: "?" }
        : { index: letter(head, index), worktree: letter(index, disk) };
      if (letters.index === "." && letters.worktree === ".") return [];
      const kind = untracked ? "untracked" : "ordinary";
      return [{ path, orig_path: null, kind, ...letters, submodule: false, selectable: true }];
    });
  const branch = (name = repo.current.name): Branch =>
    repo.branches.find((candidate) => candidate.name === name) ??
    refused("not_found", "branch_not_found", `There is no branch \`${name}\`.`);
  /** The commits of `of` that the remote's branch `name` does not have. */
  const ahead = (of: Branch, name: string): Commit[] => {
    const known = of.commits.findIndex(({ oid }) => oid === repo.remote.get(name));
    return known < 0 ? of.commits : of.commits.slice(0, known);
  };

  const changes = (target: DiffTarget): Change[] => {
    const differ = (from: "head" | "index", to: "index" | "disk") =>
      files()
        .filter((file) => file[from] !== file[to])
        .map((file) => ({ path: file.path, before: file[from], after: file[to] }));
    switch (target.kind) {
      case "unstaged":
        return differ("index", "disk");
      case "staged":
        return differ("head", "index");
      case "branch":
        return ahead(repo.current, target.base?.replace(/^origin\//, "") ?? "main").flatMap(
          (commit) => commit.changes,
        );
      case "commit": {
        const found = repo.current.commits.find(({ oid }) => oid.startsWith(target.rev));
        const missing = `There is no commit or branch \`${target.rev}\`.`;
        return found?.changes ?? refused("not_found", "revision_not_found", missing);
      }
      case "turn": {
        const session = state.conversations.find(({ id }) => id === target.session_id);
        if (!session?.runs.some(({ id }) => id === target.run_id))
          return refused("not_found", "turn_not_found", "This conversation has no such turn.");
        const { path, before, after } = middlewareChange;
        return session.checkpoints
          .filter((checkpoint) => checkpoint.run_id === target.run_id && checkpoint.path === path)
          .slice(0, 1)
          .map(() => ({ path, before, after }));
      }
    }
  };
  const isUntracked = (target: DiffTarget, path: string): boolean =>
    target.kind === "unstaged" &&
    files().some((file) => file.path === path && file.head === null && file.index === null);
  const same = (expected: string | undefined, found: string) => {
    if (expected !== undefined && expected !== found)
      refused("conflict", "stale", "These changes are different now. Load them again.");
    return found;
  };

  const select = (
    params: Pick<ScmStageParams, "paths" | "hunks" | "all">,
    target: DiffTarget,
    move: (file: File, hunks?: HunkSelection) => void,
  ) => {
    const changed = changes(target).map(({ path }) => path);
    const wanted = params.hunks ? [params.hunks.path] : params.all ? changed : (params.paths ?? []);
    const at = (path: string) =>
      changed.filter((own) => own === path || own.startsWith(`${path}/`));
    if (wanted.length === 0 || wanted.some((path) => at(path).length === 0))
      refused("conflict", "no_changes", "there are no changes there");
    if (params.hunks) {
      const [change] = changes(target).filter(({ path }) => path === params.hunks?.path);
      same(params.hunks.digest, digest(change));
      if (change.before === null || change.after === null)
        refused("invalid_argument", "hunks_not_selectable", "This file can only be taken as a whole.");
    }
    const chosen = new Set(wanted.flatMap(at));
    for (const file of files()) if (chosen.has(file.path)) move(file, params.hunks);
    return { state: now() };
  };

  const preview = (params: ScmPushPreviewParams = {}): ScmPushPreview => {
    const local = branch(params.branch);
    const remote_branch = params.remote_branch ?? local.name;
    const commits = ahead(local, remote_branch);
    const plan = {
      remote: "origin",
      url: REMOTE_URL,
      branch: local.name,
      remote_branch,
      oid: local.commits[0].oid,
      remote_oid: repo.remote.get(remote_branch) ?? null,
    };
    if (params.remote !== undefined && params.remote !== plan.remote)
      refused("not_found", "remote_not_found", `There is no remote \`${params.remote}\`.`);
    return {
      ...plan,
      digest: digest(plan),
      ahead: commits.length,
      behind: 0,
      commits: commits.map(({ oid, subject, committed_at }) => ({
        oid,
        subject,
        author: author.name,
        committed_at,
      })),
      set_upstream: local.upstream === null,
      skipped_hooks: [],
    };
  };
  const listed = (local: Branch): ScmBranch => {
    const [latest] = local.commits;
    const { oid, subject, committed_at } = latest;
    const tracked = local.upstream !== null;
    return {
      name: local.name,
      remote: false,
      current: local === repo.current,
      oid,
      subject,
      committed_at,
      upstream: local.upstream,
      ahead: tracked ? ahead(local, local.name).length : null,
      behind: tracked ? 0 : null,
      upstream_gone: false,
    };
  };

  return {
    "scm.status": ({ workspace_id, ...paging } = {}) => {
      open(workspace_id);
      const all = entries();
      const { items, total, page } = pageOf(all, paging);
      const { upstream, ahead, behind } = listed(repo.current);
      return {
        state: now(),
        upstream,
        ahead,
        behind,
        operation: null,
        entries: items,
        total,
        offset: page.offset,
        next_offset: page.next_offset,
        staged: all.filter(({ index }) => index !== "." && index !== "?").length,
        unstaged: all.filter(({ worktree }) => worktree !== ".").length,
        conflicted: 0,
        identity: author,
        skipped_hooks: [],
      };
    },
    "scm.diff": ({ workspace_id, target, digest: expected, offset, limit }) => {
      open(workspace_id);
      const found = changes(target);
      const { items, total, page } = pageOf(found, { offset, limit });
      const committed = target.kind === "branch" || target.kind === "commit";
      const [head] = repo.current.commits;
      return {
        base: committed ? (repo.remote.get("main") ?? null) : target.kind === "staged" ? head.oid : null,
        base_name: target.kind === "branch" ? (target.base ?? "origin/main") : null,
        head: committed ? head.oid : null,
        files: items.map(({ path, before, after }): ScmFileChange => {
          const { additions, deletions } = diffTexts(path, before, after);
          const kind = before === null ? "added" : after === null ? "deleted" : "modified";
          return {
            path,
            orig_path: null,
            kind: isUntracked(target, path) ? "untracked" : kind,
            additions,
            deletions,
            binary: false,
            submodule: false,
            selectable: true,
            edited_later: false,
          };
        }),
        offset: page.offset,
        total,
        next_offset: page.next_offset,
        digest: same(expected, digest(found)),
        truncated: false,
      };
    },
    "scm.diff_file": ({ workspace_id, target, path, digest: expected }) => {
      open(workspace_id);
      const change =
        changes(target).find((candidate) => candidate.path === path) ??
        refused("conflict", "stale", `\`${path}\` has no changes here any more.`);
      const { hunks, ...patch } = diffTexts(path, change.before, change.after);
      const selectable =
        (target.kind === "unstaged" || target.kind === "staged") &&
        change.before !== null &&
        change.after !== null;
      return {
        path,
        orig_path: null,
        digest: same(expected, digest(change)),
        ...patch,
        offset: 0,
        next_offset: null,
        total_bytes: bytesOf(patch.text),
        binary: false,
        too_large: false,
        edited_later: false,
        hunks: selectable ? hunks : [],
      };
    },
    "scm.stage": ({ workspace_id, expected, ...params }) => {
      expect(workspace_id, expected);
      const staged = select(params, { kind: "unstaged" }, (file, hunks) => {
        file.index = hunks
          ? applyHunks(file.index, file.disk, (hunk) => hunks.indices.includes(hunk))
          : file.disk;
      });
      return { ...staged, skipped_repositories: [] };
    },
    "scm.unstage": ({ workspace_id, expected, ...params }) => {
      expect(workspace_id, expected);
      return select(params, { kind: "staged" }, (file, hunks) => {
        file.index = hunks
          ? applyHunks(file.head, file.index, (hunk) => !hunks.indices.includes(hunk))
          : file.head;
      });
    },
    "scm.commit": ({ workspace_id, expected, message }) => {
      expect(workspace_id, expected);
      const staged = changes({ kind: "staged" });
      if (staged.length === 0) refused("conflict", "no_changes", "Nothing is staged.");
      const committed_at = Math.floor(Date.now() / 1000);
      const oid = digest([message, staged, committed_at]).slice(0, 40);
      const [subject] = message.split("\n");
      repo.current.commits = [{ oid, subject, committed_at, changes: staged }, ...repo.current.commits];
      for (const file of files()) file.head = file.index;
      return { oid, state: now(), skipped_hooks: [] };
    },
    "scm.branches": ({ workspace_id, remote, ...paging } = {}) => {
      open(workspace_id);
      const commits = repo.branches.flatMap((local) => local.commits);
      const copies = [...repo.remote].map(([name, oid]): ScmBranch => {
        const { subject, committed_at } = commits.find((commit) => commit.oid === oid) ?? commits[0];
        const nothing = { upstream: null, ahead: null, behind: null, upstream_gone: false };
        const copy = { name: `origin/${name}`, remote: true, current: false };
        return { ...copy, oid, subject, committed_at, ...nothing };
      });
      const all = [...repo.branches.map(listed), ...(remote ? copies : [])].sort(
        (a, b) => (b.committed_at ?? 0) - (a.committed_at ?? 0),
      );
      const { items, total, page } = pageOf(all, paging);
      return {
        current: repo.current.name,
        default_base: "origin/main",
        branches: items,
        total,
        ...page,
        truncated: false,
        remotes: [{ name: "origin", fetch_url: REMOTE_URL, push_url: REMOTE_URL }],
      };
    },
    "scm.switch": ({ workspace_id, expected, branch: name }) => {
      expect(workspace_id, expected);
      const target = branch(name);
      const changed = entries().filter(({ kind }) => kind !== "untracked").length;
      if (changed > 0)
        refused(
          "conflict",
          "uncommitted_changes",
          `${changed} changed file(s) are not committed. Commit or undo the changes first.`,
        );
      const previous = repo.current.name;
      repo.current = target;
      return { state: now(), previous };
    },
    "scm.create_branch": ({ workspace_id, expected, name, switch: checkOut = true }) => {
      expect(workspace_id, expected);
      if (repo.branches.some((existing) => existing.name === name))
        refused("conflict", "branch_exists", `The branch \`${name}\` already exists.`);
      const created: Branch = { ...repo.current, name, upstream: null };
      repo.branches.push(created);
      // The changed files come along.
      if (checkOut) {
        repo.current.files = [];
        repo.current = created;
      } else created.files = [];
      return { state: now(), branch: name, oid: created.commits[0].oid };
    },
    "scm.fetch": ({ workspace_id, remote, url }) => {
      open(workspace_id);
      if (remote !== "origin")
        refused("not_found", "remote_not_found", `There is no remote \`${remote}\`.`);
      if (url !== REMOTE_URL)
        refused("conflict", "destination_changed", `\`${remote}\` leads to ${REMOTE_URL} now.`);
      return { remote, url, updated: [], total: 0 };
    },
    "scm.push_preview": ({ workspace_id, ...params } = {}) => {
      open(workspace_id);
      return preview(params);
    },
    "scm.push": ({ workspace_id, digest: expected, ...params }) => {
      open(workspace_id);
      const { digest: found, remote, url, set_upstream, remote_oid, oid, ...names } = preview(params);
      if (found !== expected)
        refused("conflict", "stale", "The branch or the remote is different now. Nothing was pushed.");
      if (remote_oid === oid && !set_upstream)
        refused("conflict", "nothing_to_push", `\`${remote}\` already has every commit.`);
      repo.remote.set(names.remote_branch, oid);
      if (set_upstream) branch(names.branch).upstream = `${remote}/${names.remote_branch}`;
      const { branch: pushed, remote_branch } = names;
      return { remote, url, branch: pushed, remote_branch, oid, upstream_set: set_upstream };
    },
  };
}
