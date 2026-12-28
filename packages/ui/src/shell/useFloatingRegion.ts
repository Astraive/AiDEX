import { bindLayer } from "@ui-sdk/core";
import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { tabbablesIn } from "../primitives/tabbable";

/**
 * A sidebar or panel floating over the main region. It is a layer among the popups: Escape reaches it
 * once nothing opened inside it is left, and only if nothing in it handled the key (a field clearing
 * itself, for example). It takes focus as it opens; presses outside go to the frame's scrim.
 */
export function useFloatingRegion(ref: RefObject<HTMLElement | null>, floating: boolean, onClose: () => void) {
  const onCloseRef = useRef(onClose);
  useLayoutEffect(() => {
    onCloseRef.current = onClose;
  });
  useLayoutEffect(() => {
    const region = ref.current;
    if (!floating || !region) return;
    return bindLayer(region, {
      onDismiss: (reason) => {
        if (reason === "escape-key") onCloseRef.current();
      },
    });
  }, [ref, floating]);
  useEffect(() => {
    const region = ref.current;
    if (!floating || !region || region.contains(document.activeElement)) return;
    tabbablesIn(region)[0]?.focus({ preventScroll: true });
  }, [ref, floating]);
}

/** Focus inside a region that closes, or dropped to the page by it, goes back to the control that opens it. */
export function useReturnFocus(
  ref: RefObject<HTMLElement | null>,
  open: boolean,
  toggleRef: RefObject<HTMLElement | null> | undefined,
) {
  const wasOpen = useRef(open);
  useEffect(() => {
    const was = wasOpen.current;
    wasOpen.current = open;
    if (!was || open) return;
    const active = document.activeElement;
    if (active && active !== document.body && !ref.current?.contains(active)) return;
    toggleRef?.current?.focus({ preventScroll: true });
  }, [ref, open, toggleRef]);
}
