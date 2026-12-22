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
  describeApproval({ tool_name, arguments: args, preview, runtime_id });

test("a file change asks in plain words and carries the daemon's diff", () => {
  const view = request("fs_write", { path: "src/auth.ts", content: "new\n" }, { files: [file], files_omitted: 0 });
  assert.equal(view.question, "Allow AiDEX to change auth.ts?");
  assert.deepEqual(view.diffs, [{ path: "src/auth.ts", patch, additions: 1, deletions: 1, note: undefined }]);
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

test("commit, push, web page, and MCP requests name their target", () => {
  assert.equal(request("git_commit", { message: "fix: a", paths: ["a", "b"] }).action, "commit 2 files");
  assert.equal(request("git_push", { branch: "main" }).action, "push main to origin");
  assert.equal(request("web_fetch", { url: "https://example.com" }, { tool: "web.fetch" }).sections[0].text, "https://example.com");
  const mcp = request("mcp__github__create_issue", { title: "t" }, { tool: "mcp.call", server_name: "GitHub", server_tool: "create_issue" });
  assert.equal(mcp.action, "use create_issue from GitHub");
  assert.equal(mcp.rawOpen, true);
});

test("an outside runtime's request and unexpected arguments are never paraphrased", () => {
  const outside = request("shell_exec", { program: "ls" }, null, "codex");
  assert.equal(outside.question, "Allow codex to use the tool shell_exec?");
  assert.equal(outside.rawOpen, true);
  const odd = request("fs_write", { target: "a" });
  assert.equal(odd.action, "use the tool fs_write");
  assert.equal(odd.rawOpen, true);
});
