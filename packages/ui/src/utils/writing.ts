/** Someone who pressed a key this recently is still writing, also while the field is empty. */
const WRITING_MS = 2000;

let lastKeyAt = -Infinity;

const isField = (element: unknown): element is HTMLInputElement | HTMLTextAreaElement =>
  element instanceof HTMLTextAreaElement || element instanceof HTMLInputElement;

/** Whether a key press puts text into a field or takes some out. */
export function writes(event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "isComposing">): boolean {
  if (event.isComposing) return true;
  if (event.ctrlKey || event.metaKey) return false;
  return event.key.length === 1 || event.key === "Backspace" || event.key === "Delete";
}

// A field that was just emptied says nothing about who is at the keyboard, so the key presses are noted
// from the start, before anything asks.
if (typeof document !== "undefined")
  document.addEventListener(
    "keydown",
    (event) => {
      if (isField(event.target) && writes(event)) lastKeyAt = performance.now();
    },
    { capture: true, passive: true },
  );

/** Whether moving the focus would interrupt a text the reader is writing. */
export function isWriting(): boolean {
  const field = document.activeElement;
  if (!isField(field)) return false;
  // A terminal takes its keys in a field that is always empty.
  return field.value !== "" || field.closest(".xterm") !== null || performance.now() - lastKeyAt < WRITING_MS;
}
