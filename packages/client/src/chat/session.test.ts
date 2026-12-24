import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { EventEnvelope } from "../dto/daemon";
import type { Approval, SessionDetail } from "../dto/sessions";
import { call } from "../testing/desktop/nativeView";
import { toMessages } from "./history";
import { approvalOf, toolDetails } from "./messages";
import {
  assertEmpty,
  hurried,
  newCommand,
  openChats,
  outline,
  settle,
  textOf,
  toolsOf,
  until,
  wait,
} from "./openChats";
import type { ChatSession } from "./session";

const free = (id: string, name: string, args: unknown = {}) => ({ call: call(id, name, args) });
const READ = free("t1", "fs_read", { path: "src/lib/token.ts" });
const SEARCH = free("t2", "web_search", { query: "refresh token rotation" });

async function opened(id: string) {
  const chats = openChats();
  const session = chats.registry.open(id);
  await until(() => session.state.phase === "ready", "the conversation is read");
  const answer = () => session.chat.messages.at(-1);
  const saved = () => chats.daemon.call("conversation.get", { id });
  return { ...chats, session, answer, saved };
}
const runOf = ({ chat }: ChatSession) => {
  const last = chat.lastMessage;
  return last?.role === "assistant" ? last.metadata?.run?.id : undefined;
};
/** A conversation with the run of a message that was just sent to it. */
async function sent(id = "session_CHAT") {
  const chats = await opened(id);
  const { session } = chats;
  const answered = session.send("Go on");
  await until(() => runOf(session), "the run is known");
  return { ...chats, answered, run: runOf(session) as string };
}

const progressOf = (message: Parameters<typeof toolsOf>[0]) =>
  toolsOf(message).map((part) => toolDetails(part).progress);

/** What stays of the messages once the conversation is read from scratch. */
const lasting = ({ chat }: ChatSession) =>
  chat.messages.map((message) => ({ role: message.role, shown: outline(message) }));
const lastingOf = (saved: SessionDetail) =>
  toMessages(saved).map((message) => ({ role: message.role, shown: outline(message) }));

describe("sending a message", () => {
  it("shows the answer while it is written, and ends when the run does", async () => {
    const { session, script, run, answer, answered, host, acts } = await sent();
    const question = session.chat.messages.at(-2);
    assert.equal(textOf(question), "Go on");
    assert.equal(answer()?.id, run);
    script.stream(run, "WAL ");
    await until(() => textOf(answer()) === "WAL ");
    script.stream(run, "needs shared memory.");
    script.save(run, "WAL needs");
    await until(() => textOf(answer()) === "WAL needs shared memory.");
    assert.equal(session.chat.status, "streaming");
    assert.equal(answer()?.metadata?.run?.status, "running");

    script.finish(run, { reply: "WAL needs shared memory." });
    await answered;
    assert.equal(session.chat.status, "ready");
    assert.equal(answer()?.metadata?.run?.status, "completed");
    assert.deepEqual(outline(answer()), ["text: WAL needs shared memory."]);

    assert.deepEqual(acts(), [
      {
        method: "message.send",
        params: { session_id: "session_CHAT", command_id: question?.id, content: "Go on" },
      },
    ]);
    assert.ok(host.calls.indexOf("rpc_subscribe") < host.calls.indexOf("message.send"));
  });

  it("shows each tool call with its result, the same as when it is read later", async () => {
    const { session, script, run, answer, answered, saved } = await sent();
    script.stream(run, "I'll look.");
    script.callTools(run, [READ, SEARCH], "I'll look.");
    script.begin(run, { named: true });
    await until(() => progressOf(answer())[0]?.state === "running");
    const [reading, waiting] = toolsOf(answer());
    assert.equal(reading.state, "input-available");
    assert.deepEqual(reading.input, { path: "src/lib/token.ts" });
    assert.equal(waiting.state, "input-available");
    assert.equal(toolDetails(waiting).progress, undefined);

    script.answer(run, "12 lines");
    await until(() => toolsOf(answer())[0].state === "output-available");
    assert.equal(toolsOf(answer())[0].output, "12 lines");
    assert.deepEqual(progressOf(answer())[0], { state: "completed", duration_ms: 120 });
    script.begin(run, { named: true });
    script.answer(run, "Tool failed: no network", "failed");
    script.stream(run, "Found it.");
    script.finish(run, { reply: "Found it." });
    await answered;
    assert.deepEqual(outline(answer()), [
      "text: I'll look.",
      "fs_read: output-available",
      "web_search: output-error",
      "text: Found it.",
    ]);
    assert.deepEqual(lasting(session), lastingOf(await saved()));
  });

  it("keeps a message the daemon refused, and sends it again only when it is told to", async () => {
    const { session, acts } = await opened("session_CHAT");
    await session.send("   ");
    assert.equal(session.chat.status, "error");
    assert.equal(textOf(session.state.unsent), "   ");
    assert.equal(session.chat.messages.length, 4);
    const id = session.state.unsent?.id;
    await settle();
    assert.equal(acts().length, 1);

    await session.resend();
    assert.deepEqual(
      acts().map(({ params }) => (params as { command_id: string }).command_id),
      [id, id],
    );
    assert.equal(textOf(session.takeBack()), "   ");
    assert.equal(session.state.unsent, undefined);
    assert.equal(session.chat.status, "ready");
  });

  it("waits for the last one to be answered", async () => {
    const { session, acts } = await opened("session_AGENT");
    await until(() => session.chat.status === "streaming");
    await assert.rejects(session.send("And the docs"), /still working/);
    assert.deepEqual(acts(), []);
  });
});

