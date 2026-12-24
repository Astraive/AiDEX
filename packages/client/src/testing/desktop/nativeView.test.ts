import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { approval, approvalContent, bytesOf, call, message } from "./nativeView";

const request = (args: unknown) => approval("approval_1", "run_1", "fs_patch", args, null);

describe("what the mock sends of a conversation", () => {
  it("cuts long messages and arguments on a whole character, keeping their real size", () => {
    const text = "é".repeat(3000);
    const long = message(0, "user", `a${text}`);
    assert.equal(long.content, `a${"é".repeat(2047)}`);
    assert.equal(long.content_bytes, 6001);
    assert.equal(long.content_truncated, true);
    const { arguments: args, arguments_truncated } = call("c1", "fs_write", { content: text });
    assert.ok(bytesOf(args) <= 1024);
    assert.equal(arguments_truncated, true);
  });

  it("sends short ones as they are", () => {
    const short = message(0, "user", "Hi");
    assert.deepEqual([short.content, short.content_truncated], ["Hi", false]);
    assert.deepEqual(request({ b: 1, a: [null, "x"] }).arguments, { a: [null, "x"], b: 1 });
    assert.equal(request({ a: 1 }).arguments_truncated, false);
  });

  it("limits how much of a request is sent, and says so", () => {
    const listed = request({ paths: Array.from({ length: 9 }, (_, index) => `f${index}`) });
    assert.equal((listed.arguments as { paths: string[] }).paths.length, 8);
    const deep = request({ a: { b: { c: { d: "too deep" } } } });
    assert.deepEqual(deep.arguments, { a: { b: { c: { d: "[truncated]" } } } });
    const files = Array.from({ length: 8 }, () => ({
      a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7, h: 8,
    }));
    const wide = request({ files });
    assert.ok(JSON.stringify(wide.arguments).includes("[truncated]"));
    for (const { arguments_truncated } of [listed, deep, wide])
      assert.equal(arguments_truncated, true);
  });

  it("pages through the whole request without splitting a character", () => {
    const args = { path: "a.ts", content: `é漢🦀${"x".repeat(2000)}` };
    const record = approval("approval_1", "run_1", "fs_write", args, null);
    let text = "";
    let offset: number | null = 0;
    while (offset !== null) {
      const page = approvalContent(record, "arguments", { offset, limit: 7 });
      assert.ok(bytesOf(page.content) <= 7);
      assert.deepEqual([page.offset, page.total_bytes], [offset, record.arguments_bytes]);
      text += page.content;
      offset = page.next_offset;
    }
    // The keys are in order, as the daemon writes them.
    assert.equal(text, JSON.stringify({ content: args.content, path: args.path }));

    const whole = approvalContent(record, "arguments");
    assert.deepEqual([whole.content, whole.truncated], [text, false]);
    const none = approvalContent(record, "preview");
    assert.deepEqual([none.exists, none.content, none.next_offset], [false, "", null]);
  });

  it("refuses an offset inside a character, past the end, and an empty page", () => {
    const record = approval("approval_1", "run_1", "fs_write", { content: "é" }, null);
    const inside = '{"content":"'.length + 1;
    for (const page of [{ offset: inside }, { offset: 1000 }, { limit: 0 }])
      assert.throws(() => approvalContent(record, "arguments", page), { kind: "invalid_params" });
  });
});
