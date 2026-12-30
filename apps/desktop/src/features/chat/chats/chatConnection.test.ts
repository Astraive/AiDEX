import assert from "node:assert/strict";
import { test } from "node:test";
import { AidexError } from "@aidex/client/errors";
import { needsConnection, type ConnectionView } from "./chatConnection";

const ready: ConnectionView = { state: { phase: "ready", isFollowing: true }, status: "ready", error: undefined };

test("a thread connects again when it is not followed or its answer broke off", () => {
  assert.equal(needsConnection(ready), false);
  assert.equal(needsConnection({ ...ready, state: { phase: "ready", isFollowing: false } }), true);
  assert.equal(needsConnection({ ...ready, status: "error", error: new TypeError("network error") }), true);
  // The model provider refused: connecting again would not help.
  assert.equal(needsConnection({ ...ready, status: "error", error: new Error("no credit") }), false);
  assert.equal(needsConnection({ state: { phase: "ready", isFollowing: false }, status: "streaming", error: undefined }), false);
});

test("a thread that could not be read is asked for again, unless the answer would be the same", () => {
  const failed = (code: "not_found" | "internal", data?: unknown): ConnectionView => ({
    ...ready,
    state: { phase: "failed", isFollowing: false, error: new AidexError({ code, kind: "rpc", message: "", data }) },
  });
  assert.equal(needsConnection(failed("internal")), true);
  assert.equal(needsConnection(failed("not_found")), false);
  assert.equal(needsConnection({ ...ready, state: { phase: "locked", isFollowing: false } }), false);
  assert.equal(needsConnection({ ...ready, state: { phase: "loading", isFollowing: false } }), false);
});
