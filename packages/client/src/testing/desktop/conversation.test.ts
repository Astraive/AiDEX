import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { SessionConfig } from "../../dto/sessions";
import { open } from "./openHost";

const configuration: SessionConfig = {
  title: "A copy",
  workspace_id: "wsp_01FINAPP",
  mode: "agent",
  provider_id: "anthropic",
  model_id: "claude-sonnet",
  permission_mode: "supervised",
};

describe("a forked conversation", () => {
  it("continues the history of one that has no active run", async () => {
    const { call, refusal } = open();
    for (const source_id of ["session_AGENT", "session_APPROVAL"]) {
      const busy = await refusal("conversation.fork", { source_id, configuration });
      assert.deepEqual(
        [busy.kind, busy.message],
        ["conflict", "cancel active runs before forking the conversation"],
      );
    }
    const source = await call("conversation.get", { id: "session_CHAT" });
    const copy = await call("conversation.fork", { source_id: source.id, configuration });
    assert.deepEqual(copy.messages, source.messages);
    assert.deepEqual([copy.runs, copy.approvals], [[], []]);
    assert.deepEqual(copy.forked_from, {
      session_id: source.id,
      message_count: source.messages.length,
    });
  });

  it("is made once for each command", async () => {
    const { call, refusal } = open();
    const params = { source_id: "session_CHAT", configuration, command_id: "f1" };
    const { total_sessions: before } = await call("conversation.list");
    const copy = await call("conversation.fork", params);
    // Whatever happened to the source since: the answer is the copy that exists.
    await call("message.send", { session_id: "session_CHAT", content: "Go on", command_id: "c1" });
    assert.equal((await call("conversation.fork", params)).id, copy.id);
    const changed = await refusal("conversation.fork", { ...params, title: "Another copy" });
    assert.equal(changed.message, "command id reused with different arguments");
    const unnamed = await refusal("conversation.fork", { ...params, command_id: "" });
    assert.equal(unnamed.kind, "invalid_params");
    assert.equal((await call("conversation.list")).total_sessions, before + 1);
  });
});
