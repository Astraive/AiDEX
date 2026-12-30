// Whether what happens in a conversation still reaches this window. Pure, so the rules can be tested.
import { ErrorKind, type AidexError } from "@aidex/client/errors";
import type { ChatSessionState } from "@aidex/client/chat";

/** What `useChat` says about the answer being written. */
export type AnswerStatus = "submitted" | "streaming" | "ready" | "error";

export type ConnectionView = {
  state: Pick<ChatSessionState, "phase" | "error" | "isFollowing">;
  status: AnswerStatus;
  /** Why the last answer broke off, or could not be started. */
  error: Error | undefined;
};

export const isAnswering = (status: AnswerStatus): boolean => status === "submitted" || status === "streaming";

/** What the chat reports when the connection broke, as opposed to what the daemon refused. */
export const isConnectionError = (error: Error | undefined): boolean => error instanceof TypeError;

/** Whether a read that failed like this gives the same answer when it is made again. */
const isFinal = (error: AidexError | undefined): boolean =>
  error !== undefined && (error.code === "not_found" || error.code === "invalid_argument" || error.is(ErrorKind.vaultLocked));

/**
 * Whether to connect again. An answer on its way, a conversation that is still being read, and one the
 * daemon says is gone or locked need no connection.
 */
export function needsConnection({ state, status, error }: ConnectionView): boolean {
  if (state.phase === "failed") return !isFinal(state.error);
  if (state.phase !== "ready" || isAnswering(status)) return false;
  return !state.isFollowing || isConnectionError(error);
}
