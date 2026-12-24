import { createContext, useContext, useMemo, useState, type ReactNode } from "react";
import {
  changePanel,
  currentRoute,
  go,
  goBack,
  leaveSettings,
  startAt,
  type NavigationState,
  type PanelState,
} from "../../lib/navigationState";
import type { ShownRoute } from "../../lib/places";
import type { Route } from "../../lib/routes";

type Navigation = {
  route: ShownRoute;
  /** Opens a route and records the current one for `back`. An old name opens what replaced it. */
  navigate: (route: Route) => void;
  /** Replaces the current route without a history entry, e.g. when switching tabs. */
  replace: (route: Route) => void;
  back: () => void;
  canGoBack: boolean;
  /** Back to what was shown before the settings opened. */
  leaveSettings: () => void;
  /** The panel beside the thread. */
  panel: PanelState;
  setPanel: (change: Partial<Omit<PanelState, "asked">>) => void;
};

const NavigationContext = createContext<Navigation | null>(null);

export function NavigationProvider({ initialRoute, children }: { initialRoute: Route; children: ReactNode }) {
  const [state, setState] = useState<NavigationState>(() => startAt(initialRoute));
  const [actions] = useState(() => ({
    navigate: (route: Route) => setState((current) => go(current, route, "push")),
    replace: (route: Route) => setState((current) => go(current, route, "replace")),
    back: () => setState(goBack),
    leaveSettings: () => setState(leaveSettings),
    setPanel: (change: Partial<Omit<PanelState, "asked">>) => setState((current) => changePanel(current, change)),
  }));
  const value = useMemo<Navigation>(
    () => ({ ...actions, route: currentRoute(state), canGoBack: state.stack.length > 1, panel: state.panel }),
    [actions, state],
  );
  return <NavigationContext.Provider value={value}>{children}</NavigationContext.Provider>;
}

export function useNavigation(): Navigation {
  const navigation = useContext(NavigationContext);
  if (!navigation) throw new Error("useNavigation must be used inside NavigationProvider");
  return navigation;
}
