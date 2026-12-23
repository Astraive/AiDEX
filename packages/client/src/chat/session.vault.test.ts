import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { message } from "../testing/desktop/nativeView";
import { withTexts, type ChatDaemon } from "./daemon";
import { assertEmpty, interposed, openChats, settle, textOf, until } from "./openChats";
import { vaultLocked } from "./runFollower";
import type { ChatSession } from "./session";

describe("a vault that locked while nothing was heard", () => {
  /** `at`: the call before which the connection is lost and the vault locks. */
  function locksAt(at: string) {
    let isArmed = false;
    const chats = interposed((method) => {
      if (method !== at || !isArmed) return;
      isArmed = false;
      chats.host.endSubscriptions("closed");
      chats.host.lockVault();
    });
    return { ...chats, arm: () => void (isArmed = true) };
  }

  it("takes everything with it when a long text cannot be read any more", async () => {
    const { registry, daemon, script, arm } = locksAt("history.read");
    const params = { session_id: "session_CHAT", command_id: "c1", content: "Go on" };
    const run = await daemon.call("message.send", params);
    script.finish(run.id, { reply: "A long answer. ".repeat(6000) });
    const session = registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    assert.ok(session.chat.messages.length);

    arm();
    await session.load();
    await settle();
    assertEmpty(session);
  });

  it("ends the reading of long texts, which any other failure leaves as excerpts", async () => {
    const texts = Array.from({ length: 12 }, (_, at) => message(at, "assistant", "Long. ".repeat(9000)));
    const refusing = (error: Error) => {
      let reads = 0;
      const call = async () => {
        reads += 1;
        throw error;
      };
      return { daemon: { call } as unknown as ChatDaemon, reads: () => reads };
    };
    const busy = refusing(new Error("the drive was busy"));
    assert.deepEqual(await withTexts(busy.daemon, "session_CHAT", texts), texts);
    assert.equal(busy.reads(), texts.length);
    const locked = refusing(vaultLocked());
    await assert.rejects(withTexts(locked.daemon, "session_CHAT", texts), /locked/);
    await settle();
    assert.ok(locked.reads() < texts.length);
  });

  it("takes everything with it when a message is refused that nobody follows any more", async () => {
    const { registry, arm } = locksAt("message.send");
    const session = registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    arm();
    const answered = session.send("Go on");
    await session.chat.stop();
    await answered;
    assertEmpty(session);
  });

  it("is locked for every chat once one of them is told", async () => {
    type Act = (session: ChatSession) => Promise<unknown>;
    // The daemon refuses the first. Following again brings the event of the second.
    const acts: Act[] = [(session) => session.stop(), (session) => session.reconnect()];
    for (const act of acts) {
      const { registry, host } = openChats();
      const sessions = ["session_CHAT", "session_PLAN"].map((id) => registry.open(id));
      await until(() => sessions.every(({ state }) => state.phase === "ready"));
      host.endSubscriptions("closed");
      host.lockVault();
      await settle();
      for (const { state, chat } of sessions) {
        assert.equal(state.phase, "ready");
        assert.ok(chat.messages.length);
      }
      await act(sessions[0]).catch((error) => assert.match(String(error), /locked/));
      sessions.forEach(assertEmpty);
    }
  });

  it("does not take the chats that were opened after it was unlocked", async () => {
    let refuse = () => {};
    const chats = interposed(
      () => {},
      (method) => {
        if (method === "conversation.get") refuse();
      },
    );
    const { registry, daemon, host } = chats;
    const old = registry.open("session_AGENT");
    await until(() => old.chat.status === "streaming");
    host.lockVault();
    assert.deepEqual(old.chat.messages, []);
    await until(() => old.chat.status === "ready");
    assertEmpty(old);
    await daemon.call("vault.unlock", { passphrase: "correct horse" });
    registry.unlock();
    const next = registry.open("session_AGENT");
    assert.notEqual(next, old);
    await until(() => next.state.phase === "ready");
    // The old chat is only told now.
    const { conversation } = next.state;
    refuse = () => {
      refuse = () => {};
      throw vaultLocked();
    };
    await assert.rejects(old.stop(), /locked/);
    assert.equal(next.state.phase, "ready");
    assert.equal(next.state.conversation, conversation);
    assert.ok(textOf(next.chat.messages[0]));
  });
});

