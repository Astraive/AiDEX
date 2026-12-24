import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { EventEnvelope } from "../dto/daemon";
import type { Approval } from "../dto/sessions";
import { commandCall } from "../testing/desktop/approvalRecords";
import { call } from "../testing/desktop/nativeView";
import type { FreeCall, PendingCall } from "../testing/desktop/state";
import type { ChatDaemon } from "./daemon";
import { approvalOf, type AidexMessage } from "./messages";
import {
  assertEmpty,
  hurried,
  interposed,
  newCommand,
  openChats,
  openDaemon,
  outline,
  settle,
  textOf,
  toolsOf,
  until,
} from "./openChats";
import { createChatRegistry } from "./registry";

/** The run of a message that was just sent. */
async function sent({ registry }: Pick<ReturnType<typeof openChats>, "registry">) {
  const session = registry.open("session_CHAT");
  await until(() => session.state.phase === "ready");
  const answered = session.send("Go on");
  await until(() => session.chat.lastMessage?.role === "assistant");
  return { session, answered, run: session.chat.lastMessage?.id as string };
}

/** The daemon takes the message and cannot say so. `deaf`: its events do not arrive either. */
async function unanswered({ deaf = false } = {}) {
  let isLost = false;
  const chats = interposed(
    (method) => {
      if (method === "message.send" && deaf && !isLost) chats.host.endSubscriptions("closed");
    },
    (method) => {
      if (method !== "message.send" || isLost) return;
      isLost = true;
      throw new Error("the connection was closed");
    },
  );
  const session = chats.registry.open("session_CHAT");
  await until(() => session.state.phase === "ready");
  await session.send("Go on");
  const { runs } = await chats.daemon.call("conversation.get", { id: "session_CHAT" });
  const sent = () => session.chat.messages.filter((message) => textOf(message) === "Go on");
  return { ...chats, session, sent, run: runs.at(-1)?.id as string };
}

/** Chats whose events are on their way until a test lets them `arrive`: a read can be faster. */
function delayed() {
  const opened = openDaemon();
  let late: { type: string; deliver: () => void }[] = [];
  const registry = createChatRegistry({
    ...opened.daemon,
    subscribe: (method, params, handlers) =>
      opened.daemon.subscribe(method, params, {
        ...handlers,
        onData: (data, kind) => {
          const type = (data as Partial<EventEnvelope>).event?.type ?? kind;
          late.push({ type, deliver: () => handlers.onData(data, kind) });
        },
      }),
  });
  /** `only`: events of this type. */
  const arrive = (only?: string) => {
    const arrived = late.filter(({ type }) => only === undefined || type === only);
    late = late.filter((event) => !arrived.includes(event));
    for (const { deliver } of arrived) deliver();
    return settle();
  };
  return { ...opened, registry, arrive };
}

/** A chat that joins the run of another program while that waits, before its events arrive. */
async function joined(
  play: (script: ReturnType<typeof delayed>["script"], run: string, daemon: ChatDaemon) => unknown,
) {
  const chats = delayed();
  const session = chats.registry.open("session_CHAT");
  await until(() => session.state.phase === "ready");
  const params = { session_id: "session_CHAT", command_id: "other", content: "Go on" };
  const { id: run } = await chats.daemon.call("message.send", params);
  await play(chats.script, run, chats.daemon);
  await chats.arrive("task.started");
  const answer = () => outline(session.chat.lastMessage);
  const approve = async () => {
    const asked = toolsOf(session.chat.lastMessage).find(({ state }) => state === "approval-requested");
    assert.ok(asked);
    await session.respond(approvalOf(asked) as Approval, true);
  };
  return { ...chats, session, run, answer, approve };
}

