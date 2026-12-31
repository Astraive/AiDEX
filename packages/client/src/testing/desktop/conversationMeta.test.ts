import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { open } from "./openHost";

describe("the mock host's conversation metadata", () => {
  it("filters the list by what was changed and applies a command once", async () => {
    const { call, refusal } = open();
    const [{ id }] = (await call("conversation.list")).sessions;
    const archived = async () =>
      (await call("conversation.list", { archived: true })).sessions.map((entry) => entry.id);

    await call("conversation.archive", { id, command_id: "a" });
    assert.deepEqual(await archived(), [id]);
    await call("conversation.unarchive", { id, command_id: "b" });
    await call("conversation.archive", { id, command_id: "a" });
    assert.deepEqual(await archived(), []);
    const reused = await refusal("conversation.unarchive", { id, command_id: "a" });
    assert.equal(reused.kind, "conflict");
  });

  it("finds a renamed conversation and nothing while locked", async () => {
    const { call } = open();
    const [{ id }] = (await call("conversation.list")).sessions;
    await call("conversation.rename", { id, title: "Zebra crossing", command_id: "r" });
    const found = await call("conversation.search", { query: "zebra" });
    assert.deepEqual(
      found.matches.map((match) => [match.id, match.title_match]),
      [[id, true]],
    );

    const locked = open("locked");
    assert.deepEqual(await locked.call("conversation.search", { query: "a" }), {
      matches: [],
      locked: true,
    });
  });

  it("tells open windows which conversation changed, and nothing about it", async () => {
    const { host, call } = open();
    const [{ id, workspace_id }] = (await call("conversation.list")).sessions;
    const { latest_cursor } = await call("events.latest");
    await call("conversation.rename", { id, title: "Private title", command_id: "r" });
    await call("conversation.pin", { id, pinned: true, command_id: "p" });
    const filter = { kinds: ["conversation"] };
    const { events } = await call("events.replay", { after: latest_cursor, filter });
    const changed = { type: "conversation.changed", data: {} };
    assert.deepEqual(
      events.map(({ scope, event }) => ({ scope, event })),
      Array(2).fill({ scope: { workspace_id, session_id: id }, event: changed }),
    );
    assert.ok(host.calls.includes("conversation.rename"));
  });

  it("asks which result is meant when a call id repeats", async () => {
    const { call, refusal } = open();
    const { sessions } = await call("conversation.list");
    for (const { id } of sessions) {
      const { messages, runs } = await call("conversation.get", { id });
      const result = messages.find((message) => message.tool_call_id);
      if (!result?.tool_call_id || !runs[0]) continue;
      const params = { run_id: runs[0].id, call_id: result.tool_call_id };
      const chosen = { ...params, message_index: result.original_index };
      assert.equal((await call("run.tool_output", chosen)).complete, true);
      const missing = await refusal("run.tool_output", { ...chosen, message_index: -1 });
      assert.equal(missing.kind, "not_found");
      return;
    }
    assert.fail("no conversation with a tool result");
  });
});