describe("a lost connection", () => {
  it("is an error, never a finished answer, and nothing happens until it is followed again", async () => {
    const { session, script, run, answer, answered, host, acts, openStreams } = await sent();
    script.stream(run, "Half of");
    script.save(run, "Half of");
    await until(() => textOf(answer()) === "Half of");
    host.endSubscriptions("closed");
    await answered;
    assert.equal(session.chat.status, "error");
    assert.ok(session.chat.error instanceof TypeError);
    assert.match(session.chat.error?.message ?? "", /network/);
    assert.equal(session.state.isFollowing, false);
    assert.equal(answer()?.metadata?.run?.status, "running");
    assert.deepEqual(outline(answer()), ["text: Half of"]);
    assert.equal(session.state.unsent, undefined);

    const { length } = host.calls;
    script.stream(run, " it, ");
    script.save(run, "Half of it, ");
    await settle();
    assert.equal(host.calls.length, length);
    assert.equal(openStreams(), 0);
    assert.equal(textOf(answer()), "Half of");

    void session.reconnect();
    await until(() => textOf(answer()) === "Half of it, ");
    assert.equal(session.chat.status, "streaming");
    // What came in between is not known before it is saved, so this is not put after the comma yet.
    script.stream(run, "simply the rest.");
    await wait(100);
    assert.equal(textOf(answer()), "Half of it, ");
    script.save(run, "Half of it, and simply the");
    script.stream(run, " That is all.");
    await until(() => textOf(answer()) === "Half of it, and simply the rest. That is all.");
    script.finish(run, { reply: "Half of it, and simply the rest. That is all." });
    await until(() => session.chat.status === "ready");
    assert.equal(answer()?.metadata?.run?.status, "completed");
    assert.equal(session.state.isFollowing, true);
    assert.deepEqual(
      acts().map(({ method }) => method),
      ["message.send"],
    );
  });

  it("in the middle of a tool goes on with that tool", async () => {
    for (const named of [true, false]) {
      const { session, script, run, answer, host, saved, acts } = await sent();
      script.callTools(run, [READ, SEARCH], "I'll look.");
      script.begin(run, { named });
      await until(() => toolsOf(answer())[0]);
      host.endSubscriptions("closed");
      await until(() => session.chat.status === "error");
      assert.equal(toolsOf(answer())[0].state, "input-available");

      script.answer(run, "12 lines");
      script.begin(run, { named });
      void session.reconnect();
      await until(() => session.chat.status === "streaming" && toolsOf(answer()).length === 2);
      assert.deepEqual(outline(answer()), [
        "text: I'll look.",
        "fs_read: output-available",
        "web_search: input-available",
      ]);
      script.answer(run, "3 results");
      await until(() => toolsOf(answer())[1].state === "output-available");
      assert.equal(toolsOf(answer())[1].output, "3 results");
      script.finish(run, { reply: "Done." });
      await until(() => session.chat.status === "ready");
      assert.deepEqual(lasting(session), lastingOf(await saved()));
      assert.equal(acts().length, 1);
    }
  });

  it("shows how the run ended meanwhile", async () => {
    const { session, script, run, answer, host } = await sent();
    host.endSubscriptions("closed");
    await until(() => session.chat.status === "error");
    script.finish(run, { reply: "All of it." });
    void session.reconnect();
    await until(() => session.chat.status === "ready");
    assert.equal(textOf(answer()), "All of it.");
    assert.equal(answer()?.metadata?.run?.status, "completed");
  });
});

