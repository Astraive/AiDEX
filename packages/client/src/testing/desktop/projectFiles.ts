// The files of the mock project: what can be read, and the folders those files are in. Paths and
// limits follow crates/tools/src/fs/{list,read}.rs.
import type {
  FileContent,
  FileEntry,
  FileReadParams,
  FileSearch,
  FileTree,
} from "../../dto/files";
import { refuse } from "../handlers";
import { serverEdit } from "./approvalRecords";
import { cors, middlewareChange } from "./conversationRecords";
import { AFTER, bytesOf } from "./nativeView";

const token = `import { api } from "./api";

export type Token = { access: string; refresh: string; expiresAt: number };

/** Tokens are renewed this long before they run out. */
const MARGIN_MS = 30_000;

export const expired = (token: Token): boolean =>
  token.expiresAt - MARGIN_MS <= Date.now();

/** The server accepts each refresh token once, so callers have to share one request. */
export async function refresh(token: Token) {
  const response = await api.post("/auth/refresh", { token: token.refresh });
  return (await response.json()) as Token;
}
`;

const middlewareTest = `import { expect, test } from "bun:test";
import { withAuth } from "./auth";
import { expiredRequest, ok, refreshes } from "./testing";

test("refreshes an expired token", async () => {
  expect((await withAuth(expiredRequest(), ok)).status).toBe(200);
});

test("shares one refresh between concurrent requests", async () => {
  await Promise.all([withAuth(expiredRequest(), ok), withAuth(expiredRequest(), ok)]);
  expect(refreshes()).toBe(1);
});
`;

/** Files by path. A path that is not here does not exist. */
const texts: Record<string, string> = {
  ".github/workflows/ci.yml":
    "name: ci\non: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: bun test\n",
  "README.md": "# finapp-web\n\nThe web client and public API of the finance app.\n",
  "package.json": '{\n  "name": "finapp-web",\n  "private": true\n}\n',
  "src/lib/token.ts": token,
  [middlewareChange.path]: middlewareChange.after,
  "src/middleware/auth.test.ts": middlewareTest,
  [cors.path]: cors.text,
  [serverEdit.path]: serverEdit.before ?? "",
  "tests/health.test.ts":
    'import { expect, test } from "bun:test";\n\ntest("the API answers", async () => {\n  expect((await fetch("http://localhost:3000/health")).status).toBe(200);\n});\n',
  "tsconfig.json": '{\n  "compilerOptions": { "strict": true }\n}\n',
};

/** The direct children of a folder, sorted by name as the daemon walks them. */
function childrenOf(folder: string): FileEntry[] {
  const prefix = folder && `${folder}/`;
  const names = Object.keys(texts)
    .filter((path) => path.startsWith(prefix))
    .map((path) => path.slice(prefix.length).split("/")[0]);
  return [...new Set(names)].sort().map((name) => {
    const path = prefix + name;
    const text = texts[path];
    return text === undefined
      ? { path, kind: "directory", size: null }
      : { path, kind: "file", size: bytesOf(text) };
  });
}

export function projectTree(path = ""): FileTree {
  const entries = childrenOf(path);
  if (!entries.length)
    refuse("invalid_params", `\`${path}\` is a missing entry, not a directory`);
  return { path, entries, truncated: false, unsupported_names: 0 };
}

export function projectFile({
  path,
  start_line = 1,
  max_lines = Infinity,
}: FileReadParams): FileContent {
  const text = texts[path] ?? refuse("not_found", `\`${path}\` does not exist in the workspace`);
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const shown = lines.slice(start_line - 1, start_line - 1 + max_lines);
  const end_line = shown.length ? start_line - 1 + shown.length : 0;
  const truncated = end_line > 0 && end_line < lines.length;
  return {
    path,
    size: bytesOf(text),
    sha256: AFTER,
    binary: false,
    lossy_utf8: false,
    content: shown.join(""),
    start_line,
    end_line,
    truncated,
    next_line: truncated ? end_line + 1 : null,
  };
}

export const projectSearch: FileSearch = {
  matches: [
    {
      path: "src/lib/token.ts",
      line: 12,
      text: "export async function refresh(token: Token) {",
      before: [],
      after: [],
    },
  ],
  files_searched: 214,
  skipped: { binary: 3, too_large: 0, sensitive: 1, unreadable: 0 },
  truncated: false,
};
