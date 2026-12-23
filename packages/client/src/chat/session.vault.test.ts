import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { message } from "../testing/desktop/nativeView";
import { withTexts, type ChatDaemon } from "./daemon";
import { interposed, openChats, settle, textOf, until } from "./openChats";
import { vaultLocked } from "./runFollower";
import type { ChatSession } from "./session";

const isEmpty = ({ chat, state }: ChatSession) => {
  assert.equal(state.phase, "locked");
  assert.deepEqual(chat.messages, []);
  assert.equal(state.conversation, undefined);
  assert.equal(state.unsent, undefined);
  assert.equal(state.isFollowing, false);
};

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
    isEmpty(session);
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
    isEmpty(session);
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
      sessions.forEach(isEmpty);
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
    isEmpty(old);
    await daemon.call("vault.unlock", { passphrase: "correct horse" });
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
