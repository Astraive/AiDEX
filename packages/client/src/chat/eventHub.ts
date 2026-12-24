// One daemon subscription for every open chat. The app can hold 16 at a time, so chats share one and
// get the events of their conversation from it.
import type {
  EventEnvelope,
  EventStreamError,
  StreamWatermark,
  SubscribeParams,
} from "../dto/daemon";
import { EPHEMERAL_EVENTS } from "../dto/events";
import { toAidexError } from "../errors";
import type { Subscription } from "../rpc";
import type { ChatDaemon } from "./daemon";

/** What a chat hears about its conversation. */
export type Follower = {
  event: (envelope: EventEnvelope) => void;
  /** The subscription ended. Nothing more comes before the follower attaches again. */
  dropped: (error: Error) => void;
  /** The vault locked, for every conversation. */
  locked: () => void;
};

/** Every type a chat reads starts with one of these. `vault` events belong to no conversation. */
const KINDS = ["agent", "approval", "model", "process", "run", "task", "tool", "vault"];
/** Cursors remembered, to tell an event that comes again from a late one. */
const REMEMBERED = 4096;

/**
 * The error a chat gets when it is cut off from a run: the AI SDK takes a `TypeError` about the
 * network for a lost connection, and keeps the answer open instead of calling it finished.
 */
export const connectionLost = (cause?: unknown): TypeError =>
  Object.assign(new TypeError("network error: the connection to AiDEX Core was lost"), { cause });

export class EventHub {
  readonly #daemon: ChatDaemon;
  readonly #followers = new Map<string, Set<Follower>>();
  #stream?: Promise<Subscription>;
  /** Counts subscriptions: one that ended or was given up has no say in what follows it. */
  #opened = 0;
  /** Where the next subscription goes on after this one dropped. */
  #resumeAfter?: number;
  readonly #seen = new Set<number>();

  constructor(daemon: ChatDaemon) {
    this.#daemon = daemon;
  }

  /**
   * Follow one conversation. Once this resolves, every event from then on arrives; those missed
   * since the subscription dropped come first. Resolves to what stops following.
   */
  async attach(sessionId: string, follower: Follower): Promise<() => void> {
    const followers = this.#followers.get(sessionId) ?? new Set();
    this.#followers.set(sessionId, followers.add(follower));
    const release = () => this.#release(sessionId, follower);
    try {
      await (this.#stream ??= this.#open(this.#opened));
    } catch (error) {
      release();
      throw error;
    }
    return release;
  }

  #release(sessionId: string, follower: Follower): void {
    const followers = this.#followers.get(sessionId);
    if (!followers?.delete(follower) || followers.size) return;
    this.#followers.delete(sessionId);
    const stream = this.#stream;
    // After a drop there is nothing to close, and whoever comes back goes on from there.
    if (this.#followers.size || !stream) return;
    this.#forgetStream();
    this.#resumeAfter = undefined;
    void stream.then(({ unsubscribe }) => unsubscribe()).catch(() => undefined);
  }

  #forgetStream(): void {
    this.#stream = undefined;
    this.#opened += 1;
  }

  /** `stream` is this subscription's number, for `#opened`. */
  async #open(stream: number): Promise<Subscription> {
    const resumed = this.#resumeAfter;
    try {
      return await this.#subscribe(stream, resumed ?? (await this.#latest()));
    } catch (error) {
      const { reason } = (toAidexError(error).data ?? {}) as { reason?: string };
      const isGone = reason === "cursor_expired" || reason === "cursor_ahead";
      if (resumed !== undefined && isGone) {
        this.#resumeAfter = undefined;
        return this.#open(stream);
      }
      if (stream === this.#opened) this.#forgetStream();
      throw error;
    }
  }

  async #latest(): Promise<number> {
    this.#seen.clear();
    return (await this.#daemon.call("events.latest")).latest_cursor;
  }

  #subscribe(stream: number, after: number): Promise<Subscription> {
    const isCurrent = () => stream === this.#opened;
    const drop = (error: Error) => {
      if (!isCurrent()) return;
      this.#forgetStream();
      for (const follower of this.#all()) follower.dropped(error);
    };
    if (isCurrent()) this.#resumeAfter = after;
    const params: SubscribeParams = { after, filter: { kinds: KINDS } };
    return this.#daemon.subscribe("events.subscribe", params, {
      onData: (data, method) => {
        if (!isCurrent()) return;
        if (method === "events.event") this.#deliver(data as EventEnvelope);
        if (method === "events.watermark")
          this.#resumeAfter = Math.max(
            this.#resumeAfter ?? 0,
            (data as StreamWatermark).cursor,
          );
        if (method === "events.error") {
          const error = data as EventStreamError;
          if (error.reason === "cursor_expired") this.#resumeAfter = undefined;
          drop(connectionLost(error));
        }
      },
      onEnd: (ended) => drop(connectionLost(ended)),
    });
  }

  #all(): Follower[] {
    return [...this.#followers.values()].flatMap((followers) => [...followers]);
  }

  #deliver(envelope: EventEnvelope): void {
    const { cursor, event, scope } = envelope;
    // A live event has the cursor of the last stored one, so only stored ones can be told apart.
    if (!EPHEMERAL_EVENTS.has(event.type)) {
      if (this.#seen.has(cursor)) return;
      this.#seen.add(cursor);
      if (this.#seen.size > REMEMBERED) this.#seen.delete(this.#seen.values().next().value ?? 0);
    }
    if (event.type === "vault.locked") for (const follower of this.#all()) follower.locked();
    for (const follower of [...(this.#followers.get(scope.session_id ?? "") ?? [])])
      follower.event(envelope);
  }
}
