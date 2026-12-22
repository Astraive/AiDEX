import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { EventEnvelope } from "../dto/daemon";
import type { NotificationEvent, SubscriptionEnded } from "../rpc";
import { createEventLog } from "./events";

function fixture() {
  const sent: NotificationEvent[] = [];
  const ended: SubscriptionEnded[] = [];
  const log = createEventLog({
    notification: (event) => sent.push(event),
    ended: (event) => ended.push(event),
  });
  /** What arrived, as `<event type>@<cursor>` or `watermark@<cursor>`. */
  const received = () =>
    sent
      .splice(0)
      .map(({ method, data }) =>
        method === "events.event"
          ? `${(data as EventEnvelope).event.type}@${(data as EventEnvelope).cursor}`
          : `${method.slice("events.".length)}@${(data as { cursor: number }).cursor}`,
      );
  return { log, sent, ended, received };
}

const one = { session_id: "session_1", workspace_id: "wsp_1" };
const two = { session_id: "session_2" };

describe("the mock event log", () => {
  it("gives durable events consecutive cursors and live output the latest one", () => {
    const { log } = fixture();
    assert.equal(log.emit({ type: "task.started" }).cursor, 1);
    assert.equal(log.emit({ type: "agent.delta", data: { text: "a" } }).cursor, 1);
    assert.equal(log.emit({ type: "task.completed" }).cursor, 2);
    assert.deepEqual(log.latest(), { latest_cursor: 2, oldest_cursor: 1 });
  });

  it("replays what a subscriber missed, without live output", () => {
    const { log, received } = fixture();
    log.emit({ type: "task.started" });
    log.emit({ type: "agent.delta", data: { text: "a" } });
    log.emit({ type: "task.completed" });
    const { initial } = log.subscribe({ after: 1 });
    assert.deepEqual(initial, { after: 1, latest_cursor: 2 });
    assert.deepEqual(received(), ["task.completed@2"]);
    assert.deepEqual(
      log.replay({ after: 0, limit: 1 }).events.map(({ event }) => event.type),
      ["task.started"],
    );
    assert.equal(log.replay({ limit: 1 }).has_more, true);
  });

  it("filters by session and by whole kind segments, and marks progress it left out", () => {
    const { log, received } = fixture();
    log.subscribe({ after: 0, filter: { session_id: "session_1", kinds: ["agent"] } });
    log.emit({ type: "agent.delta", data: { text: "a" } }, one);
    log.emit({ type: "agent.finished" }, one);
    log.emit({ type: "agent.finished" }, two);
    log.emit({ type: "agents.other" }, one);
    assert.deepEqual(received(), [
      "agent.delta@0",
      "agent.finished@1",
      "watermark@1",
      "watermark@2",
      "watermark@3",
    ]);
  });

  it("refuses a cursor from another log", () => {
    const { log } = fixture();
    assert.throws(
      () => log.subscribe({ after: 9 }),
      (error: { kind: string; data: unknown }) => {
        assert.equal(error.kind, "invalid_params");
        assert.deepEqual(error.data, { reason: "cursor_ahead", requested: 9, latest: 0 });
        return true;
      },
    );
  });

  it("stops sending after unsubscribe and reports streams it ends itself", () => {
    const { log, received, ended } = fixture();
    const first = log.subscribe({}).subscription;
    const second = log.subscribe({}).subscription;
    assert.equal(log.unsubscribe(first), true);
    assert.equal(log.unsubscribe(first), false);
    log.emit({ type: "task.started" });
    assert.equal(received().length, 1);
    log.endSubscriptions("connection closed");
    log.emit({ type: "task.completed" });
    assert.deepEqual(ended, [{ subscription: second, reason: "connection closed" }]);
    assert.deepEqual(received(), []);
    assert.equal(log.open(), 0);
  });

  it("can send an envelope twice", () => {
    const { log, received } = fixture();
    log.subscribe({});
    const envelope = log.emit({ type: "task.started" });
    log.deliver(envelope);
    assert.deepEqual(received(), ["task.started@1", "task.started@1"]);
    assert.equal(log.latest().latest_cursor, 1);
  });
});
