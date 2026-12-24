import { useEffect, useRef, type RefObject } from "react";
import { useNavigation } from "../app/providers/navigation";
import { screenKeyOf } from "../lib/routes";

/**
 * A new page starts at the top, and its title takes the focus so the change is announced; in an empty
 * thread the message field does, so the user can type at once. While something lies over the page
 * (`covered`), that waits.
 */
export function useArrival(contentRef: RefObject<HTMLElement | null>, covered: boolean, onArrive: () => void) {
  const { route } = useNavigation();
  const screen = screenKeyOf(route);
  const empty = !route.id && (route.page === "chat" || route.page === "agent");
  const onArriveRef = useRef(onArrive);
  onArriveRef.current = onArrive;
  // Compared against the current screen rather than a first-mount flag, which StrictMode's double effect defeats.
  const previous = useRef(screen);
  const pending = useRef(false);

  useEffect(() => {
    if (previous.current === screen) return;
    previous.current = screen;
    contentRef.current?.scrollTo({ top: 0 });
    pending.current = true;
    onArriveRef.current();
  }, [screen, contentRef]);

  useEffect(() => {
    if (!pending.current || covered) return;
    pending.current = false;
    const main = contentRef.current;
    const field = empty ? main?.querySelector<HTMLElement>("textarea:not(:disabled)") : null;
    (field ?? main?.querySelector<HTMLElement>("h1[tabindex='-1']"))?.focus();
  }, [screen, covered, empty, contentRef]);
}