describe("a conversation that is let go of", () => {
  it("is not read or followed again, whatever was on its way", async () => {
    let close = () => {};
    const chats = interposed((method) => {
      if (method === "conversation.get") close();
    });
    const session = chats.registry.open("session_CHAT");
    close = () => {
      // Another program starts a run while the conversation is read.
      chats.emit("session_CHAT", { type: "task.started", data: { task_id: "run_OTHER" } });
      chats.registry.close("session_CHAT");
    };
    await until(() => chats.host.calls.includes("conversation.get"));
    await settle();
    const { length } = chats.host.calls;
    chats.emit("session_CHAT", { type: "task.started", data: { task_id: "run_OTHER" } });
    await settle();
    assert.equal(chats.host.calls.length, length);
    assert.equal(chats.openStreams(), 0);
    assert.deepEqual(session.chat.messages, []);
    await assert.rejects(session.send("Still there?"), /closed/);
  });

  it("is not followed when it was let go of as soon as it was shown", async () => {
    const { registry, host, openStreams } = openChats();
    const session = registry.open("session_AGENT");
    session.subscribe(() => {
      if (session.state.phase === "ready") registry.close("session_AGENT");
    });
    await until(() => session.state.phase === "ready");
    await settle();
    assert.equal(session.chat.status, "ready");
    assert.equal(host.calls.at(-1), "rpc_unsubscribe");
    assert.equal(openStreams(), 0);
  });

  it("ends the subscription with the last one", async () => {
    const { registry, openStreams } = openChats();
    const first = registry.open("session_CHAT");
    const second = registry.open("session_PLAN");
    await until(() => first.state.phase === "ready" && second.state.phase === "ready");
    assert.equal(openStreams(), 1);
    registry.close("session_CHAT");
    await settle();
    assert.equal(openStreams(), 1);
    registry.closeAll();
    await until(() => openStreams() === 0);
  });
});

describe("a run that changes while its conversation is opened", () => {
  it("shows its end when it ended before it was followed", async () => {
    let reads = 0;
    const chats = interposed((method) => {
      // The first read says that the run works; it is over at the second.
      if (method === "conversation.get" && ++reads === 2)
        chats.script.finish("run_AGENT", { reply: "All done." });
    });
    const running = (await chats.daemon.call("conversation.get", { id: "session_AGENT" })).runs.at(
      -1,
    );
    assert.equal(running?.id, "run_AGENT");
    const session = chats.registry.open("session_AGENT");
    await until(() => session.chat.lastMessage?.metadata?.run?.status === "completed");
    assert.ok(textOf(session.chat.lastMessage).endsWith("All done."));
    assert.equal(session.chat.status, "ready");
  });

  it("keeps a message back while it is about to be followed", async () => {
    const chats = openChats();
    const session = chats.registry.open("session_AGENT");
    const loaded = session.load();
    await loaded;
    await assert.rejects(session.send("And the docs"), /still working/);
    await until(() => session.chat.status === "streaming");
    assert.deepEqual(chats.acts(), []);
  });

  it("shows what a resumed run wrote after it was seen interrupted", async () => {
    const chats = openChats();
    const { session, run, answered } = await sent(chats);
    chats.script.save(run, "Half");
    chats.script.finish(run, { status: "interrupted" });
    chats.emit("session_CHAT", {
      type: "run.interrupted",
      data: { run_id: run, reason: "the daemon stopped" },
    });
    await answered;
    assert.equal(textOf(session.chat.lastMessage), "Half");
    chats.host.endSubscriptions("closed");

    // Another program goes on with it meanwhile.
    await chats.daemon.call("run.resume", { id: run });
    chats.script.finish(run, { reply: "Half and the rest." });
    await session.reconnect();
    await until(() => session.chat.lastMessage?.metadata?.run?.status === "completed");
    assert.equal(textOf(session.chat.lastMessage), "Half and the rest.");
  });
});

describe("a message whose answer from the daemon was lost", () => {
  it("is not kept as unsent once the conversation has it", async () => {
    const { session, sent, script, run, acts } = await unanswered();
    await until(() => session.chat.lastMessage?.id === run);
    assert.equal(session.state.unsent, undefined);
    assert.equal(session.chat.error, undefined);
    assert.equal(sent().length, 1);
    script.finish(run, { reply: "Here it is." });
    await until(() => session.chat.status === "ready");
    assert.equal(textOf(session.chat.lastMessage), "Here it is.");
    assert.equal(acts().length, 1);
  });

  it("starts nothing new when it is sent again, and shows how far its run is", async () => {
    const { session, sent, script, run, daemon } = await unanswered({ deaf: true });
    assert.equal(session.chat.status, "error");
    assert.equal(textOf(session.state.unsent), "Go on");
    // The daemon had it all along, and its run went on.
    script.stream(run, "Half of it");
    script.save(run, "Half of");
    const answered = session.resend();
    await until(() => textOf(session.chat.lastMessage) === "Half of");
    assert.equal(session.state.unsent, undefined);
    script.finish(run, { reply: "Half of it and the rest." });
    await answered;
    assert.equal(textOf(session.chat.lastMessage), "Half of it and the rest.");
    assert.equal(sent().length, 1);
    const { runs } = await daemon.call("conversation.get", { id: "session_CHAT" });
    assert.equal(runs.at(-1)?.id, run);
  });
});

