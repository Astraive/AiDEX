/**
 * What is open over the page, for shortcuts that stand down meanwhile. UI SDK stacks the popups itself
 * (Escape and outside presses go to the top one); the page only asks about them.
 */

/** Marks a layer that has no popup role of its own: a popover around a list, or the floating sidebar. */
export const LAYER_ATTRIBUTE = "data-aidex-layer";

const POPUP = `:is([role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [${LAYER_ATTRIBUTE}])`;
/** UI SDK marks a popup `data-open` until it starts to close, and `data-closed` from then on. */
const POPUPS = `${POPUP}[data-open]`;
export const CLOSING_POPUP = `${POPUP}[data-closed]`;
const MODALS = '[aria-modal="true"][data-open]';

/** Whether a dialog has the screen; shell shortcuts such as Mod+B stand down meanwhile. Needs a DOM. */
export function hasModalLayer(): boolean {
  return document.querySelector(MODALS) !== null;
}

/** The number of open dialogs, popovers, menus and lists, and the floating sidebar. Needs a DOM. */
export function layerCount(): number {
  return document.querySelectorAll(POPUPS).length;
}

/**
 * Whether moving the focus to `element` would take it out of a layer over the page: a dialog, which has the
 * screen as long as it is open, or a menu, list or popover the reader is in. For what takes the focus by
 * itself, without the reader asking for it. Needs a DOM.
 */
export function isBehindLayer(element: Element): boolean {
  const active = document.activeElement;
  return [...document.querySelectorAll(POPUPS)].some(
    (layer) => !layer.contains(element) && (layer.matches(MODALS) || layer.contains(active)),
  );
}

/**
 * Whether `target` is among the notifications. They show over everything and belong to no layer, so
 * pressing one or moving focus to it closes nothing.
 */
export function inNotifications(target: Node): boolean {
  return target instanceof Element && target.closest('[data-slot="toast-region"]') !== null;
}
