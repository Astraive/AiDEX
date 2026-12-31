import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import type { SessionSummary } from "@aidex/client/dto/sessions";

type ThreadDrag = {
  /** The thread that is being dragged out of its row. */
  dragged: SessionSummary | undefined;
  setDragged: (thread: SessionSummary | undefined) => void;
};

const ThreadDragContext = createContext<ThreadDrag>({ dragged: undefined, setDragged: () => {} });

/** Lets the rows of threads and the spaces that take one know of the same drag. */
export function ThreadDragProvider({ children }: { children: ReactNode }) {
  const [dragged, setDragged] = useState<SessionSummary>();
  useEffect(() => {
    if (!dragged) return;
    // A row that is gone by the end of its drag, e.g. because the thread was deleted elsewhere, hears
    // nothing of that end. The pointer only moves on the page while nothing is dragged.
    const over = () => setDragged(undefined);
    window.addEventListener("pointermove", over);
    return () => window.removeEventListener("pointermove", over);
  }, [dragged]);
  const value = useMemo(() => ({ dragged, setDragged }), [dragged]);
  return <ThreadDragContext.Provider value={value}>{children}</ThreadDragContext.Provider>;
}

export const useThreadDrag = (): ThreadDrag => useContext(ThreadDragContext);
