// The places visited and the panel beside the thread, as pure functions; `NavigationProvider`
// (app/providers/navigation.tsx) holds the state.
import { resolveRoute, viewOf, type ShownRoute } from "./places";
import { screenKeyOf, type Route } from "./routes";

/** The panel beside a thread. It stays as it is while the user moves between threads. */
export type PanelState = {
  open: boolean;
  /** The selected tab; the first one until the user or a link picks another. */
  tab?: string;
  /** Takes the whole main region. */
  expanded: boolean;
  /** Opened by the link that led to this screen, not left open from an earlier one. */
  asked: boolean;
};

export type NavigationState = {
  /** The places visited, the current one last; never empty. */
  stack: readonly ShownRoute[];
  panel: PanelState;
};

export const startAt = (route: Route): NavigationState =>
  go({ stack: [{ page: "chat" }], panel: { open: false, expanded: false, asked: false } }, route, "replace");

export const currentRoute = ({ stack }: NavigationState): ShownRoute => stack[stack.length - 1];

const sameRoute = (a: Route, b: Route) => a.page === b.page && a.id === b.id && a.tab === b.tab;

/**
 * Opens `target`, as a new entry of the history or in place of the current one. A link to the place
 * already shown, or to a panel tab of the thread already shown, adds no entry.
 */
export function go(state: NavigationState, target: Route, how: "push" | "replace"): NavigationState {
  const { route, panel: tab } = resolveRoute(target);
  const from = currentRoute(state);
  const sameScreen = screenKeyOf(from) === screenKeyOf(route);
  const sameThread = sameScreen && viewOf(route) === "thread";
  const stack =
    how === "push" && !sameThread && !sameRoute(from, route)
      ? [...state.stack, route]
      : [...state.stack.slice(0, -1), route];
  if (tab) return { stack, panel: { ...state.panel, open: true, tab, asked: true } };
  // Another screen is what the user asked to see, so the panel no longer covers it.
  return { stack, panel: sameScreen ? state.panel : { ...state.panel, expanded: false, asked: false } };
}

export function goBack(state: NavigationState): NavigationState {
  if (state.stack.length < 2) return state;
  return { stack: state.stack.slice(0, -1), panel: { ...state.panel, expanded: false, asked: false } };
}

/** Back to where the user was before opening the settings. */
export function leaveSettings(state: NavigationState): NavigationState {
  const last = state.stack.findLastIndex((route) => viewOf(route) !== "settings");
  if (last === state.stack.length - 1) return state;
  return { ...state, stack: last < 0 ? [{ page: "chat" }] : state.stack.slice(0, last + 1) };
}

export function changePanel(state: NavigationState, change: Partial<Omit<PanelState, "asked">>): NavigationState {
  const panel = { ...state.panel, ...change };
  // Opened again, it starts beside the thread.
  return { ...state, panel: panel.open ? panel : { ...panel, expanded: false, asked: false } };
}
