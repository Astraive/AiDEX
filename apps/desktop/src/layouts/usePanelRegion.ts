import { useEffect, useMemo, useRef, useState } from "react";
import { layerCount } from "@aidex/ui/primitives";
import { panelDockViewport } from "@aidex/ui/shell";
import { useNavigation } from "../app/providers/navigation";
import { useMediaQuery } from "../hooks/useMediaQuery";

/** Whether the panel docks and shows beside the thread, and where the focus goes as it opens and closes. */
export function usePanelRegion(exists: boolean, sidebarWidth: number) {
  const { panel, setPanel } = useNavigation();
  const docked = useMediaQuery(`(min-width: ${panelDockViewport(sidebarWidth)}px)`);
  // `Appearance` has no place for it yet, so it lasts as long as the window.
  const [width, setWidth] = useState<number>();
  const open = exists && panel.open;
  const ref = useRef<HTMLElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const opener = useRef<Element | null>(null);
  const [returnRef] = useState(() => ({
    /** What had the focus before a key opened the panel, or the button that opens it. */
    get current() {
      const before = opener.current;
      return before instanceof HTMLElement && before.isConnected ? before : toggleRef.current;
    },
  }));

  // A window that gets too narrow would put the panel over a thread the user is in.
  const dockedBefore = useRef(docked);
  useEffect(() => {
    if (dockedBefore.current && !docked) setPanel({ open: false });
    dockedBefore.current = docked;
  }, [docked, setPanel]);

  const focusPending = useRef(false);
  useEffect(() => {
    if (!open || !focusPending.current) return;
    focusPending.current = false;
    ref.current?.querySelector<HTMLElement>("[role='tab'][aria-selected='true']")?.focus();
  }, [open]);

  return useMemo(() => {
    const toggle = () => {
      opener.current = null;
      focusPending.current = !open;
      setPanel({ open: !open });
    };
    return {
      exists,
      docked,
      open,
      expanded: panel.expanded,
      /** It lies over the thread, which cannot be reached meanwhile. */
      covers: open && (!docked || panel.expanded),
      width,
      setWidth,
      ref,
      toggleRef,
      returnRef,
      toggle,
      toggleByKey: () => {
        // As for the sidebar: a popup would lose its place.
        if (layerCount() > (open && !docked ? 1 : 0)) return;
        const before = document.activeElement;
        toggle();
        if (!open) opener.current = before;
      },
      /** Another thread was opened: only a link to what is in the panel still puts it over that. */
      arrived: () => {
        if (open && !docked && !panel.asked) setPanel({ open: false });
      },
    };
  }, [exists, docked, open, panel.expanded, panel.asked, width, returnRef, setPanel]);
}
