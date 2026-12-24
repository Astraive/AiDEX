import { useEffect, useRef, useState } from "react";
import { layerCount } from "@aidex/ui/primitives";
import { SIDEBAR_DEFAULT_WIDTH, sidebarDockViewport } from "@aidex/ui/shell";
import { useMediaQuery } from "../hooks/useMediaQuery";

/**
 * Whether the sidebar docks and shows. It docks while the window leaves the page at least 640px beside
 * it; a narrower window shows it over the page instead, unless `autoCollapse` is off.
 */
export function useSidebarRegion(savedWidth: number | null, autoCollapse: boolean) {
  const width = savedWidth ?? SIDEBAR_DEFAULT_WIDTH;
  const wideEnough = useMediaQuery(`(min-width: ${sidebarDockViewport(width)}px)`);
  const docked = !autoCollapse || wideEnough;
  // What the user chose since the layout last changed; null follows the layout (open when docked).
  const [chosen, setChosen] = useState<boolean | null>(null);
  const [dockedBefore, setDockedBefore] = useState(docked);
  if (dockedBefore !== docked) {
    setDockedBefore(docked);
    setChosen(null);
  }
  const open = chosen ?? docked;
  const covers = open && !docked;

  const hideRef = useRef<HTMLButtonElement>(null);
  const showRef = useRef<HTMLButtonElement>(null);
  const toggled = useRef(false);
  const setOpen = (next: boolean) => {
    toggled.current = true;
    setChosen(next);
  };
  // The button that shows a docked sidebar is gone once it did, so its focus goes to the one that
  // hides it. (`ShellFrame` gives it back when the sidebar closes.)
  useEffect(() => {
    if (!toggled.current) return;
    toggled.current = false;
    const active = document.activeElement;
    if (open && docked && (!active || active === document.body)) hideRef.current?.focus();
  }, [open, docked]);

  return {
    width,
    docked,
    open,
    /** It lies over the page, which cannot be reached meanwhile. */
    covers,
    setOpen,
    hideRef,
    showRef,
    /** Waits while a popup is open, which would stay where its trigger was as the page moves. */
    toggleByKey: () => {
      if (layerCount() > (covers ? 1 : 0)) return;
      setOpen(!open);
    },
    /** Another page was opened: it is no longer behind the sidebar. */
    arrived: () => {
      if (!docked) setChosen(null);
    },
  };
}
