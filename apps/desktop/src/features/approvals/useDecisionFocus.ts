import { useCallback, useEffect, useRef } from "react";
import { ignoreHeldKey } from "@aidex/ui/primitives";

/** Set around the card of something that waits for an answer, with its id as the value. */
export const DECISION_ATTRIBUTE = "data-approval-decision";

/** Where an answer starts, while the card of `id` can take one: Deny of a request, or the field of a question. */
function firstAnswer(id: string): HTMLElement | null {
  const card = `[${DECISION_ATTRIBUTE}="${CSS.escape(id)}"]`;
  return document.querySelector<HTMLElement>(`${card} button[aria-label^="Deny: "], ${card} input`);
}

/** Whether nothing has focus: what had it left the page, or was turned off. */
export const focusDropped = (): boolean => !document.activeElement || document.activeElement === document.body;

/**
 * Keeps keyboard focus after a decision. Deciding takes the request's card or its buttons away, which would
 * drop focus to the page. Call `begin(id)` as a decision is sent. Once the request does not wait any more and
 * its card is gone, which can be a moment later, and only if focus was dropped with it, focus moves to the
 * answer of the request that took its place (or the last one left); with none left, `fallback()` places focus.
 */
export function useDecisionFocus(pendingIds: readonly string[], fallback: () => void): { begin: (id: string) => void } {
  const decided = useRef<{ id: string; index: number }>(undefined);
  const pending = useRef(pendingIds);
  pending.current = pendingIds;

  // After every render: the list of what waits and the cards can change one after the other.
  useEffect(() => {
    const target = decided.current;
    if (!target || pendingIds.includes(target.id) || firstAnswer(target.id)) return;
    decided.current = undefined;
    if (!focusDropped()) return;
    // The key that decided can still be held down.
    ignoreHeldKey();
    const next = pendingIds.length ? firstAnswer(pendingIds[Math.min(target.index, pendingIds.length - 1)]) : null;
    if (next) next.focus();
    else fallback();
  });

  const begin = useCallback((id: string) => {
    decided.current = { id, index: Math.max(0, pending.current.indexOf(id)) };
  }, []);
  return { begin };
}
