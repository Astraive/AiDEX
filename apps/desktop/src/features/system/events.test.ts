import assert from "node:assert/strict";
import { test } from "node:test";
import type { EventEnvelope } from "@aidex/client/dto/daemon";
import { EPHEMERAL_EVENTS } from "@aidex/client/dto/events";
import { activityEntry, withActivity } from "./events";

const envelope = (type: string, cursor: number, data: Record<string, unknown> = {}): EventEnvelope => ({
  version: 2,
  cursor,
  scope: { session_id: "conversation-a" },
  occurred_at: "2026-10-13T00:00:00Z",
  event: { type, data },
});

const listed = (envelopes: EventEnvelope[], limit = 12) =>
  envelopes
    .reduce<readonly EventEnvelope[]>((events, next) => withActivity(events, next, limit), [])
    .map((event) => activityEntry(event).text);

test("activity never shows a run's output, reasoning or other private details", () => {
  const live = [...EPHEMERAL_EVENTS].map((type) =>
    envelope(type, 7, { agent_id: "run-1", text: "private", message: "private", chunk: "private" }),
  );
  assert.deepEqual(listed([envelope("task.started", 7, { task_id: "run-1" }), ...live]), [
    "task started (task id: run-1)",
  ]);
});

test("activity keeps the newest events, each once", () => {
  const events = [envelope("task.started", 1), envelope("tool.started", 2), envelope("tool.completed", 3)];
  assert.deepEqual(listed([...events, events[2]], 2), ["tool completed", "tool started"]);
});
