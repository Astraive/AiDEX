import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { CODING_TOOL_NAMES, describeTool, toolDetail, type CodingToolName } from "./toolDescriptions";

/** A workspace tool result as history stores it (`crates/harness/src/tool_view.rs`). */
const envelope = (content: unknown, diffStats?: unknown) =>
  JSON.stringify({
    summary: "done",
    content,
    ...(diffStats ? { diff_stats: diffStats } : { diff: null }),
    changes: [],
    warnings: [],
  });
const describe = (name: CodingToolName, args: unknown, result?: string, pending: "running" | "missing" = "running") =>
  describeTool({ name, arguments: JSON.stringify(args) }, { text: result, pending });

const written = { files: [{ path: "src/a.ts", kind: "modified", additions: 2, deletions: 1, binary: false }], files_omitted: 0 };

/** Every tool name with typical arguments and result, and the line it must read as. */
const cases: Record<CodingToolName, [args: unknown, content: unknown, line: string]> = {
  fs_read: [{ path: "src/a.ts" }, { path: "src/a.ts", content: "x\n", start_line: 1, end_line: 11, truncated: false }, "Read | src/a.ts | 11 lines"],
  fs_list: [{ path: "src" }, { path: "src", entries: [{ path: "src/a.ts", kind: "file" }], truncated: false }, "Listed | src | 1 entry"],
  fs_glob: [{ pattern: "**/*.ts" }, { pattern: "**/*.ts", matches: [{ path: "a.ts" }, { path: "b.ts" }], truncated: true }, "Found files | **/*.ts | 2+ files"],
  fs_search: [{ pattern: "refresh", path: "src" }, { matches: [{ path: "src/a.ts", line: 3, text: "refresh()" }] }, "Searched for | refresh in src | 1 match"],
  fs_write: [{ path: "src/a.ts", content: "x" }, { path: "src/a.ts", changed: true, additions: 2, deletions: 1 }, "Wrote | src/a.ts | +2 −1"],
  fs_patch: [{ path: "src/a.ts", edits: [] }, { path: "src/a.ts", additions: 5, deletions: 5 }, "Edited | src/a.ts | +5 −5"],
  fs_delete: [{ path: "old", recursive: true }, { path: "old", kind: "directory", files_deleted: 3 }, "Deleted | old | 3 files"],
  git_status: [{}, { branch: { head: "main" }, entries: [{ path: "a", index: ".", worktree: "M" }] }, "Checked Git status |  | 1 changed file"],
  git_diff: [{ mode: "staged" }, { diff: "", files: [] }, "Read changes | staged changes | 0 files"],
  git_log: [{ rev: "main" }, { commits: [{ oid: "abc", subject: "s" }], truncated: false }, "Read Git history | main | 1 commit"],
  git_show: [{ rev: "HEAD~1" }, { commit: null, diff: "", files: [{ path: "a" }] }, "Read commit | HEAD~1 | 1 file"],
  git_branch: [{}, { current: "main", branches: [{ name: "main", current: true }] }, "Listed branches |  | 1 branch"],
  git_commit: [{ message: "fix: a\n\nbody", paths: ["a"] }, { oid: "0123456789abcdef", paths: ["a"] }, "Committed | fix: a … | 01234567"],
  git_push: [{ branch: "main" }, { remote: "origin", branch: "main", report: ["ok"] }, "Pushed | main to origin | "],
  shell_exec: [{ program: "bun", args: ["test", "src dir"] }, { exit_code: 0, signal: null, timed_out: false, stdout: "ok", stderr: "", duration_ms: 214 }, "Ran | bun test 'src dir' | exit 0 · 214 ms"],
  agent_spawn: [{ prompt: "Review the patch" }, { child_run_id: "run_1", status: "running" }, "Started sub-agent | Review the patch | "],
  agent_result: [{ run_id: "run_1" }, { run_id: "run_1", status: "completed", content: "All good" }, "Checked sub-agent |  | finished"],
  agent_orchestrate: [{ nodes: [{ role: "worker", prompt: "a" }, { role: "verifier", prompt: "b" }] }, { graph_id: "g", status: "pending", task_count: 2 }, "Planned sub-agent tasks | 2 tasks | 2 tasks"],
};

