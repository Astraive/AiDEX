import { test } from "node:test";
import assert from "node:assert/strict";
import { readEmpty } from "./emptyRead";

const items = (data: { items: string[] }) => data.items;

test("only a successful read with no items is empty", () => {
  assert.equal(readEmpty({ data: { items: [] }, error: null }, items), true);
  assert.equal(readEmpty({ data: { items: ["a"] }, error: null }, items), false);
});

test("a failed, unfinished, or unrun read is never empty", () => {
  assert.equal(readEmpty({ data: undefined, error: new Error("database disk image is malformed") }, items), false);
  assert.equal(readEmpty({ data: { items: [] }, error: new Error("stale answer kept beside a failure") }, items), false);
  assert.equal(readEmpty({ data: undefined, error: null }, items), false);
});
