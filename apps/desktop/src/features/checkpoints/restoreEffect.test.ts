import assert from "node:assert/strict";
import { test } from "node:test";
import { restoreEffect } from "./restoreEffect";

test("a file the agent created is deleted by a restore, and the words say so", () => {
  assert.match(restoreEffect(false, true, { additions: 3, deletions: 0 }), /deletes this file/);
});

test("a file that is gone comes back", () => {
  assert.match(restoreEffect(true, false), /creates this file again/);
});

test("counts what is overwritten", () => {
  const words = restoreEffect(true, true, { additions: 1, deletions: 4 });
  assert.match(words, /1 line added since are removed/);
  assert.match(words, /4 lines removed since come back/);
});

test("says that the whole file is replaced when it cannot be compared", () => {
  assert.match(restoreEffect(true, true), /replaces everything/);
});
