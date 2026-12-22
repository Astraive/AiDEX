import { test } from "node:test";
import assert from "node:assert/strict";
import { describeApproval } from "./approvalDescriptions";

const patch = "--- a/src/auth.ts\n+++ b/src/auth.ts\n@@ -1 +1 @@\n-old\n+new\n";
const file = {
  path: "src/auth.ts",
  kind: "modified",
  additions: 1,
  deletions: 1,
  unified: patch,
  binary: false,
  truncated: false,
};
const request = (tool_name: string, args: unknown, preview: unknown = null, runtime_id: string | null = null) =>
  describeApproval({
    tool_name,
    arguments: args,
    arguments_truncated: false,
    preview,
    preview_truncated: false,
    runtime_id,
  });

test("a file change asks in plain words and carries the daemon's diff", () => {
  const view = request("fs_write", { path: "src/auth.ts", content: "new\n" }, { files: [file], files_omitted: 0 });
  assert.equal(view.question, "Allow AiDEX to change auth.ts?");
  assert.deepEqual(view.diffs, [{ path: "src/auth.ts", patch, additions: 1, deletions: 1, cut: false, note: undefined }]);
  assert.equal(view.rawOpen, false);
  assert.ok(view.raw.includes('"tool": "fs_write"'));
  assert.ok(!view.raw.includes("unified"), "the diff already shown is not repeated as JSON");
});

test("a new file, an edit, and a folder delete each say what happens", () => {
  const preview = { files: [{ ...file, kind: "created" }], files_omitted: 0 };
  assert.equal(request("fs_write", { path: "src/auth.ts" }, preview).action, "create auth.ts");
  assert.equal(request("fs_patch", { path: "src/auth.ts" }, preview).action, "edit auth.ts");
  assert.equal(request("fs_delete", { path: "old/cache", recursive: true }, preview).action, "delete old/cache and everything in it");
});

test("whatever the diff cannot show opens the raw request", () => {
  const view = (change: object, omitted = 0) =>
    request("fs_write", { path: "a" }, { files: [{ ...file, ...change }], files_omitted: omitted });
  for (const incomplete of [view({ binary: true, unified: null }), view({ truncated: true }), view({ unified: null }), view({}, 3)])
    assert.equal(incomplete.rawOpen, true);
  assert.ok(view({}, 3).notes.join(" ").includes("3 more files"));
  const none = request("fs_write", { path: "a", content: "x" });
  assert.equal(none.rawOpen, true);
  assert.ok(none.notes.join(" ").includes("No diff"));
  assert.ok(none.raw.includes('"content": "x"'));
});

test("a command shows the line, its folder, and what it is fed", () => {
  const view = request("shell_exec", { program: "npm", args: ["install", "a b"], cwd: "web", stdin: "yes\n" });
  assert.equal(view.question, "Allow AiDEX to run a command?");
  assert.deepEqual(view.sections, [
    { title: "Command, run in web", text: "npm install 'a b'" },
    { title: "Input sent to the command", text: "yes\n" },
  ]);
  assert.equal(request("shell_exec", { shell: true, command: "rm -rf x | cat" }).sections[0].text, "rm -rf x | cat");
});

test("commit, web page, and MCP requests name their target", () => {
  assert.equal(request("git_commit", { message: "fix: a", paths: ["a", "b"] }).action, "commit 2 files");
  assert.equal(request("web_fetch", { url: "https://example.com" }, { tool: "web.fetch" }).sections[0].text, "https://example.com");
  const mcp = request("mcp__github__create_issue", { title: "t" }, { tool: "mcp.call", server_name: "GitHub", server_tool: "create_issue" });
  assert.equal(mcp.action, "use create_issue from GitHub");
  assert.equal(mcp.rawOpen, true);
});

/** The preview of a push (`crates/harness/src/execution.rs`), with the destination the repository gives `origin`. */
const push = (resolved: object | null, external = false) =>
  request(
    "git_push",
    { remote: "origin", branch: "main", set_upstream: false },
    { tool: "git.push", destination: { remote: "origin", resolved, config_sha256: null, external } },
  );
const remote = {
  name: "origin",
  display: "https://github.com/example/app.git",
  transport: "https",
  host: "github.com",
  port: null,
  embeds_credentials: false,
  exact: true,
};

test("a push shows the address the remote leads to, not only its name", () => {
  const view = push(remote);
  assert.equal(view.action, "push main to origin");
  assert.deepEqual(view.sections, [{ title: "Address", text: "https://github.com/example/app.git" }]);
  assert.deepEqual(view.warnings, []);
  assert.equal(view.rawOpen, false);
  assert.ok(view.raw.includes('"destination"'));
});

test("a push whose address is unknown or not certain says so and opens the raw request", () => {
  const other = push({ ...remote, exact: false });
  assert.equal(other.sections[0].text, remote.display);
  assert.match(other.warnings.join(" "), /another address/);
  const outside = push({ ...remote, exact: false }, true);
  assert.equal(outside.sections[0].text, remote.display);
  assert.match(outside.warnings.join(" "), /outside this repository/);
  const unknown = [push(null), push(null, true), request("git_push", { remote: "origin", branch: "main" })];
  for (const view of unknown) {
    assert.deepEqual(view.sections, []);
    assert.match(view.warnings.join(" "), /cannot tell where/);
  }
  for (const view of [other, outside, ...unknown]) assert.equal(view.rawOpen, true);
});

test("an outside runtime's request and unexpected arguments are never paraphrased", () => {
  const outside = request("shell_exec", { program: "ls" }, null, "codex");
  assert.equal(outside.question, "Allow codex to use the tool shell_exec?");
  assert.equal(outside.rawOpen, true);
  const odd = request("fs_write", { target: "a" });
  assert.equal(odd.action, "use the tool fs_write");
  assert.equal(odd.rawOpen, true);
});

