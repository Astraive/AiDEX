import { ErrorKind, toAidexError } from "@aidex/client/errors";
import { mayStillRun } from "../settings/updateCalls";

/** Why a model import, runtime install, or start ended without a result. */
export type InferenceFailure = {
  message: string;
  /** AiDEX Core may still be working on it, so Cancel must stay available. */
  mayStillRun: boolean;
};

/**
 * Reads a failed local inference call. A daemon that is gone (`daemon_unavailable`) cancelled its
 * operations when it stopped; a call that timed out or broke off left one that may still finish.
 */
export function inferenceFailure(caught: unknown): InferenceFailure {
  const error = toAidexError(caught);
  if (!mayStillRun(error) || error.kind === ErrorKind.daemonUnavailable)
    return { message: error.message, mayStillRun: false };
  return {
    message: `AiDEX stopped waiting for an answer (${error.message}). The operation may still be running in AiDEX Core.`,
    mayStillRun: true,
  };
}