describe("sending", () => {
  it("shows first what happened while nothing was followed", async () => {
    for (const isLost of [true, false]) {
      const chats = openChats();
      const { session, answered, run } = await sent(chats);
      if (isLost) chats.host.endSubscriptions("closed");
      else await session.chat.stop();
      await answered;
      assert.equal(session.chat.lastMessage?.metadata?.run?.status, "running");
      chats.script.finish(run, { reply: "All of it." });
      void session.send("And now?");
      await until(() => session.chat.lastMessage?.id !== run && session.chat.status === "submitted");
      const shown = session.chat.messages.slice(-4).map((message) => {
        const status = message.metadata?.run?.status;
        return status ? `${status}: ${textOf(message)}` : textOf(message);
      });
      assert.deepEqual(shown, ["Go on", "completed: All of it.", "And now?", "running: "]);
      assert.equal(session.state.isFollowing, true);
      assert.deepEqual(
        chats.acts().map(({ method }) => method),
        ["message.send", "message.send"],
      );
      chats.registry.closeAll();
    }
  });

  it("does not start while the last answer turns out to go on", async () => {
    const chats = openChats();
    const { session, answered, run } = await sent(chats);
    chats.host.endSubscriptions("closed");
    await answered;
    await assert.rejects(session.send("And now?"), /still working/);
    await until(() => session.chat.status === "submitted");
    assert.equal(session.chat.lastMessage?.id, run);
    assert.equal(chats.acts().length, 1);
  });

  it("keeps a message that was refused after it was not followed any more", async () => {
    const chats = interposed((method) => {
      if (method === "message.send") throw new Error("the drive was busy");
    });
    const session = chats.registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    const before = session.chat.messages.length;
    const answered = session.send("Go on");
    void session.chat.stop();
    await answered;
    assert.equal(textOf(session.state.unsent), "Go on");
    assert.equal(session.chat.messages.length, before);
  });

  it("takes everything with it when the daemon says that the vault is locked", async () => {
    const chats = interposed((method) => {
      if (method !== "message.send") return;
      // Its event never arrives.
      chats.host.endSubscriptions("closed");
      chats.host.lockVault();
    });
    const session = chats.registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    await session.send("Go on");
    await settle();
    assertEmpty(session);
  });
});

describe("stopping", () => {
  it("finds a run that only the daemon knows of", async () => {
    const { session, run, daemon, acts } = await unanswered({ deaf: true });
    assert.equal(session.chat.status, "error");
    await session.stop();
    const { runs } = await daemon.call("conversation.get", { id: "session_CHAT" });
    assert.deepEqual([runs.at(-1)?.id, runs.at(-1)?.status], [run, "cancelled"]);
    assert.deepEqual(acts().at(-1), { method: "run.cancel", params: { id: run } });
    assert.equal(session.chat.lastMessage?.metadata?.run?.status, "cancelled");
    assert.equal(session.state.unsent, undefined);
  });

  it("says so when it was not done, and can be tried again", async () => {
    let isBroken = true;
    const chats = interposed((method) => {
      if (method === "run.cancel" && isBroken) throw new Error("the drive was busy");
    });
    const { session, answered } = await sent(chats);
    await session.chat.stop();
    await answered;
    await assert.rejects(session.stop(), /busy/);
    const shown = () => session.chat.lastMessage?.metadata?.run?.status;
    assert.equal(shown(), "running");
    isBroken = false;
    await session.stop();
    assert.equal(shown(), "cancelled");
  });
});