describe("events that come twice or late", () => {
  it("change nothing the second time, and are not lost when they come out of order", async () => {
    const { session, script, run, answer, answered, host, saved } = await sent();
    script.callTools(run, [READ, SEARCH], "I'll look.");
    const scope = { session_id: "session_CHAT" };
    const hold: EventEnvelope[] = [];
    const later = (type: string, data: Record<string, unknown>): EventEnvelope => {
      const envelope: EventEnvelope = {
        version: 2,
        cursor: 1000 + hold.length,
        scope,
        occurred_at: new Date().toISOString(),
        event: { type, data },
      };
      hold.push(envelope);
      return envelope;
    };
    const of = (stored_call_id: string) => ({ call_id: `e-${stored_call_id}`, stored_call_id });
    const requested = later("tool.requested", {
      ...of("t1"),
      tool_id: "fs.read",
      summary: "",
      risk: "low",
    });
    const started = later("tool.started", of("t1"));
    const completed = later("tool.completed", { ...of("t1"), duration_ms: 7, summary: "" });
    const other = later("tool.started", of("t2"));

    host.deliver(other);
    host.deliver(started);
    host.deliver(completed);
    host.deliver(requested);
    for (const envelope of hold) host.deliver(envelope);
    await until(() => progressOf(answer())[0]?.state === "completed");
    await settle();
    assert.deepEqual(progressOf(answer()), [
      { state: "completed", duration_ms: 7 },
      { state: "running" },
    ]);

    script.begin(run);
    script.answer(run, "12 lines");
    script.begin(run);
    script.answer(run, "3 results");
    script.stream(run, "Done.");
    script.stream(run, "Done.");
    script.finish(run, { reply: "Done." });
    for (const envelope of hold) host.deliver(envelope);
    await answered;
    assert.equal(answer()?.metadata?.run?.status, "completed");
    assert.deepEqual(lasting(session), lastingOf(await saved()));
  });

  it("of an unknown type, or about another run or conversation, are ignored", async () => {
    const { session, script, run, answer, answered, emit } = await sent();
    script.stream(run, "One");
    emit("session_CHAT", { type: "agent.something_new", data: { agent_id: run, text: "?" } });
    emit("session_CHAT", { type: "task.reconsidered", data: { task_id: run } });
    emit("session_CHAT", { type: "tool.something_new" });
    emit("session_CHAT", { type: "agent.run_delta", data: { agent_id: "run_CHILD", text: "?" } });
    emit("session_CHAT", { type: "agent.finished", data: { agent_id: run } });
    emit("session_PLAN", { type: "task.completed", data: { task_id: run } });
    emit("session_CHAT", { type: "task.completed", data: { task_id: "run_CHILD" } });
    script.stream(run, " two");
    await until(() => textOf(answer()) === "One two");
    await settle();
    assert.equal(session.chat.status, "streaming");
    assert.deepEqual(outline(answer()), ["text: One two"]);
    script.finish(run, { reply: "One two" });
    await answered;
  });
});

