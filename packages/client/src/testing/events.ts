// The daemon's event log and `events.subscribe` stream (protocol/events/README.md), so a test can
// script what a session streams: durable events take the next cursor and can be replayed, live-only
// ones carry the latest cursor and are gone once sent.
import type {
  EventEnvelope,
  EventFilter,
  EventKind,
  EventScope,
  EventsSubscribed,
  LatestCursor,
  ReplayPage,
  ReplayParams,
  SubscribeParams,
} from "../dto/daemon";
import type { NotificationEvent, SubscriptionEnded } from "../rpc";
import { refuse } from "./handlers";

/** The private content of a run: never stored, and withheld while the vault is locked. */
const LIVE_DETAILS = new Set([
  "agent.thinking_delta",
  "agent.usage",
  "agent.todos",
  "agent.subagent",
  "agent.queue",
  "agent.question",
  "agent.notice",
  "tool.detail",
]);
const LIVE_ONLY = new Set(["agent.delta", "agent.run_delta", "process.output", ...LIVE_DETAILS]);

/** Where a stream's notifications and its end go: the two Tauri events the client listens to. */
export type EventSink = {
  notification: (event: NotificationEvent) => void;
  ended: (event: SubscriptionEnded) => void;
};

export type EventLog = {
  /** Record an event and send it to every matching subscription. */
  emit: (event: EventKind, scope?: EventScope) => EventEnvelope;
  /** Send an envelope once more as it is: a duplicate, or one out of order. */
  deliver: (envelope: EventEnvelope) => void;
  latest: () => LatestCursor;
  replay: (params: ReplayParams) => ReplayPage;
  subscribe: (params: SubscribeParams) => { subscription: string; initial: EventsSubscribed };
  /** `false` when the subscription had already ended. */
  unsubscribe: (id: string) => boolean;
  /** End every open stream, as a stopped daemon does. Clients reconnect after a delay. */
  endSubscriptions: (reason: string, error?: unknown) => void;
  open: () => number;
};

const filtered = (filter: EventFilter): boolean =>
  Boolean(filter.workspace_id ?? filter.session_id ?? filter.kinds?.length);

function matches(filter: EventFilter, { scope, event }: EventEnvelope): boolean {
  if (filter.workspace_id && filter.workspace_id !== scope.workspace_id) return false;
  if (filter.session_id && filter.session_id !== scope.session_id) return false;
  return (
    !filter.kinds?.length ||
    filter.kinds.some((kind) => event.type === kind || event.type.startsWith(`${kind}.`))
  );
}

/**
 * `sink` is called during `emit` and `subscribe`; the client keeps what arrives early in order.
 * `unlocked` tells whether live details may be sent now.
 */
export function createEventLog(sink: EventSink, unlocked: () => boolean = () => true): EventLog {
  const stored: EventEnvelope[] = [];
  const open = new Map<string, EventFilter>();
  let opened = 0;

  const cursor = () => stored.length;
  const checkCursor = (after: number) => {
    if (after > cursor())
      refuse("invalid_params", `event cursor ${after} is ahead of this log (latest is ${cursor()})`, {
        reason: "cursor_ahead",
        requested: after,
        latest: cursor(),
      });
  };
  const send = (subscription: string, filter: EventFilter, envelopes: readonly EventEnvelope[]) => {
    let durable: number | undefined;
    for (const envelope of envelopes) {
      if (matches(filter, envelope))
        sink.notification({ subscription, method: "events.event", data: envelope });
      if (!LIVE_ONLY.has(envelope.event.type)) durable = envelope.cursor;
    }
    if (filtered(filter) && durable !== undefined)
      sink.notification({ subscription, method: "events.watermark", data: { cursor: durable } });
  };
  const deliver = (envelope: EventEnvelope) => {
    if (LIVE_DETAILS.has(envelope.event.type) && !unlocked()) return;
    for (const [id, filter] of [...open]) send(id, filter, [envelope]);
  };

  return {
    deliver,
    emit(event, scope = {}) {
      const live = LIVE_ONLY.has(event.type);
      const envelope: EventEnvelope = {
        version: 2,
        cursor: live ? cursor() : cursor() + 1,
        scope,
        occurred_at: new Date().toISOString(),
        event,
      };
      if (!live) stored.push(envelope);
      deliver(envelope);
      return envelope;
    },
    latest: () => ({ latest_cursor: cursor(), oldest_cursor: stored.length ? 1 : null }),
    replay({ after = 0, filter = {}, limit = 500 }) {
      checkCursor(after);
      const found = stored.slice(after).filter((envelope) => matches(filter, envelope));
      const events = found.slice(0, limit);
      const has_more = found.length > limit;
      return { events, next_cursor: has_more ? events[events.length - 1].cursor : cursor(), has_more };
    },
    subscribe({ after = 0, filter = {} }) {
      checkCursor(after);
      const subscription = `sub-${++opened}`;
      open.set(subscription, filter);
      send(subscription, filter, stored.slice(after));
      return { subscription, initial: { after, latest_cursor: cursor() } };
    },
    unsubscribe: (id) => open.delete(id),
    endSubscriptions(reason, error) {
      const ids = [...open.keys()];
      open.clear();
      for (const subscription of ids)
        sink.ended({ subscription, reason, ...(error === undefined ? {} : { error }) });
    },
    open: () => open.size,
  };
}
