import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { resolveRoute, viewOf } from "./places";

describe("old names of places", () => {
  it("lead to the thread view", () => {
    assert.deepEqual(resolveRoute({ page: "home" }), { route: { page: "chat" } });
    assert.deepEqual(resolveRoute({ page: "remote", tab: "devices" }), { route: { page: "chat" } });
    const route = { page: "agent", id: "session_A" };
    assert.deepEqual(resolveRoute({ page: "execution", id: "session_A", tab: "graph" }), { route, panel: "plan" });
    assert.deepEqual(resolveRoute({ page: "review", id: "session_A" }), { route, panel: "changes" });
    assert.deepEqual(resolveRoute({ page: "checkpoints" }), { route: { page: "agent" }, panel: "changes" });
  });

  it("leave every other link as it is", () => {
    const route = { page: "models", tab: "local", id: "x" } as const;
    assert.deepEqual(resolveRoute(route), { route });
  });
});

describe("what surrounds a page", () => {
  it("is the settings for everything that is set up once, whatever it was called", () => {
    for (const page of ["settings", "agents", "agent-config", "models", "model", "security"] as const)
      assert.equal(viewOf({ page }), "settings");
    assert.equal(viewOf({ page: "agent", id: "session_A" }), "thread");
    assert.equal(viewOf({ page: "extensions" }), "page");
  });
});
