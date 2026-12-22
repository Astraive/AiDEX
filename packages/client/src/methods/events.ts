import type { LatestCursor, ReplayPage, ReplayParams } from "../dto/daemon";

/** The durable event log; the live stream `events.subscribe` goes through `subscribe`. */
export type EventsMethods = {
  "events.replay": { params: ReplayParams; result: ReplayPage };
  "events.latest": { params: undefined; result: LatestCursor };
};
