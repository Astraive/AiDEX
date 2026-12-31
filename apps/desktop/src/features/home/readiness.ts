// Whether a new thread can be answered, and if not, why. The reason given is the real one: a screen
// that looks ready, or names the wrong thing to fix, only fails after the message was typed.
import type { ProviderFailure } from "@aidex/client/dto/models";
import type { RuntimeConfig } from "@aidex/client/dto/runtime";
import type { ConversationModelState } from "../chat/resolveConversationModel";
import { runtimeHealthKind, runtimeName, type RuntimeHealthState } from "../model-manager/catalog/runtimes";

export type KeyProblem = {
  providerId: string;
  name: string;
  /** No key is stored, rather than one the provider refused. */
  missing: boolean;
};

/** A provider that is set up and has no key problem, but gives no model. */
export type Unlisted = {
  providerId: string;
  name: string;
  /** The network is switched off, listing failed, or it answered with no chat model. */
  reason: "offline" | "failed" | "empty";
};

/** An external agent can be chosen, is still being checked, is set up but cannot run, or there is none. */
export type AgentState =
  | { kind: "offered" }
  | { kind: "pending" }
  | { kind: "down"; name: string }
  | { kind: "none" };

export type VaultProblem = "missing" | "unavailable";

export type Readiness =
  | { kind: "loading" }
  | { kind: "ready" }
  /** A model or agent is there to use, but none is chosen or the chosen one is not running. */
  | { kind: "choose" }
  /** Without a usable vault no key and no thread can be saved. */
  | { kind: "vault"; problem: VaultProblem }
  | { kind: "key"; problem: KeyProblem }
  | { kind: "unlisted"; provider: Unlisted }
  /** The models or agents could not be read, so nothing can be said about them. */
  | { kind: "unread"; message: string }
  | { kind: "agent-down"; name: string }
  /** Nothing is set up: no provider, no local model and no agent. */
  | { kind: "none" };

const isKeyFailure = ({ kind }: ProviderFailure): boolean =>
  kind === "credential_unavailable" || kind === "unauthorized";

export function keyProblems(
  failures: readonly ProviderFailure[],
  nameOf: (providerId: string) => string,
): KeyProblem[] {
  return failures.filter(isKeyFailure).map(({ provider_id, kind }) => ({
    providerId: provider_id,
    name: nameOf(provider_id),
    missing: kind === "credential_unavailable",
  }));
}

/** The providers that could not list, then those set up that listed nothing. */
export function unlistedProviders(input: {
  failures: readonly ProviderFailure[];
  /** Providers that are set up and turned on. */
  configured: readonly string[];
  /** Providers of the listed chat models. */
  modelProviders: readonly string[];
  nameOf: (providerId: string) => string;
}): Unlisted[] {
  const { failures, configured, modelProviders, nameOf } = input;
  const failed: Unlisted[] = failures
    .filter((failure) => !isKeyFailure(failure))
    .map(({ provider_id, kind }) => ({
      providerId: provider_id,
      name: nameOf(provider_id),
      reason: kind === "offline_refused" ? "offline" : "failed",
    }));
  const known = new Set([...failures.map(({ provider_id }) => provider_id), ...modelProviders]);
  const empty: Unlisted[] = configured
    .filter((id) => !known.has(id))
    .map((id) => ({ providerId: id, name: nameOf(id), reason: "empty" }));
  return [...failed, ...empty];
}

/**
 * Whether an external agent can be chosen. Being signed in is not asked for: most agents cannot report
 * it, so an installed one is offered unless its check says it cannot run.
 */
