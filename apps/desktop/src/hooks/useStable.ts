import { useRef, useState } from "react";

type Handlers = Record<string, (...args: never[]) => unknown>;

/**
 * Functions that stay the same for as long as the component lives, and always run the ones of its latest
 * render. For what is handed to rows that must not be drawn again. Call them from events, not while rendering.
 */
export function useStable<T extends Handlers>(handlers: T): T {
  const latest = useRef(handlers);
  latest.current = handlers;
  const [stable] = useState(
    () =>
      Object.fromEntries(
        Object.keys(handlers).map((name) => [name, (...args: never[]) => latest.current[name](...args)]),
      ) as T,
  );
  return stable;
}
