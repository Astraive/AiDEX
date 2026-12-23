import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { contextPercent } from "./ContextMeter";
import { formatCost, formatCountdown, formatDuration, formatTokens } from "./format";
import { subagentsStatus, type SubagentStatus } from "./SubagentList";
import { todoProgress } from "./TodoList";

describe("numbers in words", () => {
  test("durations", () => {
    assert.deepEqual([0, 840, 12_400, 185_000, 3_720_000].map(formatDuration), ["0 ms", "840 ms", "12s", "3m 05s", "1h 02m"]);
    assert.equal(formatDuration(Number.NaN), "");
  });
  test("time left never runs below zero", () => {
    assert.deepEqual([245_000, 59_001, 1, 0, -5000, 3_729_000].map(formatCountdown), ["4:05", "1:00", "0:01", "0:00", "0:00", "1:02:09"]);
  });
  test("tokens", () => {
    assert.deepEqual([0, 950, 1000, 12_400, 999_960, 1_240_000].map(formatTokens), ["0", "950", "1k", "12.4k", "1M", "1.2M"]);
  });
  test("a cost of less than a cent does not read as free", () => {
    assert.deepEqual([0, 1, 9_999, 10_000, 420_000].map(formatCost), ["$0.00", "<$0.01", "<$0.01", "$0.01", "$0.42"]);
  });
});

test("the context is unknown, not empty, while a number is missing", () => {
  assert.equal(contextPercent(undefined, 200_000), null);
  assert.equal(contextPercent(1000, undefined), null);
  assert.equal(contextPercent(1000, 0), null);
  assert.equal(contextPercent(0, 200_000), 0);
  assert.equal(contextPercent(50_000, 200_000), 25);
  assert.equal(contextPercent(300_000, 200_000), 100);
});

test("dropped tasks do not count, and the task at hand is named", () => {
  assert.deepEqual(
    todoProgress([
      { name: "One", items: [{ text: "a", status: "completed" }, { text: "b", status: "abandoned" }] },
      { items: [{ text: "c", status: "in_progress" }, { text: "d", status: "blocked" }] },
    ]),
    { done: 1, total: 3, current: "c" },
  );
});

test("a group of agents is running until the last one stops, and then says if one failed", () => {
  const status = (...states: SubagentStatus[]) => subagentsStatus(states.map((state, index) => ({ id: String(index), name: "Agent", status: state })));
  assert.equal(status("failed", "running"), "running");
  assert.equal(status("completed", "pending"), "pending");
  assert.equal(status("completed", "failed"), "failed");
  assert.equal(status("completed", "cancelled"), "completed");
});
