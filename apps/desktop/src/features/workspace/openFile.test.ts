import assert from "node:assert/strict";
import { test } from "node:test";
import { fileReadParams, openFileAt } from "./openFile";

test("opening a changed file from the Git tab starts at line 1", () => {
  // The Files tab was paged to line 201 of a long file.
  const paged = openFileAt("src/long.rs", 201);
  assert.equal(fileReadParams("ws", paged).start_line, 201);
  // The Git row opens another file.
  const read = fileReadParams("ws", openFileAt("src/short.rs"));
  assert.equal(read.path, "src/short.rs");
  assert.equal(read.start_line, 1);
});

test("a search hit near the top of a file and paging back never ask for a line before 1", () => {
  assert.equal(openFileAt("a.rs", 2 - 3).line, 1);
  assert.equal(openFileAt("a.rs", 101 - 200).line, 1);
});
