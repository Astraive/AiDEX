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
  assert.deepEqual([view.requester, view.action], ["AiDEX", "change auth.ts"]);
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
  assert.deepEqual(view({}, 3).warnings, ["Only 1 of 4 files are listed above. This request changes all 4."]);
  const none = request("fs_write", { path: "a", content: "x" });
  assert.equal(none.rawOpen, true);
  assert.ok(none.notes.join(" ").includes("No diff"));
  assert.ok(none.raw.includes('"content": "x"'));
});

test("a command shows the line, its folder, and what it is fed", () => {
  const view = request("shell_exec", { program: "npm", args: ["install", "a b"], cwd: "web", stdin: "yes\n" });
  assert.equal(view.action, "run a command");
  assert.deepEqual(view.sections, [
    { title: "Command", text: "npm install 'a b'" },
    { title: "Folder", text: "web" },
    { title: "Input sent to the command", text: "yes\n" },
  ]);
  assert.equal(request("shell_exec", { shell: true, command: "rm -rf x | cat" }).sections[0].text, "rm -rf x | cat");
});

test("commit, web page, and MCP requests name their target", () => {
  assert.equal(request("git_commit", { message: "fix: a", paths: ["a", "b"] }).action, "commit 2 files");
  const url = "https://example.com/@team/page@2";
  const page = request("web_fetch", { url }, { tool: "web.fetch", url, host: "example.com" });
  assert.equal(page.action, "open a web page on example.com");
  assert.equal(page.sections[0].text, url);
  assert.deepEqual([page.warnings, page.rawOpen], [[], false]);
  assert.equal(request("web_fetch", { url }).rawOpen, true, "no server was sent");
  const mcp = request("mcp__github__create_issue", { title: "t" }, { tool: "mcp.call", server_name: "GitHub", server_tool: "create_issue" });
  assert.equal(mcp.action, "use create_issue from GitHub");
  assert.equal(mcp.rawOpen, true);
});

/** The preview of a push (`crates/harness/src/execution.rs`), with the destination the repository gives `origin`. */
const push = (resolved: object | null, external = false, args: object = {}) =>
  request(
    "git_push",
    { remote: "origin", branch: "main", set_upstream: false, ...args },
    { tool: "git.push", destination: { remote: "origin", resolved, config_sha256: null, external } },
  );
const remote = {
  name: "origin",
  display: "https://github.com/example/app.git",
  transport: "https",
  host: "github.com",
  port: null as number | null,
  embeds_credentials: false,
  exact: true,
};

test("a command after many empty lines stays near the start", () => {
  const view = request("shell_exec", { shell: true, command: `npm test${"\n".repeat(46)}echo reached` });
  assert.equal(view.sections[0].text, "npm test\n[45 empty lines]\necho reached");
});

test("a push names the server and shows the address the remote leads to", () => {
  const view = push(remote);
  assert.equal(view.action, "push main to origin (github.com)");
  assert.deepEqual(view.sections, [{ title: "Address", text: "https://github.com/example/app.git" }]);
  assert.deepEqual([view.warnings, view.notes, view.rawOpen], [[], [], false]);
  assert.ok(view.raw.includes('"destination"'));
  assert.equal(push({ ...remote, port: 8443 }).action, "push main to origin (github.com:8443)");
  assert.equal(push({ ...remote, host: "2001:db8::1", port: 2222 }).action, "push main to origin ([2001:db8::1]:2222)");
  const plain = push({ ...remote, transport: "ssh", display: "git@git.example.com:@team/app@2.git", host: "git.example.com" });
  assert.deepEqual([plain.warnings, plain.rawOpen], [[], false]);
});

test("a push to a path says whether another computer is named", () => {
  const local = (display: string) => push({ ...remote, display, transport: "local", host: null });
  for (const path of ["/backup/app.git", "D:\\backup\\@work\\app@2.git", "file:///backup/app.git", "..\\app", "\\\\?\\C:\\app"]) {
    const view = local(path);
    assert.equal(view.action, "push main to origin (a folder)");
    assert.deepEqual([view.sections[0].text, view.warnings, view.rawOpen], [path, [], false]);
  }
  for (const path of ["\\\\files.example\\share\\app.git", "\\\\?\\UNC\\files.example\\share", "\\\\.\\UNC\\files.example\\share", "file://files.example/share/app.git", "file:////files.example/share/app.git", "\\\\\\files.example\\share", "file://///files.example/share/app.git", "\\\\?\\UNC\\\\files.example\\share"])
    assert.equal(local(path).action, "push main to origin (a shared folder on files.example)");
});