for (const name of CODING_TOOL_NAMES) {
  test(`${name} reads as a title, target, and result`, () => {
    const [args, content, line] = cases[name];
    // Engine tools store their output bare; workspace tools store an envelope.
    const result = name.startsWith("agent_")
      ? JSON.stringify(content)
      : envelope(content, ["fs_write", "fs_patch", "fs_delete"].includes(name) ? written : undefined);
    const tool = describe(name, args, result);
    assert.equal(`${tool.title} | ${tool.target ?? ""} | ${tool.facts.join(" · ")}`, line);
    assert.equal(tool.status, "completed");
    const shown = JSON.stringify([tool, toolDetail(name, JSON.stringify(args), result).sections]);
    assert.ok(!shown.includes("call_id") && !shown.includes("diff_stats"), "internal envelope fields are not shown");
    assert.equal(describe(name, args).status, "running");
    assert.equal(describe(name, args, undefined, "missing").statusText, "No result");
  });
}

test("every built-in workspace tool of the daemon has a description", () => {
  const source = readFileSync(resolve(__dirname, "../../../../crates/tools/src/builtin.rs"), "utf8");
  const list = /BUILTIN_TOOL_IDS[^=]*=\s*\[([^\]]+)\]/.exec(source)![1];
  const ids = [...list.matchAll(/"([a-z_.]+)"/g)].map(([, id]) => id.replace(/\./g, "_"));
  assert.ok(ids.length > 10);
  for (const id of ids) assert.ok((CODING_TOOL_NAMES as readonly string[]).includes(id), id);
});

test("a command that exits non-zero, times out, or is stopped reads as failed with its exit code", () => {
  const run = (content: object) => describe("shell_exec", { command: "make", shell: true }, envelope(content));
  const failed = run({ exit_code: 2, signal: null, timed_out: false, stderr: "boom" });
  assert.deepEqual([failed.title, failed.status, failed.statusText, failed.exitCode], ["Ran", "failed", "Exit 2", 2]);
  assert.equal(run({ exit_code: null, signal: 9, timed_out: true }).statusText, "Timed out");
  assert.equal(run({ exit_code: null, signal: 9, timed_out: false }).statusText, "Stopped by signal 9");
});

test("a cut-off result still gives the exit code, and output that mentions one is not mistaken for it", () => {
  const whole = envelope({ duration_ms: 5, exit_code: 1, signal: null, stdout: 'printed "exit_code": 0 '.repeat(50) });
  const tool = describe("shell_exec", { program: "bun" }, whole.slice(0, 120));
  assert.equal(tool.exitCode, 1);
  assert.equal(tool.statusText, "Exit 1");
  assert.ok(toolDetail("shell_exec", "{}", whole.slice(0, 120)).notes.join(" ").includes("cut off"));
});

test("a call that did not happen says why and keeps the plain verb", () => {
  for (const [result, words] of [
    ["Tool execution denied by user.", "Denied"],
    ["Tool refused: outside the project", "Refused"],
    ["Tool interrupted or approval expired; no automatic retry.", "Interrupted"],
    [JSON.stringify({ is_error: true, code: "x", message: "no such file", effect: "not_started" }), "Not run"],
  ]) {
    const tool = describe("fs_patch", { path: "a" }, result);
    assert.deepEqual([tool.title, tool.status, tool.statusText], ["Edit", "failed", words]);
  }
  assert.ok(toolDetail("fs_patch", "{}", JSON.stringify({ is_error: true, message: "no such file" })).sections.some((s) => s.text === "no such file"));
});

test("a failed sub-agent is a failed row", () => {
  const tool = describe("agent_result", { run_id: "r" }, JSON.stringify({ run_id: "r", status: "failed", content: "" }));
  assert.equal(tool.statusText, "Sub-agent failed");
});

test("arguments that are cut off still name the file", () => {
  const tool = describeTool(
    { name: "fs_write", arguments: '{"path":"src/big.ts","content":"aaaa' },
    { text: undefined, pending: "running" },
  );
  assert.equal(tool.target, "src/big.ts");
});
