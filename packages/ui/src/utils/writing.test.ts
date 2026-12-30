import { test } from "node:test";
import assert from "node:assert/strict";
import { writes } from "./writing";

const press = (key: string, more: Partial<Parameters<typeof writes>[0]> = {}) =>
  writes({ key, ctrlKey: false, metaKey: false, isComposing: false, ...more });

test("a key press writes when it changes the text, and a shortcut does not", () => {
  for (const key of ["a", " ", "é", "Backspace", "Delete"]) assert.equal(press(key), true, key);
  for (const key of ["Enter", "Tab", "ArrowUp", "Escape", "Shift"]) assert.equal(press(key), false, key);
  assert.equal(press("a", { ctrlKey: true }), false);
  assert.equal(press("a", { metaKey: true }), false);
  // Every key belongs to the text while a letter is put together from several of them.
  assert.equal(press("Process", { isComposing: true }), true);
});
