import { createContext, useContext, type RefObject } from "react";
import type { Route } from "../lib/routes";

/** Shell actions that pages and commands use without knowing the layout. */
export type Shell = {
  navigate: (route: Route) => void;
  /** Opens an empty thread, in the project with that id if one is given. */
  startNewSession: (projectId?: string) => void;
  /** "New thread" in the sidebar, which is always there to take the focus when a row of it is gone. */
  newThreadRef: RefObject<HTMLButtonElement | null>;
};

export const ShellContext = createContext<Shell | null>(null);

export function useShell(): Shell {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("useShell must be used inside MainLayout");
  return shell;
}
