import { useEffect, useState } from "react";
import { createStore, type Store } from "../../lib/store";

/** What AiDEX Core was still busy with when its page was left. */
const underWay = new Map<string, unknown>();

/**
 * What the user is in the middle of on a page. The page keeps it, so that neither a look at another tab nor a
 * read that fails loses it, and nothing is sent twice. It goes with the page, unless it is being sent or saved
 * at that moment: that may fail, and then it is there again when the user comes back.
 */
export function useWork<Work extends { busy: boolean }>(key: string, nothing: Work): Store<Work> {
  const [store] = useState(() => (underWay.get(key) as Store<Work> | undefined) ?? createStore(nothing));
  useEffect(() => {
    underWay.delete(key);
    return () => {
      if (store.get().busy) underWay.set(key, store);
    };
  }, [key, store]);
  return store;
}
