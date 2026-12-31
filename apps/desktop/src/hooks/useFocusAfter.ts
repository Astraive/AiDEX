import { useEffect, type RefObject } from "react";

/**
 * Once `away` ends, moves the focus to `target` if it dropped to the page meanwhile, because the control
 * that had it was disabled or went away with a notice. Focus that is anywhere else stays there.
 */
export function useFocusAfter(away: boolean, target: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    if (!away) return;
    return () => {
      if (document.activeElement === document.body) target.current?.focus();
    };
  }, [away, target]);
}