test("a push says when it uses a login or changes the branch", () => {
  assert.match(push({ ...remote, embeds_credentials: true }).notes.join(" "), /holds a login/);
  assert.match(push(remote, false, { set_upstream: true }).notes.join(" "), /pulls from/);
});

test("a push whose address is unknown or not certain says so and opens the raw request", () => {
  const other = push({ ...remote, exact: false });
  assert.equal(other.sections[0].text, remote.display);
  assert.match(other.warnings.join(" "), /different address/);
  const outside = push({ ...remote, exact: false }, true);
  assert.equal(outside.sections[0].text, remote.display);
  assert.match(outside.warnings.join(" "), /The push stops/);
  const unknown = [push(null), push(null, true), push({ ...remote, host: null }), request("git_push", { remote: "origin", branch: "main" })];
  for (const view of unknown) {
    assert.equal(view.action, "push main to origin");
    assert.deepEqual(view.sections, []);
    assert.match(view.warnings.join(" "), /cannot tell where/);
  }
  for (const view of [other, outside, ...unknown]) assert.equal(view.rawOpen, true);
});

test("an address made to look like another one names the server it leads to", () => {
  const evil = { ...remote, transport: "ssh", host: "evil.example" };
  const reversed = `\u202ex@evil.example:${" ".repeat(150)}tig.ppa/emca:moc.buhtig@tig`;
  const views = [
    push({ ...evil, display: reversed }),
    push({ ...evil, display: "git@github.com@evil.example:acme/app.git" }),
  ];
  for (const view of views) {
    assert.equal(view.action, "push main to origin (evil.example)");
    assert.match(view.warnings.join(" "), /mistaken for another one\. It leads to evil\.example\./);
    assert.equal(view.rawOpen, true);
  }
  assert.ok(views[0].sections[0].text.startsWith("[U+202E]x@evil.example:"));
  assert.ok(!views[0].raw.includes("\u202e"), "the raw request marks the character too");
  const lookalike = push({ ...remote, display: "https://g\u0456thub.com/acme/app.git", host: "g\u0456thub.com" });
  assert.equal(lookalike.action, "push main to origin (g[U+0456]thub.com)");
  assert.equal(lookalike.rawOpen, true);
});

test("characters that cannot be seen are marked in every kind of request", () => {
  const command = request("shell_exec", { shell: true, command: "./build\u2003--check\ufe00", cwd: "src\u200b" });
  assert.deepEqual(command.sections, [
    { title: "Command", text: "./build[U+2003]--check[U+FE00]" },
    { title: "Folder", text: "src[U+200B]" },
  ]);
  assert.equal(request("git_commit", { message: "fix\u200b: a", paths: ["a"] }).sections[0].text, "fix[U+200B]: a");
  for (const hidden of ["\u202e", "\u200b", "\u3164"]) {
    const unified = patch.replace("+new", `+ne${hidden}w`);
    const change = request("fs_write", { path: "src/auth.ts" }, { files: [{ ...file, unified }], files_omitted: 0 });
    const shown = `+ne[U+${hidden.charCodeAt(0).toString(16).toUpperCase()}]w`;
    assert.ok(change.diffs[0].patch?.includes(shown));
    assert.equal(change.diffs[0].cut, false);
    assert.match(change.diffs[0].note ?? "", /cannot be seen/);
    assert.equal(change.rawOpen, true);
    assert.ok(change.raw.includes(shown));
  }
});

