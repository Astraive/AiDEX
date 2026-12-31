import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { interposed, openChats, textOf, until, wait } from "./openChats";
import type { ChatSession } from "./session";

/** What a chat shows as waiting for an answer. */
const asked = (session: ChatSession): string[] =>
  (session.chat.lastMessage?.metadata?.live?.questions ?? []).flatMap(({ questions }) => questions.map(({ text }) => text));
const typed = (text: string) => ({ type: "answers" as const, answers: [{ id: "question_1", selected: [], text }] });

/** A conversation on a runtime that can ask, and a run of it that works. */
async function working(chats: Pick<ReturnType<typeof openChats>, "daemon" | "registry" | "script" | "host"> = openChats()) {
  const { id } = await chats.daemon.call("conversation.create", {
    title: "Asks",
    workspace_id: "wsp_01FINAPP",
    mode: "agent",
    provider_id: "runtime",
    model_id: "default",
    permission_mode: "supervised",
    runtime_id: "omp",
  });
  const { id: run } = await chats.daemon.call("message.send", { session_id: id, content: "Go", command_id: "c1" });
  const open = async () => {
    const session = chats.registry.open(id);
    await until(() => session.chat.lastMessage?.id === run && session.chat.status === "submitted");
    return session;
  };
  const stillOpen = async () => {
    const { questions } = await chats.daemon.call("runtime.session.get", { session_id: id });
    return questions.map(({ request_id }) => request_id);
  };
  return { ...chats, id, run, open, stillOpen };
}

describe("questions whose events a chat missed", () => {
  it("shows one that was asked before it was opened, or while it was left", async () => {
    const { open, script, run } = await working();
    script.question(run, "Which branch?");
    const session = await open();
    assert.deepEqual(asked(session), ["Which branch?"]);

    await session.chat.stop();
    script.question(run, "Which port?");
    await session.reconnect();
    await until(() => asked(session).length === 2);
    assert.deepEqual(asked(session), ["Which branch?", "Which port?"]);
  });

  it("follows what became of them while the connection was lost", async () => {
    const { open, script, run, host, daemon, id } = await working();
    const session = await open();
    const first = script.question(run, "Which branch?");
    await until(() => asked(session).length === 1);
    host.endSubscriptions("closed");
    await until(() => session.chat.status === "error");
    await daemon.call("runtime.session.answer", { session_id: id, request_id: first, reply: { type: "cancelled" } });
    script.question(run, "Which port?");
    await session.reconnect();
    await until(() => asked(session)[0] === "Which port?");
    assert.deepEqual(asked(session), ["Which port?"]);
  });

  it("shows them again once the vault is unlocked", async () => {
    const { open, script, run, host, daemon, registry } = await working();
    script.question(run, "Which branch?");
    const session = await open();
    host.lockVault();
    registry.lock();
    assert.deepEqual(session.chat.messages, []);
    await daemon.call("vault.unlock", { passphrase: "aidex" });
    registry.unlock();
    assert.deepEqual(asked(await open()), ["Which branch?"]);
  });

  it("shows the run also when they cannot be read, and asks for them again", async () => {
    let isDown = true;
    const chats = interposed((method) => {
      if (method === "runtime.session.get" && isDown) throw new Error("busy");
    });
    const { open, script, run } = await working(chats);
    script.question(run, "Which branch?");
    const session = await open();
    assert.deepEqual(asked(session), []);
    isDown = false;
    script.stream(run, "Working on it.");
    script.save(run, "Working on it.");
    await session.load();
    await until(() => asked(session).length === 1);
    assert.equal(textOf(session.chat.lastMessage), "Working on it.");
  });
});

describe("answering a question", () => {
  it("closes it once the daemon has the answer, also when the run was left", async () => {
    const { open, script, run, stillOpen } = await working();
    const session = await open();
    const [first, second] = [script.question(run, "Which branch?"), script.question(run, "Which port?")];
    await until(() => asked(session).length === 2);
    await session.reply(first, typed("main"));
    await until(() => asked(session).length === 1);
    assert.deepEqual(await stillOpen(), [second]);

    await session.chat.stop();
    await session.reply(second, { type: "cancelled" });
    await until(() => session.chat.status === "submitted" && asked(session).length === 0);
    assert.deepEqual(await stillOpen(), []);
    script.finish(run, { reply: "Done." });
    await until(() => session.chat.status === "ready");
  });

  it("leaves it open when the answer is refused, and takes it away when it was closed before", async () => {
    const { open, script, run, daemon, id } = await working();
    const session = await open();
    const request_id = script.question(run, "Which branch?");
    await until(() => asked(session).length === 1);
    await assert.rejects(session.reply(request_id, typed(" ")), /needs one answer/);
    await wait(50);
    assert.deepEqual(asked(session), ["Which branch?"]);

    // Answered in another window, while nothing was heard here.
    await session.chat.stop();
    await daemon.call("runtime.session.answer", { session_id: id, request_id, reply: typed("main") });
    assert.deepEqual(asked(session), ["Which branch?"]);
    await assert.rejects(session.reply(request_id, typed("dev")), /not open any more/);
    await until(() => session.chat.status === "submitted" && asked(session).length === 0);
  });
});