describe("following", () => {
  it("is not claimed when the connection was lost while it was made", async () => {
    let isFirst = true;
    const chats = interposed((method) => {
      if (method !== "events.subscribe" || !isFirst) return;
      isFirst = false;
      chats.host.endSubscriptions("closed");
    });
    const session = chats.registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    assert.equal(session.state.isFollowing, false);
    await session.reconnect();
    assert.equal(session.state.isFollowing, true);
  });

  it("ends, and can be asked for again, when the connection is lost before it began", async () => {
    // The daemon ended the subscription before the page knew that it had one.
    let isLost = false;
    const opened = openDaemon();
    const registry = createChatRegistry({
      ...opened.daemon,
      subscribe: (...given) => {
        const subscribed = opened.daemon.subscribe(...given);
        if (isLost) queueMicrotask(() => opened.host.endSubscriptions("closed"));
        return subscribed;
      },
    });
    const { script, acts } = opened;
    isLost = true;
    const session = registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    assert.equal(session.state.isFollowing, false);
    assert.equal(opened.openStreams(), 0);

    // A message is not sent while nothing would tell what becomes of it.
    await session.send("Go on");
    assert.equal(session.chat.status, "error");
    assert.match(session.chat.error?.message ?? "", /network/);
    assert.equal(textOf(session.state.unsent), "Go on");
    assert.equal(session.state.isFollowing, false);
    assert.deepEqual(acts(), []);

    isLost = false;
    const answered = session.resend();
    await until(() => session.chat.lastMessage?.role === "assistant");
    const run = session.chat.lastMessage?.id as string;
    // It is lost again while a run is followed, and once more on the way back.
    opened.host.endSubscriptions("closed");
    await answered;
    isLost = true;
    await session.reconnect();
    await until(() => session.chat.status === "error");
    await settle();
    assert.equal(session.chat.status, "error");
    assert.equal(session.state.isFollowing, false);

    isLost = false;
    script.finish(run, { reply: "Here it is." });
    await session.reconnect();
    await until(() => session.chat.status === "ready");
    assert.equal(textOf(session.chat.lastMessage), "Here it is.");
    assert.equal(acts().length, 1);
  });

  it("reads again when a read failed that an approval waits for", async () => {
    let fails = false;
    const chats = interposed((method) => {
      if (method !== "conversation.get" || !fails) return;
      fails = false;
      throw new Error("the drive was busy");
    });
    const { session, run } = await sent(chats);
    fails = true;
    chats.script.callTools(run, [commandCall(run)], "I'll run the tests.");
    await until(() => toolsOf(session.chat.lastMessage)[0]?.state === "approval-requested");
    assert.equal(fails, false);
  });

  it("is given up as lost when the conversation cannot be read any more", async () => {
    let isBroken = false;
    const chats = interposed((method) => {
      if (method === "conversation.get" && isBroken) throw new Error("the drive was busy");
    });
    const { session, run, answered } = await sent(chats);
    isBroken = true;
    chats.script.callTools(run, [commandCall(run)], "I'll run the tests.");
    await answered;
    assert.equal(session.chat.status, "error");
    assert.match(session.chat.error?.message ?? "", /network/);
    // The connection is there, so what others start is still heard.
    assert.equal(session.state.isFollowing, true);
    isBroken = false;
    void session.reconnect();
    await until(() => toolsOf(session.chat.lastMessage)[0]?.state === "approval-requested");
    assert.equal(session.chat.status, "streaming");
  });

  it("shows what happened since when it is followed again after it was given up", async () => {
    let isBroken = false;
    const chats = interposed((method) => {
      if (method === "conversation.get" && isBroken) throw new Error("the drive was busy");
    });
    const { session, run, answered } = await sent(chats);
    isBroken = true;
    chats.script.finish(run, { reply: "All of it." });
    await answered;
    assert.equal(session.chat.status, "error");
    // Another program asks something, which only its event tells of.
    const params = { session_id: "session_CHAT", command_id: "other", content: "And now?" };
    const next = await chats.daemon.call("message.send", params);
    await settle();
    isBroken = false;
    await session.reconnect();
    await until(() => session.chat.lastMessage?.id === next.id);
    const shown = session.chat.messages.slice(-3).map(textOf);
    assert.deepEqual(shown, ["All of it.", "And now?", ""]);
    assert.equal(chats.acts().length, 2);
  });

  it("never shows an answer as finished before all of it was read", async () => {
    // How often its last read fails: it is tried again, and given up in the end.
    for (const times of [1, Infinity]) {
      let failures = 0;
      const chats = interposed((method) => {
        if (method !== "conversation.get" || failures === 0) return;
        failures -= 1;
        throw new Error("the drive was busy");
      });
      const { session, run, answered } = await sent(chats);
      const shown = () => {
        const { metadata } = session.chat.lastMessage ?? {};
        return [session.chat.status, metadata?.run?.status, textOf(session.chat.lastMessage)];
      };
      chats.script.stream(run, "All");
      await until(() => textOf(session.chat.lastMessage) === "All");
      failures = times;
      chats.script.finish(run, { reply: "All of it." });
      assert.deepEqual(shown(), ["streaming", "running", "All"]);
      await answered;
      if (times === Infinity) {
        assert.deepEqual(shown(), ["error", "running", "All"]);
        assert.match(session.chat.error?.message ?? "", /network/);
        failures = 0;
        await session.reconnect();
        await until(() => session.chat.status === "ready");
      }
      assert.deepEqual(shown(), ["ready", "completed", "All of it."]);
      assert.equal(chats.acts().length, 1);
    }
  });

  it("reads a long text once, however long the run waits after it", () =>
    hurried(async () => {
      const { daemon, script, registry, asked } = openChats();
      const params = { session_id: "session_CHAT", command_id: "other", content: "Go on" };
      const { id: run } = await daemon.call("message.send", params);
      const text = "I'll run the tests. ".repeat(500);
      script.callTools(run, [newCommand(run)], text);
      const session = registry.open("session_CHAT");
      await until(() => session.chat.status === "streaming");
      const count = (name: string) => asked.filter(({ method }) => method === name).length;
      // Reading a text counts as use of the vault, unlike a look at the conversation.
      const texts = count("history.read");
      const looks = count("conversation.get");
      await until(() => count("conversation.get") > looks + 2);
      assert.equal(count("history.read"), texts);
      assert.equal(textOf(session.chat.lastMessage), text);
    }));

  it("reads a long text again when it grew", async () => {
    const { daemon, script, registry } = openChats();
    const params = { session_id: "session_CHAT", command_id: "other", content: "Go on" };
    const { id: run } = await daemon.call("message.send", params);
    const text = "One more line.\n".repeat(500);
    script.save(run, text);
    const session = registry.open("session_CHAT");
    await until(() => textOf(session.chat.lastMessage) === text && session.chat.status === "streaming");
    script.save(run, text + text);
    await session.load();
    await until(() => textOf(session.chat.lastMessage) === text + text);
  });

  it("ends with the answer once that was read, whatever becomes of the connection", async () => {
    const chats = delayed();
    const { session, run, answered } = await sent(chats);
    const questions = [{ id: "q1", text: "Which one?", options: [], multiple: false }];
    chats.emit("session_CHAT", {
      type: "agent.question",
      data: { agent_id: run, request_id: "r1", status: "asked", questions },
    });
    chats.script.stream(run, "All of it.");
    await chats.arrive();
    assert.equal(textOf(session.chat.lastMessage), "All of it.");
    // It is read before the event that says so arrives, which it then never does.
    chats.script.finish(run, { reply: "All of it." });
    await session.load();
    chats.host.endSubscriptions("closed");
    await answered;
    const { metadata, parts } = session.chat.lastMessage as AidexMessage;
    const texts = parts.map((part) => part.type === "text" && [part.text, part.state]);
    assert.equal(session.chat.status, "ready");
    assert.equal(metadata?.run?.status, "completed");
    assert.deepEqual(metadata?.live?.questions, []);
    assert.deepEqual(texts, [["All of it.", "done"]]);
  });

  it("goes on with the run that works now, not with one that ended", async () => {
    const chats = openChats();
    const { session, answered, run } = await sent(chats);
    chats.host.endSubscriptions("closed");
    await answered;
    chats.script.finish(run, { reply: "All of it." });
    // Another program sends the next message.
    const params = { session_id: "session_CHAT", command_id: "other", content: "And now?" };
    const next = await chats.daemon.call("message.send", params);
    await session.load();
    chats.script.save(next.id, "This.");
    chats.script.stream(next.id, "This.");
    await until(() => textOf(session.chat.lastMessage) === "This.");
    assert.equal(session.chat.lastMessage?.id, next.id);
    assert.equal(session.chat.status, "streaming");
  });

  it("stays given up until it is asked for, whoever started a run meanwhile", async () => {
    const chats = openChats();
    const { session, answered } = await sent(chats);
    chats.emit("session_CHAT", { type: "task.started", data: { task_id: "run_OTHER" } });
    chats.host.endSubscriptions("closed");
    await answered;
    const { length } = chats.host.calls;
    await settle();
    assert.equal(chats.host.calls.length, length);
    assert.equal(session.chat.status, "error");
    assert.equal(session.state.isFollowing, false);
  });

  it("shows repeated lines as often as they were written", async () => {
    const line = "| pending |\n";
    let during = () => {};
    const chats = interposed((method) => {
      if (method === "conversation.get") during();
    });
    const { session, run, answered } = await sent(chats);
    const text = () => textOf(session.chat.lastMessage);
    chats.script.stream(run, line.repeat(3));
    chats.script.save(run, line.repeat(3));
    await until(() => text() === line.repeat(3));
    chats.host.endSubscriptions("closed");
    await answered;
    // Three more come after it is followed again and before the conversation is read.
    during = () => {
      during = () => {};
      for (let written = 4; written <= 6; written += 1) chats.script.stream(run, line);
      chats.script.save(run, line.repeat(6));
    };
    void session.reconnect();
    await until(() => session.chat.status === "streaming");
    await settle();
    assert.equal(text(), line.repeat(6));
    chats.script.finish(run, { reply: line.repeat(6) });
    await until(() => session.chat.status === "ready");
    assert.equal(text(), line.repeat(6));
    await session.load();
    assert.equal(text(), line.repeat(6));
  });

  it("says nothing twice that was written just before a request", async () => {
    let during = () => {};
    const chats = interposed((method) => {
      if (method === "conversation.get") during();
    });
    const { session, run, answered } = await sent(chats);
    chats.host.endSubscriptions("closed");
    await answered;
    during = () => {
      during = () => {};
      chats.script.stream(run, "I'll run the tests.");
      chats.script.callTools(run, [commandCall(run)], "I'll run the tests.");
    };
    void session.reconnect();
    await until(() => toolsOf(session.chat.lastMessage)[0]?.state === "approval-requested");
    await settle();
    assert.deepEqual(outline(session.chat.lastMessage), [
      "text: I'll run the tests.",
      "shell_exec: approval-requested",
    ]);
  });

  it("says nothing twice that was written before it joined a run that waits", async () => {
    const { session, script, run, answer, arrive, approve } = await joined((script, run) => {
      for (const text of ["I'll run ", "the ", "tests."]) script.stream(run, text);
      const command = { ...newCommand(run), outcome: { result: "3 pass" } };
      script.callTools(run, [command], "I'll run the tests.");
    });
    const asked = ["text: I'll run the tests.", "shell_exec: approval-requested"];
    assert.deepEqual(answer(), asked);
    await arrive();
    assert.deepEqual(answer(), asked);

    await approve();
    script.proceed(run);
    script.stream(run, "They ");
    script.stream(run, "pass.");
    await arrive();
    const done = ["text: I'll run the tests.", "shell_exec: output-available", "text: They pass."];
    assert.deepEqual(answer(), done);

    // Nothing more of it is saved, so what is shown now stays.
    script.finish(run, { status: "cancelled" });
    await arrive();
    assert.equal(session.chat.status, "ready");
    assert.deepEqual(answer(), done);
  });

  it("says nothing twice when several steps of the run come late, and shows all that is new", async () => {
    // Its first step is a call that is told by its saved id or not, or one that was approved.
    for (const first of ["named", "unnamed", "approved"]) {
      const tool = first === "approved" ? "fs_write" : "fs_read";
      const { session, script, run, answer, arrive, approve } = await joined(async (script, run, daemon) => {
        const step = { call: call("t0", tool, { path: "a.ts" }) };
        script.stream(run, "First I look. ");
        if (first === "approved") {
          const { fingerprint } = newCommand(run).approval;
          const request = { ...newCommand(run).approval, id: "approval_FIRST", tool_name: tool };
          const outcome = { result: "written" };
          script.callTools(run, [{ ...step, approval: request, outcome }], "First I look. ");
          const id = request.id;
          await daemon.call("approval.respond", { id, fingerprint, approved: true, command_id: "a" });
          script.proceed(run);
        } else {
          script.callTools(run, [step], "First I look. ");
          script.begin(run, { named: first === "named" });
          script.answer(run, "12 lines");
        }
        script.stream(run, "Now I run it.");
        script.callTools(run, [{ ...newCommand(run), outcome: { result: "3 pass" } }], "Now I run it.");
      });
      const before = ["text: First I look. ", `${tool}: output-available`, "text: Now I run it."];
      const asked = [...before, "shell_exec: approval-requested"];
      assert.deepEqual(answer(), asked);
      await arrive();
      assert.deepEqual(answer(), asked);

      // The request was answered, so these are the same words once more.
      await approve();
      script.proceed(run);
      script.stream(run, "Now I run it.");
      await arrive();
      const done = [...before, "shell_exec: output-available", "text: Now I run it."];
      assert.deepEqual(answer(), done);
      script.finish(run, { status: "cancelled" });
      await arrive();
      await session.load();
      assert.equal(session.chat.status, "ready");
      assert.deepEqual(answer(), done);
    }
  });

  it("shows the same words again when a run that it found waiting goes on with them", async () => {
    const words = "Now I run it.";
    const waits: [string, (run: string) => PendingCall | FreeCall][] = [
      ["shell_exec", (run) => ({ ...newCommand(run), outcome: { result: "3 pass" } })],
      ["fs_read", () => ({ call: call("t0", "fs_read", { path: "a.ts" }) })],
    ];
    for (const [tool, waitsFor] of waits) {
      const { daemon, script, registry } = openChats();
      const params = { session_id: "session_CHAT", command_id: "other", content: "Go on" };
      const { id: run } = await daemon.call("message.send", params);
      script.callTools(run, [waitsFor(run)], words);
      const session = registry.open("session_CHAT");
      await until(() => session.chat.status === "streaming" && toolsOf(session.chat.lastMessage)[0]);
      const { approval } = toolsOf(session.chat.lastMessage)[0];
      if (approval) {
        await session.respond(approval.descriptor as Approval, true);
        script.proceed(run);
      } else {
        script.begin(run, { named: true });
        script.answer(run, "12 lines");
      }
      script.stream(run, words);
      await until(() => textOf(session.chat.lastMessage) === words + words);
      script.finish(run, { status: "cancelled" });
      await until(() => session.chat.status === "ready");
      const shown = [`text: ${words}`, `${tool}: output-available`, `text: ${words}`];
      assert.deepEqual(outline(session.chat.lastMessage), shown);
    }
  });

  it("goes on with a run that is resumed while it is read as interrupted", async () => {
    // Whether an event told that it was interrupted, or only what is saved.
    for (const isTold of [false, true]) {
      const { daemon, script, emit } = openDaemon();
      let resume = async () => {};
      const registry = createChatRegistry({
        ...daemon,
        call: async (method, params) => {
          const answer = structuredClone(await daemon.call(method, params));
          if (method === "conversation.get") await resume();
          return answer;
        },
      });
      const { session, run } = await sent({ registry });
      script.finish(run, { status: "interrupted" });
      resume = async () => {
        resume = async () => {};
        await daemon.call("run.resume", { id: run });
      };
      const data = { run_id: run, reason: "the daemon stopped" };
      if (isTold) emit("session_CHAT", { type: "run.interrupted", data });
      else await session.load();
      await settle();
      assert.notEqual(session.chat.status, "ready");
      assert.equal(session.chat.lastMessage?.metadata?.run?.status, "running");
      script.finish(run, { reply: "Here it is." });
      await until(() => session.chat.status === "ready");
      assert.equal(textOf(session.chat.lastMessage), "Here it is.");
    }
  });

  it("keeps what was heard just before the connection was lost", async () => {
    let lose = () => {};
    const chats = interposed((method) => {
      if (method === "conversation.get") lose();
    });
    const { session, run, answered } = await sent(chats);
    lose = () => {
      lose = () => {};
      chats.emit("session_CHAT", { type: "model.fallback", data: { from: "a", to: "b", reason: "busy" } });
      chats.host.endSubscriptions("closed");
    };
    chats.script.callTools(run, [commandCall(run)], "I'll run the tests.");
    await answered;
    assert.equal(session.chat.status, "error");
    void session.reconnect();
    await until(() => session.chat.status === "streaming");
    assert.deepEqual(outline(session.chat.lastMessage).toSorted(), [
      "data-notice",
      "shell_exec: approval-requested",
      "text: I'll run the tests.",
    ]);
  });
});
