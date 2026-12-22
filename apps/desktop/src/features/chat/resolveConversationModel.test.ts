import assert from "node:assert/strict";
import { test } from "node:test";
import { needsLocalCatalog } from "./resolveConversationModel";

const stopped = { state: "stopped" };

test("a conversation on another model never asks for the local catalog", () => {
  for (const state of ["ready", "unlisted", "loading-local"] as const)
    for (const hasModels of [true, false])
      assert.equal(
        needsLocalCatalog({ state, hasModels, loading: false, inference: stopped }),
        false,
        state,
      );
});

test("the catalog names the conversation's own stopped model", () => {
  assert.equal(
    needsLocalCatalog({ state: "local-stopped", hasModels: true, loading: false, inference: stopped }),
    true,
  );
});

test("the catalog suggests an installed model only when none can be chosen", () => {
  const none = { state: "none", loading: false, inference: stopped } as const;
  assert.equal(needsLocalCatalog({ ...none, hasModels: false }), true);
  assert.equal(needsLocalCatalog({ ...none, hasModels: true }), false);
});

test("nothing is asked while the conversation or its models are still being read", () => {
  assert.equal(
    needsLocalCatalog({ state: "none", hasModels: false, loading: true, inference: stopped }),
    false,
  );
  assert.equal(
    needsLocalCatalog({ state: "local-stopped", hasModels: false, loading: true, inference: stopped }),
    false,
  );
  assert.equal(
    needsLocalCatalog({ state: "local-stopped", hasModels: false, loading: false, inference: undefined }),
    false,
  );
});
