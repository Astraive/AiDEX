import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { FIRST_ROWS, firstMountedRow, nextMountedRow, rowBlocks, ROWS_PER_FRAME } from "./mountedRows";

const keys = (count: number, from = 0) => Array.from({ length: count }, (_, index) => `row-${from + index}`);

describe("rows shown at once", () => {
  test("a long list opens with its newest rows and reaches the oldest a few rows at a time", () => {
    const all = keys(2000);
    let start = firstMountedRow(all, undefined);
    assert.equal(start, 2000 - FIRST_ROWS);
    let frames = 0;
    while (start > 0) {
      const next = nextMountedRow(start);
      assert.ok(next < start && start - next <= ROWS_PER_FRAME);
      start = firstMountedRow(all, all[next]);
      assert.equal(start, next);
      frames += 1;
    }
    assert.equal(frames, Math.ceil((2000 - FIRST_ROWS) / ROWS_PER_FRAME));
  });

  test("a short list is shown whole", () => {
    assert.equal(firstMountedRow(keys(5), undefined), 0);
    assert.equal(firstMountedRow([], undefined), 0);
  });

  test("new rows show at once and older ones wait their turn", () => {
    const shown = keys(100);
    assert.equal(firstMountedRow([...shown, "new"], "row-0"), 0);
    assert.equal(firstMountedRow([...keys(50, -50), ...shown], "row-0"), 50);
  });

  test("another conversation starts at its end again", () => {
    assert.equal(firstMountedRow(keys(2000, 5000), "row-0"), 2000 - FIRST_ROWS);
  });

  test("a row that must be seen is among the first", () => {
    const all = keys(2000);
    assert.ok(firstMountedRow(all, undefined, "row-300") <= 300);
    assert.equal(firstMountedRow(all, undefined, "row-1999"), 2000 - FIRST_ROWS);
    assert.equal(firstMountedRow(all, undefined, "gone"), 2000 - FIRST_ROWS);
  });
});

describe("blocks of rows", () => {
  test("they cover every row once, in order", () => {
    for (const [start, end, origin] of [[0, 2000, 1976], [0, 1, 0], [37, 412, 200], [0, 0, 0]]) {
      const rows = rowBlocks(start, end, origin).flatMap(({ from, to }) => Array.from({ length: to - from }, (_, index) => from + index));
      assert.deepEqual(rows, Array.from({ length: end - start }, (_, index) => start + index));
    }
  });

  test("history added at the top leaves the blocks below as they are", () => {
    const sizes = (blocks: ReturnType<typeof rowBlocks>) => new Map(blocks.map(({ id, from, to }) => [id, to - from]));
    const before = sizes(rowBlocks(0, 500, 480));
    const after = sizes(rowBlocks(0, 600, 580));
    // The topmost block may still grow; every other one is the same.
    for (const id of [...before.keys()].slice(1)) assert.equal(after.get(id), before.get(id));
  });
});
