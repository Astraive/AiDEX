// Whether a new thread can be answered, and if not, why. A provider whose key is missing or refused is
// named: a screen that looks ready while it is would only fail after the message was typed.
import type { ProviderFailure } from "@aidex/client/dto/models";
import type { ConversationModelState } from "../chat/resolveConversationModel";

export type KeyProblem = {
  providerId: string;
  name: string;
  /** No key is stored, rather than one the provider refused. */
  missing: boolean;
};

export type Readiness =
  | { kind: "loading" }
  | { kind: "ready" }
  /** A model is there to use, but none is chosen or the chosen one is not running. */
  | { kind: "choose" }
  | { kind: "key"; problem: KeyProblem }
  /** Nothing can answer: no key and no local model. */
  | { kind: "none" };

export function keyProblems(
  failures: readonly ProviderFailure[],
  nameOf: (providerId: string) => string,
): KeyProblem[] {
  return failures
    .filter(({ kind }) => kind === "credential_unavailable" || kind === "unauthorized")
    .map(({ provider_id, kind }) => ({
      providerId: provider_id,
      name: nameOf(provider_id),
      missing: kind === "credential_unavailable",
    }));
}

/** Whether anything can answer: a listed model with a working key, or an agent that is signed in. */
export function hasUsableModel(input: {
  /** Providers of the listed chat models. */
  modelProviders: readonly string[];
  problems: readonly KeyProblem[];
  signedInAgent: boolean;
}): boolean {
  const broken = new Set(input.problems.map(({ providerId }) => providerId));
  return input.signedInAgent || input.modelProviders.some((id) => !broken.has(id));
}

export function readiness(input: {
  loading: boolean;
  state: ConversationModelState;
  /** The provider of the chosen native model. */
  providerId: string | null;
  usable: boolean;
  problems: readonly KeyProblem[];
}): Readiness {
  if (input.loading) return { kind: "loading" };
  const chosen = input.problems.find(({ providerId }) => providerId === input.providerId);
  if (chosen) return { kind: "key", problem: chosen };
  if (input.state === "ready" || input.state === "loading-local") return { kind: "ready" };
  if (input.usable) return { kind: "choose" };
  const [first] = input.problems;
  return first ? { kind: "key", problem: first } : { kind: "none" };
}

export const keyHeadline = ({ name, missing }: KeyProblem): string =>
  missing ? `The API key for ${name} is missing` : `${name} did not accept the API key`;
