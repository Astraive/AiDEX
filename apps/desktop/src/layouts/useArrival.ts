import { useEffect, useRef, type RefObject } from "react";
import { useNavigation } from "../app/providers/navigation";
import { screenKeyOf, startsThread } from "../lib/routes";

/**
 * A new page starts at the top, and its title takes the focus so the change is announced; where a thread
 * starts, the message field does, so the user can type at once. While something lies over the page
 * (`covered`), that waits: `onArrive` hears of every navigation, `sameScreen` when it led to the page
 * already shown, and takes away what is in the way.
 */
export function useArrival(
  contentRef: RefObject<HTMLElement | null>,
  covered: boolean,
  onArrive: (sameScreen: boolean) => void,
) {
  const { route } = useNavigation();
  const screen = screenKeyOf(route);
  const toField = startsThread(route);
  const onArriveRef = useRef(onArrive);
  onArriveRef.current = onArrive;
  const coveredRef = useRef(covered);
  coveredRef.current = covered;
  // Compared against the current route rather than a first-mount flag, which StrictMode's double effect
  // defeats. Every navigation gives a new route object.
  const previous = useRef({ route, screen });
  const pending = useRef(false);

  useEffect(() => {
    if (previous.current.route === route) return;
    const sameScreen = previous.current.screen === screen;
    previous.current = { route, screen };
    if (!sameScreen) contentRef.current?.scrollTo({ top: 0 });
    // Chosen again from what lies over the page, the page shown is where the user goes on. A new thread in
    // the space that is shown starts on this page too.
    if (!sameScreen || coveredRef.current || (toField && route.page === "space")) pending.current = true;
    onArriveRef.current(sameScreen);
  }, [route, screen, toField, contentRef]);

  useEffect(() => {
    if (!pending.current || covered) return;
    pending.current = false;
    const main = contentRef.current;
    const field = toField ? main?.querySelector<HTMLElement>("textarea:not(:disabled)") : null;
    (field ?? main?.querySelector<HTMLElement>("h1[tabindex='-1']"))?.focus();
  }, [route, covered, toField, contentRef]);
}
