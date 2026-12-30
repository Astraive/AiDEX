import { useCallback, useEffect, useRef } from "react";

/** Set around an `ApprovalRequestCard`, with the request's id as its value. */
export const DECISION_ATTRIBUTE = "data-approval-decision";

/** The safe answer of a request that waits, if its card is shown. */
function denyButton(id: string): HTMLElement | null {
  return document.querySelector<HTMLElement>(`[${DECISION_ATTRIBUTE}="${CSS.escape(id)}"] button[aria-label^="Deny: "]`);
}

/** Whether nothing has focus: what had it left the page. */
const focusDropped = (): boolean => !document.activeElement || document.activeElement === document.body;

/**
 * Keeps keyboard focus after an approval decision. Deciding takes the request's card or its buttons away,
 * which would drop focus to the page. Call `begin(id)` as a decision is sent and `cancel()` if it fails.
 * Once the request is no longer pending, and only if focus was dropped meanwhile, focus moves to Deny of
 * the request that took its place (or the last one left); with none left, `fallback()` places focus.
 */
export function useDecisionFocus(pendingIds: readonly string[], fallback: () => void) {
  const decided = useRef<{ id: string; index: number } | null>(null);
  const pending = useRef(pendingIds);
  pending.current = pendingIds;
  const fallbackRef = useRef(fallback);
  fallbackRef.current = fallback;
  const key = pendingIds.join("\n");

  useEffect(() => {
    const target = decided.current;
    if (!target || pending.current.includes(target.id)) return;
    decided.current = null;
    if (!focusDropped()) return;
    const ids = pending.current;
    const next = ids.length ? denyButton(ids[Math.min(target.index, ids.length - 1)]) : null;
    if (next) next.focus();
    else fallbackRef.current();
  }, [key]);

  const begin = useCallback((id: string) => {
    decided.current = { id, index: Math.max(0, pending.current.indexOf(id)) };
  }, []);
  const cancel = useCallback(() => {
    decided.current = null;
  }, []);
  return { begin, cancel };
}
