import { blockedReason, type Readiness } from "../../home/readiness";
import type { RuntimeHealthState } from "../../model-manager/catalog/runtimes";
import type { ConversationModelState } from "../resolveConversationModel";

type Input = {
  ready: Readiness;
  /** The thread has a conversation. */
  isSaved: boolean;
  /** The check of the thread's own agent, when it has one. */
  check: RuntimeHealthState | undefined;
};

/** Why a message cannot be answered now, or nothing when it can or nobody knows. */
export function notReadyReason({ ready, isSaved, check }: Input): string | undefined {
  // A check that failed says nothing about the agent, which may have answered in this thread before.
  if (ready.kind === "agent-down" && isSaved && check?.state === "error") return undefined;
  return blockedReason(ready);
}

/** Whether the start screen already says what the notice about the model would. */
export function saysWhy(ready: Readiness, state: ConversationModelState): boolean {
  if (ready.kind === "key" || ready.kind === "unlisted" || ready.kind === "unread" || ready.kind === "vault") return true;
  // With no model chosen it asks to add or choose one, as the notice would.
  return state === "none" && ready.kind !== "ready" && ready.kind !== "loading";
}
