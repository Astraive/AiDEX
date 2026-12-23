import type { FileContent, FileEntry, FileSearch, FileTree } from "../../dto/files";
import type { GitCommit, GitStatus } from "../../dto/git";
import type { Workspace } from "../../dto/workspace";
import type { WorkspaceMethods } from "../../methods/workspace";
import { find, refuse, type Handlers } from "../handlers";
import { middlewareChange } from "./conversationRecords";
import { hostProfile } from "./drive";
import { AFTER, bytesOf } from "./nativeView";
import { isoAgo, type DesktopState } from "./state";

/** Why a project whose folder is gone is unavailable (crates/workspace/src/registry/mod.rs). */
const MISSING_ROOT = "the root directory does not exist on this host";

type Details = { openedMinutesAgo: number | null; available?: boolean; git?: boolean };

const project = (
  id: string,
  name: string,
  type: "host" | "drive",
  path: string,
  { openedMinutesAgo, available = true, git = true }: Details,
): Workspace => ({
  id,
  name,
  kind: { type },
  root: { type, path },
  created_at: isoAgo(60 * 24 * 20),
  last_opened_at: openedMinutesAgo === null ? null : isoAgo(openedMinutesAgo),
  path,
  availability: available
    ? { state: "available" }
    : { state: "unavailable", reason: MISSING_ROOT },
  repository: available && git ? { vcs: "git", root: path, is_workspace_root: true } : null,
});

const projects: Workspace[] = [
  project("wsp_01AIDEX", "aidex", "drive", "E:\\workspaces\\aidex", { openedMinutesAgo: 12 }),
  project("wsp_01LATTICE", "lattice-graph", "drive", "E:\\workspaces\\lattice-graph", {
    openedMinutesAgo: 60 * 22,
  }),
  project("wsp_01FINAPP", "finapp-web", "host", "C:\\Projects\\finapp-web", {
    openedMinutesAgo: 60 * 4,
  }),
  project("wsp_01NOTES", "research-notes", "drive", "E:\\workspaces\\research-notes", {
    openedMinutesAgo: null,
    git: false,
  }),
  project("wsp_01OLD", "legacy-billing-service", "host", "C:\\Projects\\legacy-billing-service", {
    openedMinutesAgo: 60 * 24 * 9,
    available: false,
  }),
];

/** The files that can be read; every other one is not there. */
const texts: Record<string, string> = {
  "README.md": "# finapp-web\n\nThe web client and public API of the finance app.\n",
  "package.json": '{\n  "name": "finapp-web",\n  "private": true\n}\n',
  "tsconfig.json": '{\n  "compilerOptions": { "strict": true }\n}\n',
  [middlewareChange.path]: middlewareChange.after,
};
const entry = (path: string): FileEntry => {
  const text = texts[path];
  return text === undefined
    ? { path, kind: "directory", size: null }
    : { path, kind: "file", size: bytesOf(text) };
};
const tree: FileTree = {
  path: "",
  entries: [".github", "src", "tests", "README.md", "package.json", "tsconfig.json"].map(entry),
  truncated: false,
  unsupported_names: 0,
};

function file(path: string): FileContent {
  const content = texts[path] ?? refuse("not_found", `\`${path}\` does not exist in the workspace`);
  return {
    path,
    size: bytesOf(content),
    sha256: AFTER,
    binary: false,
    lossy_utf8: false,
    content,
    start_line: 1,
    end_line: content.trimEnd().split("\n").length,
    truncated: false,
    next_line: null,
  };
}

const search: FileSearch = {
  matches: [
    {
      path: "src/lib/token.ts",
      line: 12,
      text: "export async function refresh(token: Token)",
      before: [],
      after: [],
    },
  ],
  files_searched: 214,
  skipped: { binary: 3, too_large: 0, sensitive: 1, unreadable: 0 },
  truncated: false,
};

const gitStatus: GitStatus = {
  branch: {
    oid: "9f31c2a700000000000000000000000000000000",
    head: "fix/token-refresh",
    upstream: "origin/fix/token-refresh",
    ahead: 1,
    behind: 0,
  },
  entries: [
    {
      path: "src/middleware/auth.ts",
      orig_path: null,
      kind: "ordinary",
      index: ".",
      worktree: "M",
    },
    {
      path: "src/middleware/auth.test.ts",
      orig_path: null,
      kind: "ordinary",
      index: "A",
      worktree: ".",
    },
  ],
  truncated: false,
};

const commit = (oid: string, subject: string, minutesAgo: number): GitCommit => ({
  oid: oid.padEnd(40, "0"),
  parents: [],
  author_name: "Sample Author",
  author_email: "author@example.com",
  authored_at: isoAgo(minutesAgo),
  subject,
});
const commits = [
  commit("9f31c2a7", "fix(auth): keep the session when a refresh fails", 300),
  commit("41be09d2", "feat(api): add usage endpoint", 1500),
  commit("c7720ff1", "chore: update dependencies", 2900),
];

export function workspaceHandlers(state: DesktopState): Handlers<WorkspaceMethods> {
  let workspaces = state.empty ? [] : projects;
  let selected = state.empty ? null : "wsp_01FINAPP";
  const byId = (id: string) => find(workspaces, (workspace) => workspace.id === id, "workspace");
  /** The project whose folder is read, by default the selected one, or the daemon's refusal. */
  const opened = (id: string | null = selected): Workspace => {
    if (id === null) return refuse("conflict", "no workspace selected");
    const workspace = byId(id);
    if (workspace.availability.state === "available") return workspace;
    return refuse(
      "unavailable",
      `workspace \`${workspace.name}\` is unavailable: ${workspace.availability.reason}`,
    );
  };
  const repository = (id?: string) =>
    opened(id).repository ??
    refuse("conflict", "the workspace root is not the root of a git repository");
  const add = (workspace: Workspace) => {
    workspaces = [workspace, ...workspaces];
    selected = workspace.id;
    return workspace;
  };

  return {
    "workspace.list": () => ({ workspaces, selected }),
    "workspace.get": ({ id }) => byId(id),
    "workspace.selected": () => ({ workspace: selected === null ? null : byId(selected) }),
    "workspace.select": ({ id_or_name }) => {
      const workspace = find(
        workspaces,
        ({ id, name }) => id === id_or_name || name === id_or_name,
        "workspace",
      );
      selected = workspace.id;
      return workspace;
    },
    "workspace.add": ({ path, name = path.split(/[\\/]/).pop() ?? path }) =>
      add(project(`wsp_${name}`, name, "host", path, { openedMinutesAgo: 0 })),
    "workspace.create_drive": ({ name }) =>
      add(project(`wsp_${name}`, name, "drive", `E:\\workspaces\\${name}`, { openedMinutesAgo: 0 })),
    "workspace.remove": ({ id, delete_data }) => {
      const workspace = byId(id);
      workspaces = workspaces.filter((existing) => existing !== workspace);
      if (selected === id) selected = null;
      return { workspace, deleted_data: delete_data };
    },
    "workspace.files.tree": ({ workspace_id, path }) => {
      opened(workspace_id);
      return path ? { ...tree, path, entries: [] } : tree;
    },
    "workspace.files.read": ({ workspace_id, path }) => {
      opened(workspace_id);
      return file(path);
    },
    "workspace.files.search": ({ workspace_id }) => {
      opened(workspace_id);
      return search;
    },
    "workspace.git.status": ({ workspace_id }) => {
      repository(workspace_id);
      return gitStatus;
    },
    "workspace.git.log": ({ workspace_id }) => {
      repository(workspace_id);
      return { commits, truncated: false };
    },
    "workspace.environment": () => hostProfile,
  };
}