describe("a chat that says what went wrong when the vault locks", () => {
  type Chats = ReturnType<typeof openChats>;
  /** What tells the chats that the vault is locked. */
  const locks: [string, (chats: Chats) => void][] = [
    ["an event", ({ host }) => host.lockVault()],
    ["the app", ({ registry }) => registry.lock()],
  ];

  /** A chat with the answer to a message that was just sent. */
  async function sent() {
    const chats = openChats();
    const session = chats.registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    const answered = session.send("Go on");
    await until(() => session.chat.lastMessage?.role === "assistant");
    return { ...chats, session, answered, run: session.chat.lastMessage?.id as string };
  }

  for (const [teller, lock] of locks) {
    it(`takes the error of a failed run with it, told by ${teller}`, async () => {
      const chats = await sent();
      const { session, script, run, answered } = chats;
      script.finish(run, { status: "failed", error: "project Falcon is over its quota" });
      await answered;
      assert.equal(session.chat.error?.message, "project Falcon is over its quota");
      lock(chats);
      assertEmpty(session);
      await settle();
      assertEmpty(session);
    });

    it(`takes the error of a run that fails just then with it, told by ${teller}`, async () => {
      const chats = await sent();
      const { session, script, run, answered } = chats;
      const seen: unknown[] = [];
      session.chat["~registerErrorCallback"](() => seen.push(session.chat.error));
      script.finish(run, { status: "failed", error: "project Falcon is over its quota" });
      lock(chats);
      await answered;
      await settle();
      assertEmpty(session);
      assert.deepEqual(seen.filter(Boolean), []);
    });
  }

  it("takes a refused message and a conversation that could not be read with it", async () => {
    let isBroken = false;
    const chats = interposed((method) => {
      if (isBroken && /^(message\.send|conversation\.get)$/.test(method))
        throw new Error(`${method} of project Falcon was refused`);
    });
    const { registry } = chats;
    const session = registry.open("session_CHAT");
    await until(() => session.state.phase === "ready");
    isBroken = true;
    await session.send("Go on");
    assert.match(session.chat.error?.message ?? "", /Falcon/);
    assert.equal(textOf(session.state.unsent), "Go on");
    const unread = registry.open("session_PLAN");
    await until(() => unread.state.phase === "failed");
    registry.lock();
    [session, unread].forEach(assertEmpty);
    await settle();
    [session, unread].forEach(assertEmpty);
  });
});

describe("a screen that opens its conversation each time it is drawn", () => {
  /** Draws again, in a turn of its own, whenever what it shows changed. */
  function drawn(registry: ReturnType<typeof openChats>["registry"], id: string) {
    const shown: ChatSession[] = [];
    let isShown = true;
    const draw = () => {
      if (!isShown) return;
      const session = registry.open(id);
      if (session === shown.at(-1)) return;
      shown.push(session);
      session.subscribe(() => setTimeout(draw));
    };
    draw();
    return { shown, draw, leave: () => void (isShown = false) };
  }

  it("asks a locked vault once, and reads the conversation once it is unlocked", async () => {
    const { registry, host, daemon } = openChats("locked");
    const screen = drawn(registry, "session_CHAT");
    try {
      await until(() => screen.shown[0].state.phase === "locked");
      const { length } = host.calls;
      await settle();
      screen.draw();
      assert.equal(screen.shown.length, 1);
      assert.equal(host.calls.length, length);
      assertEmpty(screen.shown[0]);

      await daemon.call("vault.unlock", { passphrase: "correct horse" });
      registry.unlock();
      screen.draw();
      assert.equal(screen.shown.length, 2);
      await until(() => screen.shown[1].state.phase === "ready");
      assert.ok(screen.shown[1].chat.messages.length);
      // Only what the lock emptied is read anew.
      registry.unlock();
      screen.draw();
      assert.equal(screen.shown.length, 2);
    } finally {
      screen.leave();
    }
  });

  it("stays with the chat it shows when the vault locks", async () => {
    const { registry, host } = openChats();
    const screens = ["session_CHAT", "session_PLAN"].map((id) => drawn(registry, id));
    try {
      const shown = () => screens.map((screen) => screen.shown.at(-1) as ChatSession);
      await until(() => shown().every(({ state }) => state.phase === "ready"));
      host.lockVault();
      const { length } = host.calls;
      await settle();
      assert.deepEqual(screens.map((screen) => screen.shown.length), [1, 1]);
      // The end of their subscription.
      assert.ok(host.calls.slice(length).every((name) => name === "rpc_unsubscribe"));
      shown().forEach(assertEmpty);
      // Another drive has other conversations.
      registry.closeAll();
      assert.notEqual(registry.open("session_CHAT"), shown()[0]);
    } finally {
      screens.forEach((screen) => screen.leave());
    }
  });
});
