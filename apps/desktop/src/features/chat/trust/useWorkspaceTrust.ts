import { useEffect, useRef, useState } from "react";
import type { WorkspaceTrust } from "@aidex/client/dto/runtime";
import type { SessionConfig } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { errorText } from "../../../lib/errorText";
import { isExternalRuntime } from "../../model-manager/catalog/modelKeys";
import { needsDecision } from "./trustItems";

type Question = { trust: WorkspaceTrust; settle: (goOn: boolean) => void };

/**
 * Asks what an agent runtime may run of the project it works in. Until someone trusts exactly those files,
 * the runtime leaves all of them off, so without an answer nothing of the project runs.
 */
export function useWorkspaceTrust() {
  const [question, setQuestion] = useState<Question>();
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string>();
  const asked = useRef<Question>(undefined);
  asked.current = question;
  // Leaving the screen is no answer.
  useEffect(() => () => asked.current?.settle(false), []);

  const ask = (trust: WorkspaceTrust): Promise<boolean> =>
    new Promise((settle) => {
      setError(undefined);
      setQuestion({ trust, settle });
    });

  const read = (id: string, workspace_id: string) => call("runtime.workspace_trust.get", { id, workspace_id });

  const close = (goOn: boolean) => {
    question?.settle(goOn);
    setQuestion(undefined);
  };

  return {
    question: question?.trust,
    isSaving,
    error,
    /** Before a message: whether it can go. Asks only when nobody decided about the files as they are now. */
    confirm: async ({ runtime_id, workspace_id }: SessionConfig): Promise<boolean> => {
      if (!isExternalRuntime(runtime_id) || !workspace_id) return true;
      // Most runtimes have nothing to ask about. If the list cannot be read, everything stays off.
      const trust = await read(runtime_id, workspace_id).catch(() => undefined);
      return trust && needsDecision(trust) ? ask(trust) : true;
    },
    /** Shows the list again to change the answer. False: there is nothing to decide. */
    review: async (runtimeId: string, workspaceId: string): Promise<boolean> => {
      const trust = await read(runtimeId, workspaceId);
      if (!trust.items.length) return false;
      void ask(trust);
      return true;
    },
    decide: async (trusted: boolean) => {
      if (!question || isSaving) return;
      const { id, workspace_id, digest } = question.trust;
      setIsSaving(true);
      setError(undefined);
      try {
        // The digest names the list that was on the screen, so nothing else is ever trusted.
        await call("runtime.workspace_trust.set", { id, workspace_id, trusted, digest });
        close(true);
      } catch (caught) {
        const failure = toAidexError(caught);
        const now = failure.code === "conflict" ? await read(id, workspace_id).catch(() => undefined) : undefined;
        if (now) setQuestion({ ...question, trust: now });
        setError(now ? "The files changed just now. This is the list as it is now." : errorText(failure));
      } finally {
        setIsSaving(false);
      }
    },
    /** No answer: the message waits, and nothing is trusted. */
    dismiss: () => close(false),
  };
}
