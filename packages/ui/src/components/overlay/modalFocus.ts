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
 * Dialogs render at the end of the page, so their fields never belong to a form around the button that
 * opens them. Null while prerendering, when no dialog is open.
 */
export const modalContainer = () => (typeof document === "undefined" ? null : document.body);
