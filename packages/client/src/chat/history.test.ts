import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Message, SessionDetail } from "../dto/sessions";
import { approval, call, conversation, message, run } from "../testing/desktop/nativeView";
import { savedItems, toMessages } from "./history";
import { approvalOf, savedText, toolDetails, UNKNOWN_TOOL } from "./messages";
import { openChats, outline, textOf, toolsOf, until } from "./openChats";

const config = {
  title: "Saved",
  workspace_id: "wsp_01FINAPP",
  mode: "agent",
  provider_id: "anthropic",
  model_id: "claude-sonnet",
  permission_mode: "supervised",
} as const;
type Extra = Partial<Pick<SessionDetail, "runs" | "approvals">>;
const saved = (messages: Message[], { runs = [], approvals = [] }: Extra = {}) =>
  conversation("session_SAVED", config, 0, { messages, runs, approvals });
const session = { id: "session_SAVED", ...config };

describe("a saved conversation", () => {
  it("is one message for each question, and one for the run that answered it", () => {
    const messages = toMessages(
      saved(
        [
          message(0, "system", "Private instructions"),
          message(1, "user", "Why does it fail?"),
          message(2, "assistant", "I'll look.", {
            calls: [call("t1", "fs_read", { path: "a.ts" }), call("t2", "fs_read", { path: "b.ts" })],
          }),
          message(3, "tool", "Tool failed: no such file", { answers: "t2" }),
          message(4, "tool", "1 line", { answers: "t1" }),
          message(5, "assistant", "It is a.ts."),
          message(6, "user", "Fix it"),
        ],
        {
          runs: [
            run("run_1", session, "completed", 1, { message_index: 1 }),
            run("run_CHILD", session, "completed", 2, { parent_run_id: "run_1", message_index: 1 }),
            run("run_2", session, "failed", 3, { message_index: 6, error: "no credit" }),
          ],
        },
      ),
    );
    assert.deepEqual(
      messages.map(({ id, role }) => [id, role]),
      [
        ["message:1", "user"],
        ["run_1", "assistant"],
        ["message:6", "user"],
        ["run_2", "assistant"],
      ],
    );
    assert.deepEqual(outline(messages[1]), [
      "text: I'll look.",
      "fs_read: output-available",
      "fs_read: output-error",
      "text: It is a.ts.",
    ]);
    const [first, second] = toolsOf(messages[1]);
    assert.deepEqual([first.input, first.output], [{ path: "a.ts" }, "1 line"]);
    assert.deepEqual([second.input, second.errorText], [{ path: "b.ts" }, "Tool failed: no such file"]);
    // Nothing was written, and the message still says why.
    assert.deepEqual(messages[3].parts, []);
    assert.equal(messages[3].metadata?.run?.error, "no credit");
  });

  it("keeps the id a message was sent with, and shows what was sent along", () => {
    const attached = {
      ...message(0, "user", "[Attached files]"),
      skills: ["drive:review"],
      attachments: [{ id: "att_1", name: "plan.pdf", media_type: "application/pdf", size: 12 }],
    } as unknown as Message;
    const [question, typed] = toMessages(
      saved([attached, message(1, "user", "[Attached files]")]),
      (index) => (index === 0 ? "sent-id" : undefined),
    );
    assert.equal(question.id, "sent-id");
    assert.deepEqual(question.parts, []);
    assert.deepEqual(question.metadata?.sent?.skills, ["drive:review"]);
    assert.equal(question.metadata?.sent?.attachments?.[0].id, "att_1");
    assert.equal(textOf(typed), "[Attached files]");
  });

  it("puts each request with the call it was made for", () => {
    const commands = ["bun test", "git push", "bun run build"].map((command, at) =>
      call(`t${at + 1}`, "shell_exec", { command }),
    );
    // The daemon adds a tool's defaults to what the model asked for.
    const request = (id: string, command: string) =>
      approval(id, "run_1", "shell_exec", { command, timeout_ms: 60_000 }, null);
    const messages = toMessages(
      saved(
        [
          message(0, "user", "Ship it"),
          message(1, "assistant", "", { calls: commands }),
          message(2, "tool", "Tool execution denied by user.", { answers: "t1" }),
          message(3, "tool", '{"is_error":true,"message":"rejected"}', { answers: "t2" }),
        ],
        {
          runs: [run("run_1", session, "waiting_approval", 1, { message_index: 0 })],
          approvals: [
            { ...request("a2", "git push"), status: "approved" },
            { ...request("a1", "bun test"), status: "denied" },
            request("a3", "bun run build"),
            { ...request("other", "bun test"), run_id: "run_OTHER" },
          ],
        },
      ),
    );
    const parts = toolsOf(messages[1]);
    assert.deepEqual(
      parts.map((part) => [part.toolCallId, part.state, approvalOf(part)?.id]),
      [
        ["t1", "output-denied", "a1"],
        ["t2", "output-error", "a2"],
        ["t3", "approval-requested", "a3"],
      ],
    );
  });

  it("tells the requests of two edits apart by what they change", () => {
    const edit = (path: string, more = {}) => ({ path, edits: [{ old: "1", new: "2", ...more }] });
    // Defaults are added to each edit, too.
    const request = (id: string, path: string) =>
      approval(id, "run_1", "fs_patch", edit(path, { expected_occurrences: null }), null);
    const calls = [call("t1", "fs_patch", edit("a.ts")), call("t2", "fs_patch", edit("b.ts"))];
    const [, answer] = toMessages(
      saved(
        [
          message(0, "user", "Fix both"),
          message(1, "assistant", "", { calls }),
          message(2, "tool", "Patched a.ts", { answers: "t1" }),
          message(3, "tool", "Tool execution denied by user.", { answers: "t2" }),
        ],
        {
          runs: [run("run_1", session, "completed", 1, { message_index: 0 })],
          approvals: [
            { ...request("a2", "b.ts"), status: "denied" },
            { ...request("a1", "a.ts"), status: "approved" },
          ],
        },
      ),
    );
    assert.deepEqual(
      toolsOf(answer).map((part) => [part.toolCallId, part.state, approvalOf(part)?.id]),
      [
        ["t1", "output-available", "a1"],
        ["t2", "output-denied", "a2"],
      ],
    );
  });

  it("shows a request on its own when no call is known for it", () => {
    const pending = approval("a1", "run_1", "bash", { command: "ls" }, null);
    const [, answer] = toMessages(
      saved([message(0, "user", "List"), message(1, "assistant", "Looking.")], {
        runs: [run("run_1", session, "waiting_approval", 1, { message_index: 0 })],
        approvals: [pending],
      }),
    );
    assert.deepEqual(outline(answer), ["text: Looking.", "bash: approval-requested"]);
    assert.deepEqual(approvalOf(toolsOf(answer)[0]), pending);
  });

  it("never gives a request the result of a call that does something else", () => {
    const request = { ...approval("ap1", "run_1", "shell_exec", { command: "rm -rf build" }, null), status: "approved" as const };
    // Its call was not among those shown while it was open, so the next result can be what came of it.
    const asked = new Map([["ap1", { after: 1 }]]);
    const requestOf = (command: string) => {
      const messages = [
        message(2, "assistant", "", { calls: [call("t1", "shell_exec", { command })] }),
        message(3, "tool", "ok", { answers: "t1" }),
      ];
      const [item] = savedItems(messages, [request], asked);
      return item.kind === "call" ? item.saved.approval?.id : undefined;
    };
    assert.equal(requestOf("rm -rf build"), "ap1");
    assert.equal(requestOf("ls"), undefined);
  });

  it("names a call the view leaves out by what its request asks for", () => {
    const calls = ["t1", "t2", "t3", "t4", "t5"].map((id) => call(id, "fs_read", { path: id }));
    const asked = { path: "notes.md", content: "" };
    const denied = { ...approval("ap1", "run_1", "fs_write", asked, null), status: "denied" as const };
    const [, answer] = toMessages(
      saved(
        [
          message(0, "user", "Tidy up"),
          message(1, "assistant", "", { calls }),
          ...calls.slice(0, 4).map(({ id }, at) => message(2 + at, "tool", "ok", { answers: id })),
          message(6, "tool", "Tool execution denied by user.", { answers: "t5" }),
        ],
        { runs: [run("run_1", session, "running", 1, { message_index: 0 })], approvals: [denied] },
      ),
    );
    const last = toolsOf(answer)[4];
    assert.deepEqual([last.toolName, last.input, last.state], ["fs_write", asked, "output-denied"]);
    assert.deepEqual(approvalOf(last), denied);
  });

  it("says where the rest of a cut text is", () => {
    const long = "x".repeat(5000);
    const calls = ["t1", "t2", "t3", "t4", "t5"].map((id) => call(id, "fs_write", { text: long }));
    const [question, answer] = toMessages(
      saved([
        message(0, "user", long),
        message(1, "assistant", "", { calls }),
        ...calls.map(({ id }, at) => message(2 + at, "tool", long, { answers: id })),
      ]),
    );
    assert.deepEqual(savedText(question.parts[0]), { index: 0, bytes: 5000, truncated: true });
    const parts = toolsOf(answer);
    assert.deepEqual(toolDetails(parts[1]), {
      call_id: "t2",
      arguments: { index: 1, position: 1, bytes: calls[1].arguments_bytes, truncated: true },
      result: { index: 3, bytes: 5000, truncated: true },
    });
    assert.equal(typeof parts[1].input, "string");
    // A message shows four of its calls, and the results of all of them.
    assert.deepEqual([parts[4].toolCallId, parts[4].toolName], ["t5", UNKNOWN_TOOL]);
  });
});

