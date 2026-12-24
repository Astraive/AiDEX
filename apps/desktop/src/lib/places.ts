// Where a link leads. A thread is the app: what used to be a page about a thread is a tab of the panel
// beside it now, so old names keep working for every link that uses them.
import type { PageId, Route } from "./routes";

/** Names that are no page of their own any more. */
type MovedPageId = "home" | "remote" | "execution" | "review" | "checkpoints";
/** The pages the main region can show. */
export type ShownPageId = Exclude<PageId, MovedPageId>;
export type ShownRoute = Route & { page: ShownPageId };

/** `panel` is the id of the panel tab to open beside the thread. */
export type Place = { route: ShownRoute; panel?: string };

/** The page a link leads to, and the panel tab it asks for. */
export function resolveRoute(route: Route): Place {
  switch (route.page) {
    // The empty thread is the start screen. Remote access has no page until it works (issue #29).
    case "home":
    case "remote":
      return { route: { page: "chat" } };
    case "execution":
      return { route: threadRoute(route.id), panel: "plan" };
    case "review":
    case "checkpoints":
      return { route: threadRoute(route.id), panel: "changes" };
    default:
      return { route: { ...route, page: route.page } };
  }
}

/** Only a new thread needs its mode here: a saved one knows its own. */
const threadRoute = (id: string | undefined): ShownRoute => (id ? { page: "agent", id } : { page: "agent" });

/** What surrounds a page: the thread view has the panel, and settings have their own sidebar. */
export type View = "thread" | "settings" | "page";

const VIEWS: Partial<Record<PageId, View>> = {
  chat: "thread",
  agent: "thread",
  settings: "settings",
  agents: "settings",
  "agent-config": "settings",
  models: "settings",
  model: "settings",
  security: "settings",
};

export const viewOf = (route: Route): View => VIEWS[route.page] ?? "page";
