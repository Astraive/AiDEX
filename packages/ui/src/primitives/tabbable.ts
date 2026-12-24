/** What Tab reaches, for the few places that move focus themselves. Needs a DOM. */

const TABBABLE =
  'a[href], area[href], button, input, select, textarea, summary, iframe, [contenteditable]:not([contenteditable="false"]), [tabindex]';

/** Whether Tab can reach `element`: enabled, not inert, rendered and visible. */
function isTabbable(element: HTMLElement): boolean {
  if (element.tabIndex < 0 || element.hasAttribute("disabled") || element.closest("[inert]")) return false;
  if (element.getClientRects().length === 0) return false;
  return getComputedStyle(element).visibility !== "hidden";
}

/** The elements Tab reaches inside `root`, in document order. */
export function tabbablesIn(root: ParentNode): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(TABBABLE)).filter(isTabbable);
}

/**
 * The element Tab reaches after `anchor` in document order, skipping anything inside `exclude` (the
 * popup being left). Inside a dialog it stays within the dialog. Used so Tab out of a popup behaves as
 * if the popup sat right after its anchor.
 */
export function tabbableAfter(anchor: HTMLElement, exclude: HTMLElement): HTMLElement | null {
  const scope: ParentNode = anchor.closest('[role="dialog"], [role="alertdialog"]') ?? document;
  return (
    tabbablesIn(scope).find(
      (element) =>
        !exclude.contains(element) &&
        !anchor.contains(element) &&
        Boolean(anchor.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING),
    ) ?? null
  );
}
