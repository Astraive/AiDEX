import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  commandCall,
  fileCalls,
  limiterFile,
  serverEdit,
  type ReviewedChange,
} from "./approvalRecords";
import { bytesOf } from "./nativeView";

type Preview = { files: { path: string; unified: string; additions: number; deletions: number }[] };

/** Applies a unified diff, checking every hunk header against the lines below it. */
function applyDiff(before: string, unified: string): string {
  const source = before.split("\n");
  const [from, to, ...lines] = unified.replace(/\n$/, "").split("\n");
  assert.match(from, /^--- /);
  assert.match(to, /^\+\+\+ /);
  const result: string[] = [];
  let next = 0;
  while (lines.length) {
    const header = lines.shift() ?? "";
    const range = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(header);
    assert.ok(range, `a hunk header, not: ${header}`);
    const count = (group: string | undefined) => (group === undefined ? 1 : Number(group));
    const start = Number(range[1]) - (count(range[2]) ? 1 : 0);
    result.push(...source.slice(next, start));
    next = start;
    const written = result.length;
    assert.equal(Number(range[3]), written + 1, `where the new text starts: ${header}`);
    while (lines.length && !lines[0].startsWith("@@")) {
      const line = lines.shift() ?? "";
      const text = line.slice(1);
      if (line[0] !== "+") assert.equal(source[next++], text, `unchanged or removed line: ${line}`);
      if (line[0] !== "-") result.push(text);
    }
    assert.equal(next - start, count(range[2]), `lines removed or kept: ${header}`);
    assert.equal(result.length - written, count(range[4]), `lines added or kept: ${header}`);
  }
  return [...result, ...source.slice(next)].join("\n");
}

const changed = ({ unified }: ReviewedChange, sign: string): number =>
  unified
    .split("\n")
    .slice(2)
    .filter((line) => line.startsWith(sign)).length;

const calls = [...fileCalls("run_APPROVAL"), commandCall("run_COMMAND")];
const [edit, newFile, command] = calls.map(({ approval }) => approval);
const fileOf = ({ preview }: { preview: unknown }) => (preview as Preview).files[0];

describe("the approvals of the live drive", () => {
  it("previews file changes with diffs that apply", () => {
    for (const change of [serverEdit, limiterFile]) {
      assert.equal(applyDiff(change.before ?? "", change.unified), change.after);
      assert.equal(changed(change, "+"), change.additions);
      assert.equal(changed(change, "-"), change.deletions);
    }
  });

  it("asks for the edits its preview shows", () => {
    const { edits } = edit.arguments as { edits: { old: string; new: string }[] };
    const edited = edits.reduce(
      (text, { old, new: replacement }) => {
        assert.equal(text.split(old).length, 2, `one match for ${old}`);
        return text.replace(old, () => replacement);
      },
      serverEdit.before ?? "",
    );
    assert.equal(edited, serverEdit.after);
  });

  it("sends a short request whole", () => {
    assert.equal(command.preview, null);
    assert.equal(fileOf(edit).unified, serverEdit.unified);
    for (const { arguments_truncated, preview_truncated } of [command, edit]) {
      assert.equal(arguments_truncated, false);
      assert.equal(preview_truncated, false);
    }
  });

  it("trims a long request the way the daemon does", () => {
    assert.equal(newFile.arguments_truncated, true);
    assert.equal(newFile.preview_truncated, true);
    const { content } = newFile.arguments as { content: string };
    const { unified, additions } = fileOf(newFile);
    for (const [sent, whole] of [
      [content, limiterFile.after],
      [unified, limiterFile.unified],
    ]) {
      assert.equal(bytesOf(sent), 512);
      assert.ok(whole.startsWith(sent) && whole !== sent);
    }
    // The counts still describe the whole file.
    assert.equal(additions, limiterFile.additions);
    assert.ok(newFile.arguments_bytes > bytesOf(limiterFile.after));
  });

  it("asks for the call that was made", () => {
    for (const { call, approval } of calls) {
      assert.equal(approval.tool_name, call.name);
      if (call.arguments_truncated) continue;
      const checked = Object.keys(approval.arguments as object);
      for (const name of Object.keys(JSON.parse(call.arguments) as object))
        assert.ok(checked.includes(name), `${call.name} is asked for with its ${name}`);
    }
  });
});