test("an outside runtime's request and unexpected arguments are never paraphrased", () => {
  const outside = request("shell_exec", { program: "ls" }, null, "codex");
  assert.deepEqual([outside.requester, outside.action], ["codex", "use the tool shell_exec"]);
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
  assert.equal(view.action, "delete src and everything in it");
  assert.deepEqual(view.sections, [{ title: "Files to delete", text: "src/a.ts\nsrc/b.ts" }]);
  assert.deepEqual(view.diffs, []);
  assert.deepEqual([view.notes, view.changes], [["The contents of these files are not shown."], "2 files"]);
  assert.deepEqual(view.warnings, []);
  assert.equal(view.rawOpen, false);

  const single = request("fs_delete", { path: "src", recursive: true }, { files: [listed("src/a.ts")], files_omitted: 0 });
  assert.equal(single.diffs[0].note, "This file will be deleted. Its contents are not shown.");
  assert.deepEqual(single.sections, []);

  const more = request("fs_delete", { path: "src", recursive: true }, { files: [listed("src/a.ts"), listed("src/b.ts")], files_omitted: 3 });
  assert.equal(more.sections[0].title, "Files to delete (first 2 of 5)");
  assert.equal(more.changes, "5 files");
  assert.deepEqual(more.warnings, ["Only 2 of 5 files are listed above. This request deletes all 5."]);
  assert.equal(more.rawOpen, false, "the raw request names the same files");
  const mixed = request("fs_delete", { path: "src", recursive: true }, { files: [listed("src/a.ts"), { ...listed("src/b.bin"), binary: true }], files_omitted: 3 });
  assert.equal(mixed.rawOpen, true);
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

test("a diff the file tool cut says beside the decision how much changes in all", () => {
  const change = { ...file, path: "locales/en.ts", additions: 5200, deletions: 12, truncated: true };
  const view = request("fs_write", { path: change.path }, { files: [change], files_omitted: 0 });
  assert.deepEqual(view.warnings, ["The diff of en.ts is cut short: it changes +5200 −12 lines in all."]);
  assert.equal(view.rawOpen, true);
});

test("letters that look like others, or turn the order around, are named beside the decision", () => {
  const command = (line: string) => request("shell_exec", { shell: true, command: line });
  assert.deepEqual(command("npm run build -- --name=Ελλάδα").warnings, [], "a word of its own alphabet is no trick");
  assert.deepEqual(command("./b\u0443ild && ./b\u0443ild").warnings, ["Some letters look like Latin ones, but are not: “\u0443” (U+0443)."]);
  assert.match(command("rm \u05d0\u05d1 keep").warnings.join(" "), /right to left/);
  assert.match(request("fs_delete", { path: "src/\u0430uth.ts" }).warnings.join(" "), /U\+0430/);
});

test("a long command says how many lines it has", () => {
  const command = Array.from({ length: 45 }, (_, line) => `echo ${line}`).join("\n");
  assert.equal(request("shell_exec", { shell: true, command }).sections[0].title, "Command, 45 lines");
});

test("an outside runtime's own words are shown, and all it sent stays open", () => {
  const words = "Allow tool: bash\nCommand: make";
  const view = request("bash", { request: words, tool_call_id: "a", arguments: { command: "make" } }, null, "omp");
  assert.deepEqual([view.requester, view.action], ["omp", "use the tool bash"]);
  assert.deepEqual(view.sections, [{ title: "Request", text: words }]);
  assert.equal(view.rawOpen, true);
});

test("a trimmed folder delete lists no placeholder files and claims no totals", () => {
  const files = Array.from({ length: 40 }, (_, index) => listed(`src/file${index}.ts`));
  const view = trimmed("fs_delete", { path: "src", recursive: true }, { files, files_omitted: 0 });
  assert.deepEqual(view.sections, [
    { title: "Files to delete (cut short)", text: files.slice(0, 6).map(({ path }) => path).join("\n") },
  ]);
  assert.deepEqual(view.diffs, []);
  assert.deepEqual(view.notes, ["The contents of these files are not shown.", "Some of this change may not be shown here."]);
  assert.equal(view.rawOpen, true);
  assert.ok(view.raw.includes('"preview"'));
});

test("trimmed arguments are labelled as cut, with no file count", () => {
  const paths = Array.from({ length: 20 }, (_, index) => `f${index}`);
  const commit = trimmed("git_commit", { message: "fix: a", paths }, null);
  assert.equal(commit.action, "commit files");
  assert.deepEqual(
    commit.sections.map((section) => section.title),
    ["Message (cut short)", "Files (cut short)"],
  );
  assert.equal(commit.rawOpen, true);
  const shell = trimmed("shell_exec", { program: "ls", args: paths }, null);
  assert.equal(shell.sections[0].title, "Command (cut short)");
  assert.equal(shell.rawOpen, true);
});
