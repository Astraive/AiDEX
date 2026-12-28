import { useCallback, useEffect, useRef, useState } from "react";
import { toAidexError, type AidexError } from "@aidex/client/errors";

export type Query<T> = {
  /** The last answer to this very question; `null` before the first one and after an error. */
  data: T | null;
  error: AidexError | null;
  loading: boolean;
  reload: () => void;
};

type Answer<T> = { key: string; data: T | null; error: AidexError | null };

/**
 * Asks once per `key` and on `reload`. An answer is never shown for another key, and a failed reload
 * takes the old answer away, so nothing goes on with what is not true any more. `null` asks nothing.
 */
export function useQuery<T>(key: string | null, ask: () => Promise<T>): Query<T> {
  const [answer, setAnswer] = useState<Answer<T> | null>(null);
  const [loading, setLoading] = useState(key !== null);
  const [round, setRound] = useState(0);
  const latestAsk = useRef(ask);
  latestAsk.current = ask;

  useEffect(() => {
    if (key === null) {
      setLoading(false);
      return;
    }
    let current = true;
    setLoading(true);
    const settle = (next: Answer<T>) => {
      if (!current) return;
      setAnswer(next);
      setLoading(false);
    };
    latestAsk.current().then(
      (data) => settle({ key, data, error: null }),
      (caught: unknown) => settle({ key, data: null, error: toAidexError(caught) }),
    );
    return () => {
      current = false;
    };
  }, [key, round]);

  const reload = useCallback(() => setRound((value) => value + 1), []);
  const own = answer?.key === key ? answer : null;
  // Before the effect of a new key runs, its answer is already missing.
  return {
    data: own?.data ?? null,
    error: own?.error ?? null,
    loading: key !== null && (loading || own === null),
    reload,
  };
}