describe("a run that asks for approval", () => {
  it("waits for a person, whose answer is sent once and shows when the daemon has it", async () => {
    const { session, script, run, answer, answered, acts, saved } = await sent();
    script.callTools(run, [newCommand(run)], "I'll run the tests.");
    await until(() => toolsOf(answer())[0]?.state === "approval-requested");
    const [part] = toolsOf(answer());
    const [waiting] = (await saved()).approvals.slice(-1);
    assert.deepEqual(approvalOf(part), waiting);
    assert.equal(answer()?.metadata?.run?.status, "waiting_approval");
    assert.equal(session.chat.status, "streaming");
    await settle();
    assert.deepEqual(
      acts().map(({ method }) => method),
      ["message.send"],
    );

    const responded = session.respond(waiting, false);
    assert.equal(toolsOf(answer())[0].state, "approval-requested");
    await responded;
    await until(() => toolsOf(answer())[0].state === "output-denied");
    assert.equal(answer()?.metadata?.run?.status, "running");
    script.finish(run, { reply: "I left the tests alone." });
    await answered;
    const [, response, ...others] = acts();
    assert.deepEqual(others, []);
    const { command_id, ...answeredWith } = response.params as Record<string, unknown>;
    assert.ok(command_id);
    assert.deepEqual(answeredWith, {
      id: waiting.id,
      fingerprint: waiting.fingerprint,
      approved: false,
    });
    assert.deepEqual(lasting(session), lastingOf(await saved()));
  });

  it("shows what came of an answer that was given while nothing was followed", async () => {
    for (const isLost of [true, false]) {
      const { session, script, run, answer, answered, acts, host } = await sent();
      script.callTools(run, [newCommand(run)], "I'll run the tests.");
      await until(() => toolsOf(answer())[0]?.state === "approval-requested");
      const asked = approvalOf(toolsOf(answer())[0]);
      if (isLost) host.endSubscriptions("closed");
      else await session.chat.stop();
      await answered;
      await session.respond(asked as Approval, false);
      await until(() => toolsOf(answer())[0].state === "output-denied");
      await until(() => session.chat.status === "streaming");
      assert.deepEqual(
        acts().map(({ method }) => method),
        ["message.send", "approval.respond"],
      );
    }
  });

  it("still waits when the conversation is opened or followed again", async () => {
    const { session, answer, host, acts } = await opened("session_APPROVAL");
    await until(() => session.chat.status === "streaming");
    assert.equal(toolsOf(answer())[0].state, "approval-requested");
    host.endSubscriptions("closed");
    await until(() => session.chat.status === "error");
    void session.reconnect();
    await until(() => session.chat.status === "streaming" && toolsOf(answer()).length);
    assert.equal(toolsOf(answer())[0].state, "approval-requested");
    await settle();
    assert.deepEqual(acts(), []);
  });
});

describe("stopping", () => {
  it("cancels the run, and the answer ends when the daemon says so", async () => {
    const { session, script, run, answer, answered, acts, saved } = await sent();
    script.callTools(run, [READ], "I'll look.");
    script.begin(run);
    await until(() => toolsOf(answer())[0]);
    await session.stop();
    await answered;
    assert.equal(session.chat.status, "ready");
    assert.equal(answer()?.metadata?.run?.status, "cancelled");
    assert.deepEqual(outline(answer()), ["text: I'll look.", "fs_read: output-error"]);
    assert.deepEqual(lasting(session), lastingOf(await saved()));
    assert.deepEqual(acts().at(-1), { method: "run.cancel", params: { id: run } });
    assert.equal(acts().length, 2);
  });

  it("works while the message is still on its way", async () => {
    const { session, answer, acts } = await opened("session_CHAT");
    const answered = session.send("Go on");
    await session.stop();
    await answered;
    assert.equal(answer()?.metadata?.run?.status, "cancelled");
    assert.deepEqual(
      acts().map(({ method }) => method),
      ["message.send", "run.cancel"],
    );
  });

  it("cancels a run that is not followed any more, and shows that it did", async () => {
    for (const isLost of [true, false]) {
      const { session, script, run, answer, answered, acts, saved, host } = await sent();
      script.stream(run, "One");
      script.save(run, "One");
      await until(() => textOf(answer()) === "One");
      // Nothing was read since the message was sent, so only its answer tells which run it is.
      assert.ok(!session.state.conversation?.runs.some(({ id }) => id === run));
      if (isLost) host.endSubscriptions("closed");
      else await session.chat.stop();
      await answered;
      assert.equal(answer()?.metadata?.run?.status, "running");

      await session.stop();
      assert.equal((await saved()).runs.at(-1)?.status, "cancelled");
      await until(() => answer()?.metadata?.run?.status === "cancelled");
      assert.equal(textOf(answer()), "One");
      await until(() => session.chat.status === "ready");
      assert.equal(session.chat.error, undefined);
      assert.deepEqual(acts().slice(1), [{ method: "run.cancel", params: { id: run } }]);
      assert.deepEqual(lasting(session), lastingOf(await saved()));
    }
  });

  it("takes an open request with it, whether the run is followed or not", async () => {
    for (const isLost of [true, false]) {
      const { session, script, run, answer, answered, host } = await sent();
      script.callTools(run, [newCommand(run)], "I'll run the tests.");
      await until(() => toolsOf(answer())[0]?.state === "approval-requested");
      if (isLost) host.endSubscriptions("closed");
      else await session.chat.stop();
      await answered;
      assert.equal(toolsOf(answer())[0].state, "approval-requested");
      await session.stop();
      await until(() => answer()?.metadata?.run?.status === "cancelled");
      assert.equal(toolsOf(answer())[0].state, "output-error");
    }
  });

  it("works for a message on its way that is not followed any more", async () => {
    const { session, answer, acts } = await opened("session_CHAT");
    const answered = session.send("Go on");
    void session.chat.stop();
    await session.stop();
    await answered;
    assert.equal(answer()?.metadata?.run?.status, "cancelled");
    assert.deepEqual(
      acts().map(({ method }) => method),
      ["message.send", "run.cancel"],
    );
  });

  it("does nothing to a run that is over, and shows how it ended", async () => {
    const { session, script, run, answer, answered, acts, host } = await sent();
    host.endSubscriptions("closed");
    await answered;
    script.finish(run, { reply: "All of it." });
    await session.stop();
    await until(() => answer()?.metadata?.run?.status === "completed");
    assert.equal(textOf(answer()), "All of it.");
    const { length } = acts();
    await session.stop();
    assert.equal(acts().length, length);
  });

  it("only what is shown leaves the run alone", async () => {
    const { session, script, run, answer, answered, acts, saved } = await sent();
    script.stream(run, "One");
    await until(() => textOf(answer()) === "One");
    await session.chat.stop();
    await answered;
    script.stream(run, " two");
    script.save(run, "One two");
    await settle();
    assert.equal(textOf(answer()), "One");
    assert.equal((await saved()).runs.at(-1)?.status, "running");
    assert.equal(acts().length, 1);

    void session.reconnect();
    await until(() => textOf(answer()) === "One two");
    assert.equal(session.chat.status, "streaming");
    assert.equal(acts().length, 1);
  });
});

