import { useCallback, useEffect, useRef, useState } from "react";
import { toAidexError, type AidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { oneAtATime, readMatches, type MessageMatch } from "./messageSearch";

/** Shorter text is in almost every conversation. */
const MIN_CHARS = 2;
/** The longest text `conversation.search` takes. */
const MAX_CHARS = 256;
/** Waits for a pause in typing. */
const PAUSE_MS = 300;
const WANTED = 8;

type State = { matches: readonly MessageMatch[]; searching: boolean; error: AidexError | null };

const nothing: State = { matches: [], searching: false, error: null };

/** The conversations whose messages hold `needle`; nothing while it is empty or too short. */
export function useMessageSearch(needle: string): State & { stop: () => void } {
  const [state, setState] = useState<State>(nothing);
  const queue = useRef(oneAtATime());
  const generation = useRef(0);

  useEffect(() => {
    const mine = ++generation.current;
    const isCurrent = () => generation.current === mine;
    const length = [...needle].length;
    if (length < MIN_CHARS || length > MAX_CHARS) {
      setState(nothing);
      return;
    }
    setState({ ...nothing, searching: true });
    const timer = setTimeout(() => {
      void queue
        .current(() =>
          readMatches({
            read: (cursor) => call("conversation.search", { query: needle, cursor, limit: WANTED }),
            wanted: WANTED,
            isCurrent,
            onProgress: (progress) => setState({ ...progress, error: null }),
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
  }, [needle]);

  const stop = useCallback(() => {
    generation.current += 1;
    setState((found) => ({ ...found, searching: false }));
  }, []);

  return { ...state, stop };
}
