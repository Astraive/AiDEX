import { useCallback, useEffect, useRef, useState } from "react";
import { toAidexError, type AidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useVaultLocks } from "../../hooks/useVaultLocks";
import { oneAtATime, readMatches, type Progress } from "./messageSearch";

/** Shorter text is in almost every conversation. */
const MIN_CHARS = 2;
/** The longest text `conversation.search` takes. */
const MAX_CHARS = 256;
/** Waits for a pause in typing. */
const PAUSE_MS = 300;
const WANTED = 8;

/** `stopped`: the user ended the search before every thread was read. */
type State = Progress & { stopped: boolean; error: AidexError | null };

const nothing: State = { matches: [], searching: false, locked: false, stopped: false, error: null };

/**
 * The conversations whose messages hold `needle`; nothing while it is empty or too short. Snippets
 * are decrypted text: from the render that sees a vault lock (`useVaultLocks`), what was found before
 * it is gone, and the drive is asked again.
 */
export function useMessageSearch(needle: string): State & { stop: () => void } {
  const locks = useVaultLocks();
  const [state, setState] = useState<State & { locks: number }>({ ...nothing, locks });
  const queue = useRef(oneAtATime());
  const generation = useRef(0);

  useEffect(() => {
    const mine = ++generation.current;
    const isCurrent = () => generation.current === mine;
    const show = (next: Partial<State>) => setState({ ...nothing, ...next, locks });
    const length = [...needle].length;
    if (length < MIN_CHARS || length > MAX_CHARS) {
      show({});
      return;
    }
    show({ searching: true });
    const timer = setTimeout(() => {
      void queue
        .current(() =>
          readMatches({
            read: (cursor) => call("conversation.search", { query: needle, cursor, limit: WANTED }),
            wanted: WANTED,
            isCurrent,
            onProgress: show,
          }),
        )
        .catch((error: unknown) => {
          if (isCurrent()) setState((found) => ({ ...found, searching: false, error: toAidexError(error) }));
        });
    }, PAUSE_MS);
    return () => {
      clearTimeout(timer);
      generation.current += 1;
    };
  }, [needle, locks]);

  const stop = useCallback(() => {
    generation.current += 1;
    setState((found) => ({ ...found, searching: false, stopped: true }));
  }, []);

  return { ...(state.locks === locks ? state : nothing), stop };
}