describe("a run that ends another way", () => {
  it("says why it failed", async () => {
    const { session, script, run, answer, answered, acts } = await sent();
    script.save(run, "Updating");
    script.finish(run, { status: "failed", error: "429 Too Many Requests" });
    await answered;
    assert.equal(session.chat.status, "error");
    assert.equal(session.chat.error?.message, "429 Too Many Requests");
    assert.equal(answer()?.metadata?.run?.status, "failed");
    assert.equal(textOf(answer()), "Updating");
    assert.equal(session.state.unsent, undefined);
    await settle();
    assert.equal(acts().length, 1);
  });

  it("was interrupted, told by an event or by what is saved", async () => {
    for (const hasEvent of [true, false]) {
      const { session, script, run, answer, answered, acts, emit, host } = await sent();
      script.callTools(run, [READ], "I'll look.");
      script.begin(run);
      await until(() => toolsOf(answer())[0]);
      script.finish(run, { status: "interrupted" });
      if (hasEvent)
        emit("session_CHAT", {
          type: "run.interrupted",
          data: { run_id: run, reason: "the daemon stopped" },
        });
      else {
        // The daemon came back after it stopped.
        host.endSubscriptions("closed");
        await until(() => session.chat.status === "error");
        void session.reconnect();
      }
      await answered;
      await until(() => session.chat.status === "ready");
      assert.equal(answer()?.metadata?.run?.status, "interrupted");
      assert.equal(textOf(answer()), "I'll look.");
      await settle();
      assert.equal(acts().length, 1);
    }
  });

  // Today's daemon only saves that a run was interrupted, and the connection stays up.
  describe("was interrupted without an event", () => {
    const asks: [string, (session: ChatSession) => Promise<unknown>][] = [
      ["stop", (session) => session.stop()],
      ["reconnect", (session) => session.reconnect()],
      ["load", (session) => session.load()],
    ];
    const isOver = async ({ session, run, answer }: Awaited<ReturnType<typeof sent>>) => {
      await until(() => session.chat.status === "ready", "the answer ends");
      assert.equal(answer()?.id, run);
      assert.equal(answer()?.metadata?.run?.status, "interrupted");
      assert.equal(session.chat.error, undefined);
      assert.equal(session.state.isFollowing, true);
    };

    for (const [name, ask] of asks)
      it(`and ${name} shows it, while the run writes and after it was resumed`, async () => {
        const chats = await sent();
        const { session, script, run, answer, acts, daemon } = chats;
        const cancels = () => acts().filter(({ method }) => method === "run.cancel").length;
        script.stream(run, "Half of it");
        script.save(run, "Half");
        await until(() => textOf(answer()) === "Half of it");
        script.finish(run, { status: "interrupted" });
        await settle();
        assert.equal(session.chat.status, "streaming");
        await ask(session);
        await isOver(chats);
        assert.equal(textOf(answer()), "Half of it");

        // It is resumed, and cannot go on.
        await daemon.call("run.resume", { id: run });
        await until(() => session.chat.status !== "ready");
        await settle();
        script.finish(run, { status: "interrupted", error: "resume_unavailable" });
        await settle();
        assert.notEqual(session.chat.status, "ready");
        await ask(session);
        await isOver(chats);
        assert.equal(answer()?.metadata?.run?.error, "resume_unavailable");
        assert.equal(cancels(), name === "stop" ? 2 : 0);

        void session.send("And now?");
        await until(() => runOf(session) !== undefined && runOf(session) !== run);
      });

    it("and the request it waited with goes when it is answered", async () => {
      const chats = await sent();
      const { session, script, run, answer } = chats;
      script.callTools(run, [newCommand(run)], "I'll run the tests.");
      await until(() => toolsOf(answer())[0]?.state === "approval-requested");
      script.finish(run, { status: "interrupted" });
      const asked = approvalOf(toolsOf(answer())[0]) as Approval;
      await assert.rejects(session.respond(asked, true), /decided/);
      await isOver(chats);
      assert.equal(toolsOf(answer())[0].state, "output-error");
      assert.equal(approvalOf(toolsOf(answer())[0])?.status, "expired");
    });

    it("and it shows by itself after a while, and nothing is done about it", () =>
      hurried(async () => {
        for (const waits of [false, true]) {
          const chats = await sent();
          const { script, run, answer, acts, host } = chats;
          if (waits) script.callTools(run, [newCommand(run)], "I'll run the tests.");
          else script.stream(run, "Half");
          await until(() => answer()?.parts.length);
          await settle();
          script.finish(run, { status: "interrupted" });
          await isOver(chats);
          assert.equal(acts().length, 1);
          const { length } = host.calls;
          await settle();
          assert.equal(host.calls.length, length);
        }
      }));
  });
});

