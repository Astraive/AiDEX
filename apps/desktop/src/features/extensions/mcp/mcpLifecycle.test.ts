import assert from "node:assert/strict";
import { test } from "node:test";
import { serverControls, unlessStopped } from "./mcpLifecycle";

test("Stop is offered and enabled while a server starts", () => {
  for (const busy of ["start", "restart", "tools"] as const)
    // Before and after the list reports the server as starting.
    for (const status of ["stopped", "failed", "starting", "running"] as const) {
      const controls = serverControls({ status, busy, stopping: false });
      assert.equal(controls.offersStop, true, `${busy} ${status}`);
      assert.equal(controls.stopDisabled, false, `${busy} ${status}`);
      assert.equal(controls.othersDisabled, true, `${busy} ${status}`);
      assert.equal(controls.startSent, true, `${busy} ${status}`);
    }
});

test("a start sent elsewhere can be stopped too", () => {
  const controls = serverControls({ status: "starting", busy: null, stopping: false });
  assert.equal(controls.offersStop, true);
  assert.equal(controls.stopDisabled, false);
});

test("Stop is not offered for a server at rest, nor pressed twice", () => {
  assert.equal(serverControls({ status: "stopped", busy: null, stopping: false }).offersStop, false);
  assert.equal(serverControls({ status: "failed", busy: "remove", stopping: false }).offersStop, false);
  const stopping = serverControls({ status: "starting", busy: "start", stopping: true });
  assert.equal(stopping.stopDisabled, true);
  assert.equal(stopping.othersDisabled, true);
});

test("a start ended by a later stop is not a failure", async () => {
  let stops = 1;
  const stopped = unlessStopped(
    () => stops,
    async () => {
      stops += 1;
      throw new Error("the MCP server was stopped while it was starting");
    },
  );
  assert.equal(await stopped, undefined);
  await assert.rejects(
    unlessStopped(
      () => stops,
      async () => {
        throw new Error("no such command");
      },
    ),
    /no such command/,
  );
});
