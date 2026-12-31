import { useCallback, useEffect, useRef } from "react";
import { focusDropped } from "../../approvals/useDecisionFocus";

/**
 * Where the focus of a thread goes when what had it goes away: to the message field, or to Stop while a run
 * keeps the field off. When neither is there yet, it moves once one of them is, unless something else has the
 * focus by then. Stop hands it on in the same way when the work is over.
 */
export function useThreadFocus() {
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  /** The focus was lost, and nothing could take it. */
  const isOwed = useRef(false);

  const focusComposer = () => {
    const field = textareaRef.current;
    const target = field && !field.disabled ? field : stop.current;
    isOwed.current = !target;
    target?.focus({ preventScroll: true });
  };
  // After every render, which is when one of them comes or is on again.
  useEffect(() => {
    if (isOwed.current && !focusDropped()) isOwed.current = false;
    if (isOwed.current) focusComposer();
  });

  const stopRef = useCallback((button: HTMLButtonElement | null) => {
    if (!button && stop.current !== null && stop.current === document.activeElement) isOwed.current = true;
    stop.current = button;
  }, []);
  return { textareaRef, stopRef, focusComposer };
}
