import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { EPHEMERAL_EVENTS, LIVE_DETAIL_EVENTS } from "./events";

/** The event types the protocol's field table marks as `mark`. */
function documented(mark: "ephemeral" | "live detail"): string[] {
  const table = readFileSync(
    new URL("../../../../protocol/events/README.md", import.meta.url),
    "utf8",
  );
  return [...table.matchAll(/^\| `([a-z_.]+)` \(\*([a-z ]+)\*\) \|/gm)]
    .filter(([, , marked]) => marked === mark)
    .map(([, type]) => type);
}

it("lists the live event types the protocol documents", () => {
  const details = documented("live detail");
  assert.ok(details.length > 0);
  assert.deepEqual([...LIVE_DETAIL_EVENTS].sort(), details.toSorted());
  assert.deepEqual(
    [...EPHEMERAL_EVENTS].sort(),
    [...documented("ephemeral"), ...details].sort(),
  );
});
