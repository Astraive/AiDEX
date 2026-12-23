import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { commandCall } from "../testing/desktop/approvalRecords";
import { openChats, settle, toolsOf, until } from "./openChats";
import { sendParams } from "./transport";

describe("what is sent for a message", () => {
  const message = (text: string, sent = {}) =>
    ({ id: "m1", role: "user", parts: [{ type: "text", text }], metadata: { sent } }) as const;

  it("is its text and what was chosen for it, under its own id", () => {
    const attachment = { id: "att_1", name: "plan.pdf", media_type: "application/pdf", size: 12 };
    const sent = { skills: ["drive:review"], attachments: [attachment], web_search: true };
    assert.deepEqual(sendParams("s1", message(" $review this ", sent) as never), {
      session_id: "s1",
      command_id: "m1",
      content: " $review this ",
      skills: ["drive:review"],
      attachments: ["att_1"],
      web_search: true,
    });
    assert.deepEqual(sendParams("s1", message("Hi", { skills: [], attachments: [] }) as never), {
      session_id: "s1",
      command_id: "m1",
      content: "Hi",
    });
  });
});

describe("what the AI SDK asks for by itself", () => {
  it("never reaches the daemon: no answer again, no next step, no approval", async () => {
    const { registry, acts, script } = openChats();
    const session = registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    const { chat } = session;

    await chat.regenerate();
    assert.equal(chat.status, "error");
    await chat.sendMessage();
    assert.equal(chat.status, "error");
    await chat.sendMessage({ text: "Say it differently", messageId: chat.messages[0].id });
    assert.equal(chat.status, "error");
    assert.deepEqual(acts(), []);

    chat.clearError();
    void session.send("Go on");
    await until(() => chat.lastMessage?.role === "assistant");
    const run = chat.lastMessage?.id as string;
    script.callTools(run, [commandCall(run)], "I'll run the tests.");
    await until(() => toolsOf(chat.lastMessage)[0]?.state === "approval-requested");
    // This is the SDK's own answer to a request. Only `respond` tells the daemon.
    const { approval } = toolsOf(chat.lastMessage)[0];
    await chat.addToolApprovalResponse({ id: approval?.id as string, approved: true });
    await settle();
    assert.deepEqual(
      acts().map(({ method }) => method),
      ["message.send"],
    );
  });
});
