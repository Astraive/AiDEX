import assert from "node:assert/strict";
import { test } from "node:test";
import type { Readiness } from "../../home/readiness";
import { notReadyReason, saysWhy } from "./threadReadiness";

const down: Readiness = { kind: "agent-down", name: "Oh My Pi" };
const noKey: Readiness = { kind: "key", problem: { providerId: "anthropic", name: "Anthropic", missing: true } };
const failed = { state: "error", message: "no answer" } as const;

test("an agent that cannot run stops a message, unless only its check failed in a saved thread", () => {
  const reason = "Oh My Pi cannot run yet.";
  assert.equal(notReadyReason({ ready: down, isSaved: true, check: undefined }), reason);
  assert.equal(notReadyReason({ ready: down, isSaved: false, check: failed }), reason);
  assert.equal(notReadyReason({ ready: down, isSaved: true, check: failed }), undefined);
});

test("a failed check of the agent hides no other reason", () => {
  const reason = "The API key for Anthropic is missing.";
  assert.equal(notReadyReason({ ready: noKey, isSaved: true, check: failed }), reason);
});

test("nothing stops a message while the models are read or once one is ready", () => {
  for (const kind of ["loading", "ready", "choose"] as const)
    assert.equal(notReadyReason({ ready: { kind }, isSaved: false, check: undefined }), undefined);
});

test("the notice about the model shows only what the start screen does not say", () => {
  assert.equal(saysWhy(noKey, "unlisted"), true);
  assert.equal(saysWhy({ kind: "choose" }, "none"), true);
  assert.equal(saysWhy({ kind: "none" }, "none"), true);
  // A chosen model that is not listed or not running is named by the notice alone.
  assert.equal(saysWhy({ kind: "choose" }, "unlisted"), false);
  assert.equal(saysWhy({ kind: "choose" }, "local-stopped"), false);
  assert.equal(saysWhy({ kind: "loading" }, "none"), false);
});