describe("a long conversation", () => {
  /** Opens a conversation after `turns` more questions were answered in it, each with a tool call. */
  async function long(turns: number) {
    const chats = openChats();
    const { daemon, script } = chats;
    const id = "session_CHAT";
    const { total_messages } = await daemon.call("conversation.get", { id });
    for (let turn = 0; turn < turns; turn += 1) {
      const asked = { session_id: id, command_id: `turn-${turn}`, content: `Question ${turn}` };
      const { id: started } = await daemon.call("message.send", asked);
      script.callTools(started, [{ call: call(`c${turn}`, "fs_list", {}) }], "I'll look.");
      script.begin(started);
      script.answer(started, "nothing");
      script.finish(started, { reply: `Answer ${turn}` });
    }
    const whole = await daemon.call("conversation.get", { id });
    assert.equal(whole.total_messages, total_messages + turns * 4);
    const session = chats.registry.open(id);
    await until(() => session.state.phase === "ready", "the conversation is read");
    return { ...chats, session };
  }
  const questions = (messages: readonly { role: string }[]) =>
    messages.filter(({ role }) => role === "user").length;

  it("opens at its end, and gets its older messages a page at a time", async () => {
    const { session, asked } = await long(80);
    assert.equal(session.state.older, "available");
    // A page starts at a question, never in the middle of an answer.
    assert.equal(session.chat.messages[0].role, "user");
    const opened = session.chat.messages.length;
    assert.ok(opened < 80);

    // Asking for it twice brings it once.
    const pages = [session.loadOlder(), session.loadOlder()];
    assert.equal(session.state.older, "loading");
    await Promise.all(pages);
    assert.ok(session.chat.messages.length > opened);
    while (session.state.older === "available") await session.loadOlder();
    assert.equal(session.state.older, "none");
    assert.equal(questions(session.chat.messages), 2 + 80);
    const ids = session.chat.messages.map(({ id }) => id);
    assert.equal(new Set(ids).size, ids.length);
    assert.equal(textOf(session.chat.messages.at(-1)), "I'll look.Answer 79");

    const sizes = asked
      .filter(({ method }) => method === "history.list")
      .map(({ params }) => (params as { limit: number }).limit);
    assert.ok(sizes.length > 0 && sizes.every((limit) => limit <= 100));
    const { length } = asked;
    await session.loadOlder();
    assert.equal(asked.length, length);
  });

  it("reads only what is new while a message is answered", async () => {
    const { session, asked, script, emit } = await long(80);
    const { length } = asked;
    const answered = session.send("One more");
    await until(() => session.chat.lastMessage?.role === "assistant");
    const run_id = session.chat.lastMessage?.id as string;
    // Something leads to a read before the run wrote anything.
    emit(session.id, { type: "approval.expired", data: { approval_id: "approval_OTHER" } });
    await until(() => asked.slice(length).some(({ method }) => method === "conversation.get"));
    script.callTools(run_id, [{ call: call("last", "fs_list", {}) }], "I'll look.");
    script.begin(run_id);
    script.answer(run_id, "nothing");
    script.finish(run_id, { reply: "Done." });
    await answered;
    assert.equal(textOf(session.chat.lastMessage), "I'll look.Done.");
    const reads = asked.slice(length).filter(({ method }) => method !== "message.send");
    assert.ok(reads.length > 0);
    assert.deepEqual(
      reads.filter(({ method, params }) => {
        const { message_offset = 0 } = params as { message_offset?: number };
        return method !== "conversation.get" || message_offset < 320;
      }),
      [],
    );
  });

  it("keeps the older messages when it is read again", async () => {
    const { session, host } = await long(40);
    await session.loadOlder();
    const before = session.chat.messages.map(({ id }) => id);
    host.endSubscriptions("closed");
    await until(() => !session.state.isFollowing);
    await session.reconnect();
    assert.equal(session.state.isFollowing, true);
    assert.deepEqual(
      session.chat.messages.map(({ id }) => id),
      before,
    );
  });

  it("shows the whole of a long question and answer", async () => {
    const { registry, script, daemon } = openChats();
    const text = "Größe and shape. ".repeat(6000);
    const session = registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    const answered = session.send(text);
    await until(() => session.chat.lastMessage?.role === "assistant");
    const run_id = session.chat.lastMessage?.id as string;
    script.finish(run_id, { reply: text });
    await answered;
    assert.equal(textOf(session.chat.lastMessage), text);

    const again = openAgain();
    await until(() => again.state.phase === "ready");
    const [question, answer] = again.chat.messages.slice(-2);
    assert.equal(textOf(question), text);
    assert.equal(textOf(answer), text);
    assert.equal((await daemon.call("conversation.get", { id: "session_CHAT" })).messages.at(-1)?.content_truncated, true);

    function openAgain() {
      registry.closeAll();
      return registry.open("session_CHAT");
    }
  });
});
