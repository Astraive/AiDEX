import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { oneAtATime, readMatches, type ConversationSearchPage, type Progress } from "./messageSearch";

const match = (id: string) => ({ id }) as ConversationSearchPage["matches"][number];
const pages: Record<string, ConversationSearchPage> = {
  "": { matches: [], locked: false, next_cursor: "a" },
  a: { matches: [match("1")], locked: false, next_cursor: "b" },
  b: { matches: [match("2")], locked: false, next_cursor: "c" },
  c: { matches: [match("3")], locked: false },
};

async function run(wanted: number, isCurrent: (asked: number) => boolean = () => true) {
  const asked: (string | undefined)[] = [];
  const progress: Progress[] = [];
  await readMatches({
    read: async (cursor) => {
      asked.push(cursor);
      return pages[cursor ?? ""];
    },
    wanted,
    isCurrent: () => isCurrent(asked.length),
    onProgress: (next) => progress.push(next),
  });
  const last = progress.at(-1);
  return { asked, last: last && { ids: last.matches.map(({ id }) => id), searching: last.searching } };
}

describe("searching messages", () => {
  it("goes through the pages, also empty ones, until every history was opened", async () => {
    assert.deepEqual(await run(10), { asked: [undefined, "a", "b", "c"], last: { ids: ["1", "2", "3"], searching: false } });
  });

  it("stops once enough was found", async () => {
    assert.deepEqual(await run(2), { asked: [undefined, "a", "b"], last: { ids: ["1", "2"], searching: false } });
  });

  it("asks for nothing more and reports nothing once it is no longer wanted", async () => {
    assert.deepEqual(await run(10, (asked) => asked < 2), {
      asked: [undefined, "a"],
      last: { ids: [], searching: true },
    });
  });

  it("keeps nothing and asks for no more once the drive is locked", async () => {
    const asked: (string | undefined)[] = [];
    const progress: Progress[] = [];
    await readMatches({
      read: async (cursor) => {
        asked.push(cursor);
        return cursor ? { matches: [], locked: true } : { matches: [match("1")], locked: false, next_cursor: "a" };
      },
      wanted: 10,
      isCurrent: () => true,
      onProgress: (next) => progress.push(next),
    });
    assert.deepEqual(asked, [undefined, "a"]);
    assert.deepEqual(progress.at(-1), { matches: [], searching: false, locked: true });
  });

  it("waits for the page under way before the next search begins, also after a failure", async () => {
    const queue = oneAtATime();
    const order: string[] = [];
    let finish = () => {};
    const first = queue(
      () =>
        new Promise<void>((_, reject) => {
          order.push("first");
          finish = () => reject(new Error("no"));
        }),
    );
    const second = queue(async () => void order.push("second"));
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(order, ["first"]);
    finish();
    await assert.rejects(first);
    await second;
    assert.deepEqual(order, ["first", "second"]);
  });
});
