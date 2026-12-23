/** Where focus goes as a popup closes, for every popup on UI SDK. Needs a DOM. */

/** The page itself, or the dialog the control is in: it can hold focus while no control should have it. */
const HOLDERS = '[role="dialog"][tabindex], [role="alertdialog"][tabindex]';

/** The control a popup belongs to that was opened from `element`: for one in a menu, the menu's button. */
export function openerOf(element: Element | null): HTMLElement | null {
  let opener = element;
  for (let menu = opener?.closest('[role="menu"]'); menu; menu = opener?.closest('[role="menu"]')) {
    opener = document.getElementById(menu.getAttribute("aria-labelledby") ?? "");
  }
  return opener instanceof HTMLElement && opener !== document.body ? opener : null;
}

/**
 * Enter or Space still held from the press that closed a popup does nothing to what has focus next. With
 * no key held, the next key ends this at once.
 */
function ignoreHeldKey() {
  const onKey = (event: KeyboardEvent) => {
    const presses = event.key === "Enter" || event.key === " ";
    if (event.type === "keydown" && event.repeat) {
      if (!presses) return;
      event.preventDefault();
      event.stopPropagation();
    } else if (event.type === "keydown" || presses) {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keyup", onKey, true);
    }
  };
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("keyup", onKey, true);
}

/** Focuses `control` once it is on again, unless focus has left `holder` by then. */
function focusOnceEnabled(control: HTMLElement, holder: HTMLElement) {
  const observer = new MutationObserver(() => {
    const waiting = control.isConnected && document.activeElement === holder;
    if (waiting && control.matches(":disabled")) return;
    observer.disconnect();
    if (waiting) control.focus({ preventScroll: true });
  });
  observer.observe(document, { subtree: true, attributeFilter: ["disabled"] });
}

/**
 * For `finalFocus`, as a function: gives focus back to `control`. While that is off, e.g. because the
 * choice made in the popup is being saved, UI SDK would pick the nearest control that is on, which may be
 * a link nobody chose. Here the page, or the dialog around `control`, holds focus until `control` is on
 * again. A control that has left the page is left to UI SDK, which finds the one that took its place.
 */
export function returnFocusTo(control: HTMLElement | null | undefined): HTMLElement | null | undefined {
  ignoreHeldKey();
  if (!control?.isConnected || !control.matches(":disabled")) return control;
  const holder = control.closest<HTMLElement>(HOLDERS) ?? document.body;
  if (holder === document.body && document.activeElement instanceof HTMLElement) document.activeElement.blur();
  focusOnceEnabled(control, holder);
  return holder;
}
