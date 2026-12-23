import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { SessionDetail } from "../dto/sessions";
import { interposed, openChats, settle, textOf, until } from "./openChats";
import type { ChatSession } from "./session";

type Chats = ReturnType<typeof openChats>;
const ID = "session_CHAT";

async function opened({ registry }: Pick<Chats, "registry">, id = ID) {
  const session = registry.open(id);
  await until(() => session.state.phase === "ready");
  return session;
}

/** One more message to a chat, and the run that answers it. */
async function sendTo(session: ChatSession, text: string) {
  const before = session.chat.lastMessage?.id;
  const answered = session.send(text);
  await until(() => {
    const { lastMessage: last } = session.chat;
    return last?.role === "assistant" && last.id !== before;
  });
  return { answered, run: session.chat.lastMessage?.id as string };
}

/** How often a conversation was read from its newest page on, not only from the answer on. */
const wholeReads = ({ asked }: Pick<Chats, "asked">) =>
  asked.filter(({ method, params }) => {
    const { message_offset, message_limit } = (params ?? {}) as Record<string, unknown>;
    return method === "conversation.get" && message_offset === undefined && message_limit === undefined;
  }).length;

/** Another program sends a message to the conversation. */
const sendElsewhere = ({ daemon }: Pick<Chats, "daemon">) =>
  daemon.call("message.send", { session_id: ID, command_id: "elsewhere", content: "And this?" });

describe("one message after another in the same chat", () => {
  it("each says why it failed, for as long as nothing else happens", async () => {
    const chats = openChats();
    const session = await opened(chats);
    const reads = wholeReads(chats);
    for (const text of ["One", "Two", "Three", "Four"]) {
      const { answered, run } = await sendTo(session, text);
      // A run says that it started each time it goes on after a request, too.
      chats.emit(ID, { type: "task.started", data: { task_id: run } });
      chats.script.finish(run, { status: "failed", error: `${text}: 429` });
      await answered;
      await settle();
      assert.equal(session.chat.status, "error", text);
      assert.equal(session.chat.error?.message, `${text}: 429`);
      assert.equal(session.chat.lastMessage?.metadata?.run?.status, "failed");
    }
    assert.equal(wholeReads(chats), reads);
    assert.equal(chats.acts().length, 4);
  });

  it("says why it failed when it had children, too", async () => {
    let child: Partial<SessionDetail["runs"][number]> | undefined;
    const chats = interposed(
      () => {},
      (method, result) => {
        if (method !== "conversation.get" || !child) return;
        const { runs } = result as SessionDetail;
        runs.push({ ...runs[runs.length - 1], ...child });
      },
    );
    const session = await opened(chats);
    const { answered, run } = await sendTo(session, "Ask the others");
    child = { id: "run_CHILD", parent_run_id: run };
    chats.emit(ID, { type: "task.started", data: { task_id: "run_CHILD" } });
    const reads = wholeReads(chats);
    chats.script.finish(run, { status: "failed", error: "429" });
    await answered;
    await settle();
    assert.equal(wholeReads(chats), reads);
    assert.equal(session.chat.error?.message, "429");

    // This one is read for, and there is nothing new to show.
    chats.emit(ID, { type: "task.started", data: { task_id: "run_UNKNOWN" } });
    await until(() => wholeReads(chats) > reads);
    await settle();
    assert.equal(session.chat.status, "error");
    assert.equal(session.chat.error?.message, "429");
    await session.load();
    assert.equal(session.chat.status, "ready");
  });

  it("each stays left when it was left, whatever its run does", async () => {
    const chats = openChats();
    const session = await opened(chats);
    for (const text of ["One", "Two", "Three"]) {
      const { answered, run } = await sendTo(session, text);
      chats.script.stream(run, "Half");
      await until(() => textOf(session.chat.lastMessage) === "Half");
      await session.chat.stop();
      await answered;
      const reads = wholeReads(chats);
      await settle();
      assert.equal(session.chat.status, "ready", text);
      assert.equal(wholeReads(chats), reads);

      // It goes on after a request that was answered elsewhere, and starts a child.
      chats.emit(ID, { type: "task.started", data: { task_id: run } });
      chats.emit(ID, { type: "task.started", data: { task_id: "run_CHILD" } });
      chats.script.save(run, "Half of it");
      await settle();
      assert.equal(session.chat.status, "ready", text);
      assert.equal(textOf(session.chat.lastMessage), "Half");

      void session.reconnect();
      await until(() => session.chat.status === "streaming");
      chats.script.finish(run, { reply: "Half of it, and the rest." });
      await until(() => session.chat.lastMessage?.metadata?.run?.status === "completed");
      await until(() => session.chat.status === "ready");
    }
    assert.equal(chats.acts().length, 3);
  });

  it("shows what another program asked after a run that was left", async () => {
    const chats = openChats();
    const session = await opened(chats);
    const { answered, run } = await sendTo(session, "One");
    await session.chat.stop();
    await answered;
    chats.script.finish(run, { reply: "Done." });
    const next = await sendElsewhere(chats);
    await until(() => session.chat.lastMessage?.id === next.id);
    assert.deepEqual(session.chat.messages.slice(-4, -1).map(textOf), ["One", "Done.", "And this?"]);
    assert.equal(chats.acts().length, 2);
  });

  it("shows what another program asked while an answer ended", async () => {
    let atEnd = () => {};
    const chats = interposed((method) => {
      if (method === "conversation.get") atEnd();
    });
    const session = await opened(chats);
    for (const text of ["One", "Two"]) {
      const { answered, run } = await sendTo(session, text);
      atEnd = () => {
        atEnd = () => {};
        const params = { session_id: ID, command_id: `after ${text}`, content: `After ${text}` };
        void chats.daemon.call("message.send", params);
      };
      chats.script.finish(run, { status: "failed", error: "429" });
      await answered;
      await until(() => session.chat.messages.some((message) => textOf(message) === `After ${text}`));
      await until(() => session.chat.lastMessage?.role === "assistant");
      const other = session.chat.lastMessage?.id as string;
      assert.notEqual(other, run);
      chats.script.finish(other, { reply: "Done." });
      await until(() => session.chat.status === "ready" && textOf(session.chat.lastMessage) === "Done.");
    }
  });
});

