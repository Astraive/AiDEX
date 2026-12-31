import { createContext, useContext } from "react";

export type FirstRun = {
  /** Open the guide again, from its first missing step. */
  reopen: () => void;
};

export const FirstRunContext = createContext<FirstRun | null>(null);

export function useFirstRun(): FirstRun {
  const firstRun = useContext(FirstRunContext);
  if (!firstRun) throw new Error("useFirstRun must be used inside FirstRunGate");
  return firstRun;
}
