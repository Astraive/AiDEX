import type { EventsMethods } from "../../methods/events";
import type { Handlers } from "../handlers";
import type { DesktopState } from "./state";

export function eventsHandlers({ events }: DesktopState): Handlers<EventsMethods> {
  return {
    "events.latest": () => events.latest(),
    "events.replay": (params) => events.replay(params),
  };
}
