import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { screenKeyOf, startsThread, tabOf } from "./routes";

describe("routes", () => {
  it("knows the pages that are there to start a thread", () => {
    assert.equal(startsThread({ page: "chat" }), true);
    assert.equal(startsThread({ page: "agent" }), true);
    assert.equal(startsThread({ page: "chat", id: "session_1" }), false);
    assert.equal(startsThread({ page: "space", id: "spc_1" }), true);
    // Someone who looks around in a space is not sent to its message field.
    assert.equal(startsThread({ page: "space", id: "spc_1", tab: "threads" }), false);
    assert.equal(startsThread({ page: "space", id: "spc_1", tab: "settings" }), false);
    assert.equal(startsThread({ page: "space" }), false);
  });

  it("keeps the page of a space while its tabs change, and opens another space anew", () => {
    const home = screenKeyOf({ page: "space", id: "spc_1" });
    assert.equal(screenKeyOf({ page: "space", id: "spc_1", tab: "settings" }), home);
    assert.notEqual(screenKeyOf({ page: "space", id: "spc_2" }), home);
    assert.equal(tabOf({ page: "space", id: "spc_1" }, "space"), "threads");
  });
});
