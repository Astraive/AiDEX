import { useRef } from "react";
import { openerOf, useReturnFocus } from "../../primitives/returnFocus";
import { tabbablesIn } from "../../primitives/tabbable";

/** The parts of a dialog where focus may start, in the order they are tried. */
export type ModalParts = {
  content: HTMLElement | null;
  body: HTMLElement | null;
  viewport: HTMLElement | null;
  footer: HTMLElement | null;
  close: HTMLElement | null;
};

/**
 * Where focus starts in a dialog: what the caller chose, else what the content focused itself (e.g. a
 * field with `autoFocus`), else the body before the footer before Close. A body of text alone that
 * scrolls takes focus itself: from Close or the footer, the arrow and Page keys would scroll nothing.
 */
export function initialModalFocus(
  { content, body, viewport, footer, close }: ModalParts,
  chosen: HTMLElement | null | undefined,
): HTMLElement | null {
  if (chosen) return chosen;
  const active = document.activeElement;
  if (active instanceof HTMLElement && active !== content && active !== close && content?.contains(active)) return active;
  const marked = body?.querySelector<HTMLElement>("[data-autofocus]") ?? (body ? tabbablesIn(body)[0] : undefined);
  if (marked) return marked;
  if (viewport && viewport.scrollHeight > viewport.clientHeight + 1) return viewport;
  return (footer ? tabbablesIn(footer)[0] : undefined) ?? close ?? content;
}

/**
 * What the content of every dialog gets. It renders at the end of the page, so its fields never belong to
 * a form around the button that opens it (null while prerendering, when no dialog is open). It is inert
 * from the moment it closes, so when a dialog and the one opened from it close together, focus goes past
 * the closing one to the button that opened it, not into it. Focus returns to what `returnFocus` names,
 * else to what had it as the dialog opened, unless the page has moved it elsewhere.
 */
export function useModalProps(open: boolean, returnFocus?: () => HTMLElement | null | undefined) {
  const contentRef = useRef<HTMLDivElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);
  const wasOpenRef = useRef(false);
  const page = typeof document === "undefined" ? null : document;
  // Read as the dialog renders: once it is in the page, a field in it may have taken focus.
  if (open && !wasOpenRef.current) openerRef.current = page && openerOf(page.activeElement);
  wasOpenRef.current = open;
  const finalFocus = useReturnFocus(open, contentRef, () => returnFocus?.() ?? openerRef.current);
  return {
    ref: contentRef,
    container: page && page.body,
    inert: !open,
    finalFocus,
  };
}