describe("a chat that is left before there is an answer", () => {
  it("does not come back when its run says that it started", async () => {
    const chats = openChats();
    const session = await opened(chats);
    for (const isLate of [false, true]) {
      const answered = session.send("Go on");
      await session.chat.stop();
      await answered;
      const { runs } = await chats.daemon.call("conversation.get", { id: ID });
      const run = runs.at(-1)?.id as string;
      // The connection can bring the start of a run after the answer to its message.
      if (isLate) chats.emit(ID, { type: "task.started", data: { task_id: run } });
      await settle();
      assert.equal(session.chat.status, "ready");
      assert.equal(textOf(session.chat.lastMessage), "Go on");
      assert.equal(session.state.unsent, undefined);

      // The next message has to wait for it all the same.
      await assert.rejects(session.send("And now?"), /still working/);
      chats.script.finish(run, { reply: "Done." });
      await until(() => session.chat.status === "ready" && textOf(session.chat.lastMessage) === "Done.");
    }
  });

  it("does not come back when it was left while it was opened", async () => {
    let reads = 0;
    const chats = interposed((method) => {
      // The conversation was read, and its run is about to be followed.
      if (method === "conversation.get" && ++reads === 2) void session.chat.stop();
    });
    const session = chats.registry.open("session_AGENT");
    await until(() => reads >= 2);
    await settle();
    assert.equal(session.chat.status, "ready");
    assert.equal(session.chat.lastMessage?.metadata?.run?.status, "running");
    void session.reconnect();
    await until(() => session.chat.status === "streaming");
    assert.deepEqual(chats.acts(), []);
  });
});
