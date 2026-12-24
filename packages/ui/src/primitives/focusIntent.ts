/**
 * Whether focus moved because the user moved it. A tooltip shows on focus only then: were it to open
 * when a script places focus, it would take the next Escape, meant for the surface around it.
 */

/**
 * Keys that move focus themselves: Tab, and the arrow, Home/End and Page keys that composite widgets
 * (menus, toolbars, lists) move focus with, plus F6 between regions.
 */
const NAVIGATION_KEYS = new Set([
  "Tab",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "F6",
]);
/** How long after such a key a focus move still counts as caused by it (a widget may move it a frame later). */
export const NAVIGATION_FOCUS_WINDOW_MS = 500;

/** Whether `key` (a `KeyboardEvent.key`) moves focus by itself. */
export function isNavigationKey(key: string): boolean {
  return NAVIGATION_KEYS.has(key);
}

/** The last key pressed and when (`performance.now()`), cleared by a pointer press. */
let lastKey: { key: string; at: number } | null = null;
let tracking = false;

/** Starts recording the last key pressed (once per page), for `focusFollowsNavigationKey`. Needs a DOM. */
export function trackNavigationKeys(): void {
  if (tracking || typeof document === "undefined") return;
  tracking = true;
  document.addEventListener("keydown", (event) => noteKeyPress(event.key, performance.now()), true);
  document.addEventListener("pointerdown", () => noteKeyPress(null), true);
}

/** Records a key press by hand; tests use it in place of `trackNavigationKeys`. */
export function noteKeyPress(key: string | null, at = 0): void {
  lastKey = key === null ? null : { key, at };
}

/**
 * Whether focus moving at time `now` follows the user's own navigation (Tab, an arrow key…) rather
 * than a script placing it, such as after a shortcut or when focus goes back to an opener. Needs
 * `trackNavigationKeys` (or `noteKeyPress`).
 */
export function focusFollowsNavigationKey(now: number): boolean {
  return lastKey !== null && isNavigationKey(lastKey.key) && now - lastKey.at <= NAVIGATION_FOCUS_WINDOW_MS;
}