export function agentState(
  runtimes: readonly RuntimeConfig[],
  health: Readonly<Record<string, RuntimeHealthState>>,
): AgentState {
  const enabled = runtimes.filter((runtime) => runtime.enabled);
  const offered = enabled.some(({ id }) => {
    const check = health[id];
    if (check?.state !== "ready" || !check.health.installed) return false;
    const kind = runtimeHealthKind(check.health.status);
    return kind !== "damaged" && kind !== "auth_required" && kind !== "auth_pending";
  });
  if (offered) return { kind: "offered" };
  if (enabled.some(({ id }) => (health[id]?.state ?? "loading") === "loading")) return { kind: "pending" };
  const [first] = enabled;
  return first ? { kind: "down", name: runtimeName(first) } : { kind: "none" };
}

/** Whether an agent is signed in and can run. A disabled or broken one may still report a sign-in. */
export function hasSignedInAgent(
  runtimes: readonly RuntimeConfig[],
  health: Readonly<Record<string, RuntimeHealthState>>,
): boolean {
  return runtimes.some((runtime) => {
    const check = health[runtime.id];
    return check?.state === "ready" && check.health.authenticated && agentState([runtime], health).kind === "offered";
  });
}

/**
 * Whether a model is there to use: a listed one with a working key, or an agent that is signed in. An
 * agent that only might work does not count here, so setup still asks for a model.
 */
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
  vault: VaultProblem | null;
  state: ConversationModelState;
  /** The provider of the chosen native model. */
  providerId: string | null;
  usable: boolean;
  problems: readonly KeyProblem[];
  unlisted: readonly Unlisted[];
  agent: AgentState;
  /** `agentState` of the chosen agent alone, or `null` when no enabled agent is chosen. */
  chosenAgent: AgentState | null;
  /** Why the models or agents could not be read. */
  readError: string | null;
}): Readiness {
  if (input.vault) return { kind: "vault", problem: input.vault };
  if (input.loading) return { kind: "loading" };
  const chosen = input.problems.find(({ providerId }) => providerId === input.providerId);
  if (chosen) return { kind: "key", problem: chosen };
  // A chosen agent counts as `ready` for the thread whatever its check says, so ask that first.
  if (input.chosenAgent?.kind === "down") return { kind: "agent-down", name: input.chosenAgent.name };
  if (input.chosenAgent?.kind === "pending") return { kind: "loading" };
  if (input.state === "ready" || input.state === "loading-local") return { kind: "ready" };
  const away = input.unlisted.find(({ providerId }) => providerId === input.providerId);
  if (away) return { kind: "unlisted", provider: away };
  if (input.usable) return { kind: "choose" };
  const [problem] = input.problems;
  if (problem) return { kind: "key", problem };
  if (input.agent.kind === "offered") return { kind: "choose" };
  if (input.agent.kind === "pending") return { kind: "loading" };
  if (input.readError) return { kind: "unread", message: input.readError };
  const [provider] = input.unlisted;
  if (provider) return { kind: "unlisted", provider };
  return input.agent.kind === "down" ? { kind: "agent-down", name: input.agent.name } : { kind: "none" };
}

export const keyHeadline = ({ name, missing }: KeyProblem): string =>
  missing ? `The API key for ${name} is missing` : `${name} did not accept the API key`;

export function unlistedHeadline({ name, reason }: Unlisted): string {
  if (reason === "offline") return `AiDEX is offline, so ${name} cannot list its models`;
  return reason === "failed" ? `${name} could not list its models` : `${name} lists no chat models`;
}

export const vaultHeadline = (problem: VaultProblem): string =>
  problem === "missing" ? "This drive has no vault yet" : "The vault on this drive cannot be used";

/** Why the composer cannot send, or nothing when this is not the reason. */
export function blockedReason(ready: Readiness): string | undefined {
  switch (ready.kind) {
    case "vault":
      return `${vaultHeadline(ready.problem)}.`;
    case "key":
      return `${keyHeadline(ready.problem)}.`;
    case "unlisted":
      return `${unlistedHeadline(ready.provider)}.`;
    case "unread":
      return "The models could not be read.";
    case "agent-down":
      return `${ready.name} cannot run yet.`;
    case "none":
      return "Add a model to send a message.";
    default:
      return undefined;
  }
}