describe("a vault that locks while an answer is written", () => {
  it("takes every message with it", async () => {
    const { registry, session, script, run, answer, answered, host, acts } = await sent();
    script.stream(run, "Private");
    await until(() => textOf(answer()) === "Private");
    const other = registry.open("session_PLAN");
    await until(() => other.state.phase === "ready");
    script.stream(run, " text");
    host.lockVault();
    await answered;
    [session, other].forEach(assertEmpty);
    const { length } = host.calls;
    script.stream(run, " more");
    await settle();
    assertEmpty(session);
    assert.deepEqual(host.calls.slice(length), []);
    await assert.rejects(session.send("Still there?"), /locked/);
    await session.reconnect();
    assert.equal(acts().length, 1);
  });

  it("takes them too when it locked while the connection was lost and something is asked", async () => {
    type Act = (session: ChatSession, asked: Approval) => Promise<unknown>;
    // Following again tells it before a message is sent. The daemon refuses the others.
    const acts: [string, Act][] = [
      ["rpc_subscribe", (session) => session.send("And now?")],
      ["run.cancel", (session) => session.stop()],
      ["approval.respond", (session, asked) => session.respond(asked, true)],
    ];
    for (const [method, act] of acts) {
      const { session, script, run, answer, answered, host } = await sent();
      script.callTools(run, [newCommand(run)], "I'll run the tests.");
      await until(() => toolsOf(answer())[0]?.state === "approval-requested");
      const asked = approvalOf(toolsOf(answer())[0]) as Approval;
      host.endSubscriptions("closed");
      await answered;
      host.lockVault();
      await settle();
      assert.equal(session.state.phase, "ready");
      const { length } = host.calls;
      await act(session, asked).catch((error) => assert.match(String(error), /locked/));
      assert.equal(session.state.phase, "locked");
      assert.ok(host.calls.slice(length).includes(method));
      await settle();
      assertEmpty(session);
      await assert.rejects(session.stop(), /locked/);
    }
  });

  it("opens the conversation anew once it is unlocked", async () => {
    const { registry, daemon, host, session, run, script } = await sent();
    host.lockVault();
    await daemon.call("vault.unlock", { passphrase: "correct horse" });
    registry.unlock();
    const again = registry.open("session_CHAT");
    assert.notEqual(again, session);
    await until(() => again.state.phase === "ready" && again.chat.status !== "ready");
    script.finish(run, { reply: "Back." });
    await until(() => again.chat.status === "ready");
    assert.equal(textOf(again.chat.lastMessage), "Back.");
  });
});
