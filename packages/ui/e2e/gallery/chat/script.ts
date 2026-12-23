/** A made-up coding session of any length, the same every time. */
export type Row =
  | { id: string; kind: "user"; text: string }
  | { id: string; kind: "reply"; text: string; done: boolean }
  | { id: string; kind: "thinking"; text: string; done: boolean }
  | { id: string; kind: "tool"; label: string; detail: string; output: string; state: "running" | "completed" | "failed" }
  | { id: string; kind: "reads"; files: string[] };

const ASKS = [
  "Why does the list let one more item in than it should?",
  "Add a test for a full list.",
  "Rename `isFull` to `atLimit` everywhere, and keep the old name as an alias for now so nothing breaks while the other branch is open.",
  "What does this module do?",
];

const REPLIES = [
  "The check compares with `!=`, so a list that is already past the limit counts as not full.\n\nI changed it to `>=` and moved the limit into a constant.",
  "Here is the test:\n\n```ts\nimport { expect, test } from \"bun:test\";\nimport { isFull } from \"./limit\";\n\ntest(\"a full list takes no more items\", () => {\n  expect(isFull(10)).toBe(true);\n  expect(isFull(11)).toBe(true);\n  expect(isFull(9)).toBe(false);\n});\n```\n\nIt fails on the old code and passes now.",
  "## What changed\n\n- `limit.ts` exports `atLimit`\n- `isFull` calls it and is marked as deprecated\n- **12 files** use the new name\n\n| File | Uses |\n| --- | --- |\n| `list.ts` | 4 |\n| `queue.ts` | 2 |\n\n> The other branch can be merged without changes.",
  "It keeps the number of open items under a limit.\n\n1. `add` asks `isFull` first.\n2. A full list returns an error the caller shows.\n3. `remove` makes room again.\n\n```rust\nfn is_full(count: usize, limit: usize) -> bool {\n    count >= limit\n}\n```",
];

const FILES = ["src/limit.ts", "src/list.ts", "src/queue.ts", "src/limit.test.ts", "README.md"];

/** The row at a position. Every 8 rows are one turn. */
export function rowAt(index: number): Row {
  const id = `row-${index}`;
  const turn = Math.floor(index / 8);
  switch (((index % 8) + 8) % 8) {
    case 0:
      return { id, kind: "user", text: ASKS[Math.abs(turn) % ASKS.length] };
    case 1:
      return { id, kind: "thinking", text: "The limit is checked in two places. I should look at both before I change one.", done: true };
    case 2:
      return { id, kind: "reads", files: FILES.slice(0, 2 + (Math.abs(turn) % 4)) };
    case 3:
      return { id, kind: "tool", label: "Searched the project", detail: "isFull", output: "src/list.ts:14\nsrc/queue.ts:31", state: "completed" };
    case 4:
      return {
        id,
        kind: "tool",
        label: "Ran bun test",
        detail: "src/limit.test.ts",
        output: turn % 9 === 4 ? "1 fail: expected true, received false" : "12 pass\n0 fail",
        state: turn % 9 === 4 ? "failed" : "completed",
      };
    case 5:
      return { id, kind: "tool", label: "Edited src/limit.ts", detail: "+1 −1", output: "Wrote 24 lines", state: "completed" };
    default:
      return { id, kind: "reply", text: REPLIES[(Math.abs(turn) + index) % REPLIES.length], done: true };
  }
}

export const rows = (from: number, to: number): Row[] => Array.from({ length: to - from }, (_, offset) => rowAt(from + offset));

/** How a finished row looks while it arrives: a few states, the text a word at a time. */
export function arriving(row: Row): Row[] {
  if (row.kind === "tool") return [{ ...row, state: "running" }, { ...row, state: "running" }, row];
  if (row.kind !== "reply" && row.kind !== "thinking") return [row];
  const words = row.text.split(/(?<=\s)/);
  const steps: Row[] = words.map((_, count) => ({ ...row, text: words.slice(0, count + 1).join(""), done: false }));
  return [...steps, row];
}

/** A file that is long enough to be colored in several steps, with empty lines at its end. */
export const LONG_CODE = `${Array.from({ length: 300 }, (_, index) => `export const item${index} = isFull(${index}) ? "full" : \`item ${index}\`;`).join("\n")}\n\n`;

/** Code whose second line is too long to be colored without blocking the page. */
export const LONG_LINE = `// Built, not written by hand.\n${"const items=[1,2,3].map((item)=>item*2);".repeat(300)}\n`;
