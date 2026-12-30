import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Approval } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { checkDecision } from "./approvalDecision";
import { useDecisionFocus } from "./useDecisionFocus";

type Options = {
  /** The requests that wait, in the order they are shown. */
  pendingIds: readonly string[];
  /** Sends an answer. `shown`: the request as it was on the screen. */
  respond: (shown: Approval, approved: boolean) => Promise<unknown>;
  /** Places the focus once nothing waits any more. */
  onNoneLeft: () => void;
  /** An answer was not accepted, and its request, which would say so, does not wait any more. */
  onLost: (message: string) => void;
};

/** An answer that is on its way, or why it was not accepted. */
type Answer = { error?: string };

/**
 * Answers requests one by one. Nothing is decided here: a request stays as it is, with its buttons off,
 * until it is known that it does not wait any more, or that the answer was refused.
 */
export function useDecisions({ pendingIds, respond, onNoneLeft, onLost }: Options) {
  const [answers, setAnswers] = useState<ReadonlyMap<string, Answer>>(new Map());
  const focus = useDecisionFocus(pendingIds, onNoneLeft);
  const latest = useRef({ respond, onLost });
  latest.current = { respond, onLost };

  const set = useCallback((id: string, answer: Answer) => {
    setAnswers((current) => new Map(current).set(id, answer));
  }, []);

  // Nothing about a request is kept once it does not wait any more.
  const key = pendingIds.join("\n");
  useEffect(() => {
    const waiting = new Set(key.split("\n"));
    const gone = [...answers].filter(([id]) => !waiting.has(id));
    if (!gone.length) return;
    setAnswers((current) => new Map([...current].filter(([id]) => waiting.has(id))));
    for (const [, { error }] of gone) if (error !== undefined) latest.current.onLost(error);
  }, [key, answers]);

  const decide = useCallback(
    async (shown: Approval, approved: boolean): Promise<boolean> => {
      set(shown.id, {});
      focus.begin(shown.id);
      try {
        checkDecision(shown, approved);
        await latest.current.respond(shown, approved);
        return true;
      } catch (caught) {
        focus.cancel();
        set(shown.id, { error: toAidexError(caught).message });
        return false;
      }
    },
    [set, focus.begin, focus.cancel],
  );

  return useMemo(
    () => ({
      decide,
      isBusy: (id: string): boolean => answers.has(id) && answers.get(id)?.error === undefined,
      errorOf: (id: string): string | undefined => answers.get(id)?.error,
    }),
    [decide, answers],
  );
}
