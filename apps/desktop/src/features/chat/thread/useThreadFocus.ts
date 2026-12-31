import { useCallback, useEffect, useRef, type RefObject } from "react";
import { focusDropped } from "../../approvals/useDecisionFocus";

/**
 * Where the focus of a thread goes when what had it goes away: to the message field, or to the status line
 * while a run keeps the field off. It never goes to Stop, which one more press of the same key would answer.
 * When neither is there yet, it moves once one of them is, unless something else has the focus by then. The
 * line and Stop hand it on in the same way when they go away.
 */
export function useThreadFocus() {
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const line = useRef<HTMLDivElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  /** The focus was lost, and nothing could take it. */
  const isOwed = useRef(false);

  const focusComposer = () => {
    const field = textareaRef.current;
    const target = field && !field.disabled ? field : line.current;
    isOwed.current = !target;
    target?.focus({ preventScroll: true });
  };
  // After every render, which is when one of them comes or is on again.
  useEffect(() => {
    if (isOwed.current && !focusDropped()) isOwed.current = false;
    if (isOwed.current) focusComposer();
  });

  /** Keeps `place` up to date. React calls it before the element leaves the page, so the focus is still there. */
  const follow =
    <E extends HTMLElement>(place: RefObject<E | null>) =>
    (element: E | null) => {
      if (!element && place.current?.contains(document.activeElement)) isOwed.current = true;
      place.current = element;
    };
  const statusRef = useCallback(follow(line), []);
  const stopRef = useCallback(follow(stop), []);
  return { textareaRef, statusRef, stopRef, focusComposer };
}
