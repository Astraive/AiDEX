import { useCallback, useEffect, useRef } from "react";
import { ignoreHeldKey } from "@aidex/ui/primitives";

/** Set around the card of something that waits for an answer, with its id as the value. */
export const DECISION_ATTRIBUTE = "data-approval-decision";

/** Where an answer starts, while the card of `id` can take one: Deny of a request, or the field of a question. */
function firstAnswer(id: string): HTMLElement | null {
  const card = `[${DECISION_ATTRIBUTE}="${CSS.escape(id)}"]`;
  return document.querySelector<HTMLElement>(`${card} button[aria-label^="Deny: "], ${card} input`);
}

/** The request whose card `element` is in. */
const cardOf = (element: Element | null): string | undefined =>
  element?.closest(`[${DECISION_ATTRIBUTE}]`)?.getAttribute(DECISION_ATTRIBUTE) ?? undefined;

/** Whether nothing has focus: what had it left the page, or was turned off. */
export const focusDropped = (): boolean => !document.activeElement || document.activeElement === document.body;

/** A request, and which one of those that wait it was. */
type Place = { id: string; index: number };

/**
 * Keeps keyboard focus when a request stops waiting. That takes its card or its buttons away, which would
 * drop focus to the page. It counts for the request decided here (call `begin(id)` as the decision is sent) and
 * for one that had the focus when it was answered elsewhere or ended. Once the request does not wait any more
 * and its card is gone, which can be a moment later, and only if focus was dropped with it, focus moves to the
 * answer of the request that took its place (or the last one left); with none left, `fallback()` places focus.
 */
export function useDecisionFocus(pendingIds: readonly string[], fallback: () => void): { begin: (id: string) => void } {
  const decided = useRef<Place>(undefined);
  /** The request whose card has the focus, or had it when it went away. */
  const focused = useRef<Place>(undefined);
  const pending = useRef(pendingIds);
  pending.current = pendingIds;
  const placeOf = (id: string): Place => ({ id, index: Math.max(0, pending.current.indexOf(id)) });

  useEffect(() => {
    const enter = () => {
      const id = cardOf(document.activeElement);
      focused.current = id === undefined ? undefined : placeOf(id);
    };
    // A press beside everything also leaves the card, which is then still there.
    const leave = ({ target }: FocusEvent) =>
      window.setTimeout(() => {
        if (focusDropped() && (target as Element).isConnected) focused.current = undefined;
      });
    enter();
    document.addEventListener("focusin", enter);
    document.addEventListener("focusout", leave);
    return () => {
      document.removeEventListener("focusin", enter);
      document.removeEventListener("focusout", leave);
    };
  }, []);

  // After every render: the list of what waits and the cards can change one after the other.
  useEffect(() => {
    const target = decided.current ?? focused.current;
    if (!target || pendingIds.includes(target.id) || firstAnswer(target.id)) return;
    decided.current = undefined;
    focused.current = undefined;
    if (!focusDropped()) return;
    // The key that decided can still be held down.
    ignoreHeldKey();
    const next = pendingIds.length ? firstAnswer(pendingIds[Math.min(target.index, pendingIds.length - 1)]) : null;
    if (next) next.focus();
    else fallback();
  });

  const begin = useCallback((id: string) => {
    decided.current = placeOf(id);
  }, []);
  return { begin };
}
