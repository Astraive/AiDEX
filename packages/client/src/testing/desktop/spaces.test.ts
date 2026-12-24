import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { open } from "./openHost";

describe("the mock host's spaces", () => {
  it("changes a space only at the revision that was read", async () => {
    const { call, refusal } = open();
    const space = await call("space.create", { name: "Launch", color: "chart-2" });
    const patch = { instructions: "Write for customers." };
    const changed = await call("space.update", { id: space.id, expected_revision: 1, patch });
    assert.equal(changed.revision, 2);
    assert.equal(changed.color, "chart-2");
    const late = await refusal("space.update", { id: space.id, expected_revision: 1, patch });
    assert.deepEqual(late.data, { reason: "space_changed", revision: 2 });
    const taken = await refusal("space.create", { name: "LAUNCH" });
    assert.deepEqual(taken.data, { reason: "name_taken" });

    assert.ok((await call("space.archive", { id: space.id })).archived_at);
    const [entry] = (await call("space.list")).spaces;
    assert.ok(entry.archived_at);
    assert.ok(!("instructions" in entry));
    const restored = await call("space.archive", { id: space.id, archived: false });
    assert.deepEqual(restored, changed);
  });

  it("moves an idle conversation and lists what is in a space", async () => {
    const { call, refusal } = open();
    const { sessions } = await call("conversation.list");
    const idle = sessions.find(({ status }) => status === "completed")!.id;
    const busy = sessions.find(({ status }) => status === "running")!.id;
    const first = await call("space.create", { name: "First" });
    const second = await call("space.create", { name: "Second" });
    const inside = async (space_id: string) =>
      (await call("conversation.list", { space_id })).sessions.map(({ id }) => id);

    await call("space.add_conversation", { space_id: first.id, session_id: idle });
    const configuration = { ...(await call("conversation.get", { id: idle })), title: "Copy" };
    const fork = await call("conversation.fork", { source_id: idle, configuration });
    assert.deepEqual((await inside(first.id)).sort(), [fork.id, idle].sort());
    await call("space.add_conversation", { space_id: second.id, session_id: idle });
    assert.deepEqual(await inside(second.id), [idle]);
    assert.deepEqual(await inside(first.id), [fork.id]);
    const left = await call("space.remove_conversation", { space_id: second.id, session_id: idle });
    assert.equal(left.space_id, undefined);

    const running = { space_id: first.id, session_id: busy };
    assert.deepEqual((await refusal("space.add_conversation", running)).data, {
      reason: "run_active",
    });
  });

  it("deletes conversations with their space only when these are confirmed", async () => {
    const { call, refusal } = open();
    const { sessions, total_sessions } = await call("conversation.list");
    const idle = sessions.filter(({ status }) => status === "completed").map(({ id }) => id);
    const { id } = await call("space.create", { name: "Space" });
    await call("space.add_conversation", { space_id: id, session_id: idle[0] });
    const shown = await call("space.get", { id });
    await call("space.add_conversation", { space_id: id, session_id: idle[1] });
    const params = { id, conversations: "delete" as const };
    const refused = await refusal("space.delete", {
      ...params,
      fingerprint: shown.delete_fingerprint,
    });
    assert.deepEqual(refused.data, { reason: "confirmation_required", conversations: 2 });

    const { delete_fingerprint: fingerprint } = await call("space.get", { id });
    const deleted = await call("space.delete", { ...params, fingerprint });
    assert.equal(deleted.conversations_deleted, 2);
    assert.equal((await call("conversation.list")).total_sessions, total_sessions - 2);

    const kept = await call("space.create", { name: "Space" });
    await call("space.add_conversation", { space_id: kept.id, session_id: idle[2] });
    assert.equal((await call("space.delete", { id: kept.id })).conversations_kept, 1);
    assert.equal((await call("conversation.list")).total_sessions, total_sessions - 2);
  });

  it("answers nothing while the vault is locked", async () => {
    const { refusal } = open("locked");
    for (const [method, params] of [
      ["space.list", undefined],
      ["space.create", { name: "New" }],
      ["space.add_conversation", { space_id: "spc_1", session_id: "session_1" }],
    ] as const) {
      assert.equal((await refusal(method, params)).kind, "vault_locked");
    }
  });
});
