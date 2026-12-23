import type { createStickToBottom } from "@ui-sdk/core";

type StickToBottom = ReturnType<typeof createStickToBottom>;

const UP_KEYS = new Set(["ArrowUp", "PageUp", "Home"]);

/**
 * Keeps the end of `view` in sight until the reader goes up, and returns the function that stops it.
 *
 * `stick` alone follows again at every scroll event near the end. One such event may still be on its way from
 * the last time the end moved, and a small step up stays near the end as well; either would take the reader
 * straight back. So a step up holds until the view has left the end, or the reader goes down again.
 */
export function followEnd(stick: StickToBottom, view: HTMLElement): () => void {
  let leaving = false;
  let followed = stick.get().following;

  const beforeScroll = () => {
    followed = stick.get().following;
  };
  const afterScroll = () => {
    const { following, atBottom } = stick.get();
    if (!atBottom) leaving = false;
    else if (leaving && following && !followed) stick.release();
  };
  // `stick` has already decided whether this step stops the following: a key in a text field does not.
  const onWheel = (event: WheelEvent) => {
    if (event.deltaY !== 0) leaving = event.deltaY < 0 && !stick.get().following;
  };
  const onKeyDown = (event: KeyboardEvent) => {
    leaving = UP_KEYS.has(event.key) && !stick.get().following;
  };
  const onPointerDown = () => {
    leaving = false;
  };

  view.addEventListener("scroll", beforeScroll, { passive: true });
  const disconnect = stick.connect(view);
  view.addEventListener("scroll", afterScroll, { passive: true });
  view.addEventListener("wheel", onWheel, { passive: true });
  view.addEventListener("keydown", onKeyDown);
  view.addEventListener("pointerdown", onPointerDown);
  return () => {
    disconnect();
    view.removeEventListener("scroll", beforeScroll);
    view.removeEventListener("scroll", afterScroll);
    view.removeEventListener("wheel", onWheel);
    view.removeEventListener("keydown", onKeyDown);
    view.removeEventListener("pointerdown", onPointerDown);
  };
}