/** One entry of the preview `fs_delete` builds for a folder (`crates/tools/src/fs/delete.rs`). */
const listed = (path: string) => ({
  path,
  kind: "deleted",
  additions: 0,
  deletions: 0,
  unified: null,
  binary: false,
  truncated: false,
  before_sha256: null,
  after_sha256: null,
});

test("a folder delete says its files are deleted, never that no lines change", () => {
  const view = request(
    "fs_delete",
    { path: "src", recursive: true },
    { files: [listed("src/a.ts"), listed("src/b.ts")], files_omitted: 0 },
  );
  assert.equal(view.question, "Allow AiDEX to delete src and everything in it?");
  for (const diff of view.diffs) assert.equal(diff.note, "This file will be deleted. Its contents are not shown.");
  assert.deepEqual(view.notes, ["2 files"]);
});

test("only a modified file can have no line changes; an empty new file says so", () => {
  const note = (change: object) =>
    request("fs_write", { path: "a" }, { files: [{ ...listed("a"), ...change }], files_omitted: 0 }).diffs[0].note;
  assert.equal(note({ kind: "modified" }), "No lines change.");
  assert.equal(note({ kind: "created" }), "Empty file.");
  assert.equal(note({ truncated: true }), "This file will be deleted. It is too large to show.");
  assert.equal(note({ binary: true }), "This binary file will be deleted.");
});

// The daemon's own trimming of an approval (`bounded_value` in `crates/aidexd/src/methods/native_view.rs`),
// so these tests use the shapes the desktop really receives. Its maps are ordered by key.
const byKey = (value: object) => Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1));

function bounded(value: unknown, depth: number, nodes: { used: number }): unknown {
  nodes.used += 1;
  if (depth >= 4 || nodes.used >= 64) return "[truncated]";
  if (typeof value === "string") {
    const bytes = new TextEncoder().encode(value).slice(0, 512);
    // `stream` drops a character the cut split in two.
    return new TextDecoder().decode(bytes, { stream: true });
  }
  if (Array.isArray(value)) return value.slice(0, 8).map((item) => bounded(item, depth + 1, nodes));
  if (typeof value !== "object" || value === null) return value;
  return Object.fromEntries(byKey(value).slice(0, 16).map(([key, item]) => [key, bounded(item, depth + 1, nodes)]));
}

const ordered = (value: unknown) =>
  JSON.stringify(value, (_, item) =>
    typeof item === "object" && item !== null && !Array.isArray(item) ? Object.fromEntries(byKey(item)) : item,
  );

const trimmed = (tool_name: string, args: unknown, preview: unknown) => {
  const sent = bounded(args, 0, { used: 0 });
  const sentPreview = preview === null ? null : bounded(preview, 0, { used: 0 });
  return describeApproval({
    tool_name,
    arguments: sent,
    arguments_truncated: ordered(sent) !== ordered(args),
    preview: sentPreview,
    preview_truncated: ordered(sentPreview) !== ordered(preview),
    runtime_id: null,
  });
};

test("a patch the daemon cut is marked, and the raw request shows what was sent", () => {
  const body = (sign: string, word: string) =>
    Array.from({ length: 20 }, (_, line) => `${sign}const ${word}${line} = ${line};\n`).join("");
  const unified = `--- a/src/auth.ts\n+++ b/src/auth.ts\n@@ -1,20 +1,20 @@\n${body("-", "before")}${body("+", "after")}`;
  const view = trimmed("fs_patch", { path: "src/auth.ts" }, { files: [{ ...file, additions: 20, deletions: 20, unified }], files_omitted: 0 });
  assert.equal(view.diffs[0].cut, true);
  assert.equal(view.diffs[0].note, "This diff is cut short.");
  assert.equal(view.rawOpen, true);
  assert.ok(view.raw.includes('"preview"'));
  assert.ok(view.raw.includes("-const before0 = 0;"));
});

test("a patch that disagrees with the daemon's counts is cut, however short", () => {
  const view = request("fs_patch", { path: "a" }, { files: [{ ...file, additions: 40, deletions: 40 }], files_omitted: 0 });
  assert.equal(view.diffs[0].cut, true);
  assert.equal(view.rawOpen, true);
});

test("a trimmed folder delete lists no placeholder files and claims no totals", () => {
  const files = Array.from({ length: 40 }, (_, index) => listed(`src/file${index}.ts`));
  const view = trimmed("fs_delete", { path: "src", recursive: true }, { files, files_omitted: 0 });
  assert.equal(view.diffs.length, 6);
  assert.ok(view.diffs.every((diff) => diff.path.startsWith("src/file")));
  assert.deepEqual(view.notes, ["Some of this change may not be shown here."]);
  assert.equal(view.rawOpen, true);
  assert.ok(view.raw.includes('"preview"'));
});

test("trimmed arguments are labelled as cut, with no file count", () => {
  const paths = Array.from({ length: 20 }, (_, index) => `f${index}`);
  const commit = trimmed("git_commit", { message: "fix: a", paths }, null);
  assert.equal(commit.question, "Allow AiDEX to commit files?");
  assert.deepEqual(
    commit.sections.map((section) => section.title),
    ["Message (cut short)", "Files (cut short)"],
  );
  assert.equal(commit.rawOpen, true);
  const shell = trimmed("shell_exec", { program: "ls", args: paths }, null);
  assert.equal(shell.sections[0].title, "Command (cut short)");
  assert.equal(shell.rawOpen, true);
});
