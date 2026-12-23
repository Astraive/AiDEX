import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { EventEnvelope, SubscribeParams } from "../dto/daemon";
import { AidexError } from "../errors";
import type { SubscribeHandlers } from "../rpc";
import type { ChatDaemon } from "./daemon";
import { EventHub, type Follower } from "./eventHub";
import { openChats, until } from "./openChats";

const event = (cursor: number, type: string, session_id = "a"): EventEnvelope => ({
  version: 2,
  cursor,
  scope: { session_id },
  occurred_at: "2026-10-13T00:00:00Z",
  event: { type, data: {} },
});

/** A daemon whose streams a test holds in its hands. */
function fakeDaemon({ latest = 7, refuse }: { latest?: number; refuse?: (after: number) => unknown } = {}) {
  const streams: { after: number; handlers: SubscribeHandlers; isOpen: boolean }[] = [];
  const daemon = {
    call: async () => ({ latest_cursor: latest, oldest_cursor: 1 }),
    subscribe: async (_: string, { after = 0 }: SubscribeParams, handlers: SubscribeHandlers) => {
      const refusal = refuse?.(after);
      if (refusal) throw refusal;
      const stream = { after, handlers, isOpen: true };
      streams.push(stream);
      return {
        id: `sub-${streams.length}`,
        initial: null,
        unsubscribe: async () => void (stream.isOpen = false),
      };
    },
  } as unknown as ChatDaemon;
  return { daemon, streams };
}

function follower() {
  const heard: string[] = [];
  const lost: Error[] = [];
  const follow: Follower = {
    event: ({ event: { type }, cursor }) => heard.push(`${type}@${cursor}`),
    dropped: (error) => lost.push(error),
    locked: () => heard.push("locked"),
  };
  return { heard, lost, follow };
}

describe("the event stream of the chats", () => {
  it("is one, however many conversations are open", async () => {
    const { registry, openStreams, host } = openChats();
    const ids = ["session_AGENT", "session_COMMAND", "session_CHAT", "session_APPROVAL", "session_PLAN"];
    const sessions = [...ids, ...ids].map((id) => registry.open(id));
    await until(() => sessions.every(({ state }) => state.phase === "ready" && state.isFollowing));
    assert.equal(new Set(sessions).size, ids.length);
    assert.equal(openStreams(), 1);
    assert.equal(host.calls.filter((name) => name === "rpc_subscribe").length, 1);
    registry.closeAll();
    await until(() => openStreams() === 0);
  });

  it("gives a conversation its own events, each stored one once", async () => {
    const { daemon, streams } = fakeDaemon();
    const hub = new EventHub(daemon);
    const [a, b] = [follower(), follower()];
    await Promise.all([hub.attach("a", a.follow), hub.attach("b", b.follow)]);
    assert.deepEqual(streams.map(({ after }) => after), [7]);
    const [{ handlers }] = streams;
    for (const next of [
      event(9, "tool.started"),
      event(8, "tool.requested"),
      event(9, "tool.started"),
      // Live output has the cursor of the last stored event, and can say the same thing twice.
      event(9, "agent.run_delta"),
      event(9, "agent.run_delta"),
      event(10, "task.completed", "b"),
    ])
      handlers.onData(next, "events.event");
    assert.deepEqual(a.heard, [
      "tool.started@9",
      "tool.requested@8",
      "agent.run_delta@9",
      "agent.run_delta@9",
    ]);
    assert.deepEqual(b.heard, ["task.completed@10"]);
    handlers.onData({ ...event(11, "vault.locked"), scope: {} }, "events.event");
    assert.deepEqual([a.heard.at(-1), b.heard.at(-1)], ["locked", "locked"]);
  });

  it("goes on after the last cursor the daemon confirmed, once somebody follows again", async () => {
    const { daemon, streams } = fakeDaemon();
    const hub = new EventHub(daemon);
    const { heard, lost, follow } = follower();
    const release = await hub.attach("a", follow);
    streams[0].handlers.onData(event(8, "tool.requested"), "events.event");
    streams[0].handlers.onData({ cursor: 8 }, "events.watermark");
    streams[0].handlers.onData(event(9, "tool.started"), "events.event");
    streams[0].handlers.onEnd?.({ subscription: "sub-1", reason: "closed" });
    assert.ok(lost[0] instanceof TypeError);
    release();
    assert.equal(streams.length, 1);
    // A stream that ended has nothing more to say.
    streams[0].handlers.onData(event(10, "tool.completed"), "events.event");

    await hub.attach("a", follow);
    assert.deepEqual(streams.map(({ after }) => after), [7, 8]);
    streams[1].handlers.onData(event(9, "tool.started"), "events.event");
    streams[1].handlers.onData(event(10, "tool.completed"), "events.event");
    assert.deepEqual(heard, ["tool.requested@8", "tool.started@9", "tool.completed@10"]);
  });

  it("starts at the newest event when the ones in between are gone", async () => {
    let latest = 7;
    const expired = new AidexError({
      code: "invalid_argument",
      kind: "invalid_params",
      message: "gone",
      data: { reason: "cursor_expired", oldest_available: 90 },
    });
    const { daemon, streams } = fakeDaemon({ refuse: (after) => after < latest && expired });
    (daemon as { call: unknown }).call = async () => ({ latest_cursor: latest });
    const hub = new EventHub(daemon);
    await hub.attach("a", follower().follow);
    streams[0].handlers.onEnd?.({ subscription: "sub-1", reason: "closed" });
    latest = 95;
    await hub.attach("a", follower().follow);
    assert.deepEqual(streams.map(({ after }) => after), [7, 95]);
  });

  it("can be asked for again after it was refused", async () => {
    let isRefused = true;
    const limit = new AidexError({ code: "unavailable", kind: "subscription_limit", message: "" });
    const { daemon, streams } = fakeDaemon({ refuse: () => isRefused && limit });
    const hub = new EventHub(daemon);
    await assert.rejects(hub.attach("a", follower().follow), limit);
    isRefused = false;
    const release = await hub.attach("a", follower().follow);
    assert.equal(streams.length, 1);
    release();
    await until(() => !streams[0].isOpen);
  });
});
