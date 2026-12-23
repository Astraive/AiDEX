import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { canColor, CODE_LIMIT, LINE_LIMIT } from "./codeLimits";

describe("which code gets colors", () => {
  const line = "x".repeat(LINE_LIMIT);

  test("code with lines of a normal length", () => {
    assert.equal(canColor(""), true);
    assert.equal(canColor("const a = 1;\n".repeat(4000)), true);
    assert.equal(canColor(line), true);
    assert.equal(canColor(`${line}\n${line}\n`), true);
  });

  test("not code with a very long line, wherever it is", () => {
    for (const code of [`${line}x`, `${line}x\nshort`, `short\n${line}x\nshort\n`, `short\n${line}x`]) assert.equal(canColor(code), false);
  });

  test("not very long code", () => {
    assert.equal(canColor("short line\n".repeat(CODE_LIMIT / 10)), false);
  });
});
