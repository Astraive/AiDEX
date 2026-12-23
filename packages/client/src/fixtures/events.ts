import type { EventStreamNotification, EventsSubscribed } from "../dto/daemon";

/** A filtered `events.subscribe` (`{after: 0, filter: {kinds: ["session"]}}`). */
export const eventsSubscribed = { after: 0, latest_cursor: 4 } satisfies EventsSubscribed;
export const eventsWatermark = {
  method: "events.watermark",
  data: { cursor: 4 },
} satisfies EventStreamNotification;
