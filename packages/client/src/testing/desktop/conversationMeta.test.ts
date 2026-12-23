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
});
