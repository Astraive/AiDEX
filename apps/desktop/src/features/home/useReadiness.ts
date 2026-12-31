import { useRpc } from "../../hooks/useRpc";
import { useProviderCatalog, type ProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { parseModelKey } from "../model-manager/catalog/modelKeys";
import { accountTitles } from "../model-manager/catalog/providerAccounts";
import type { ResolvedConversationModel } from "../chat/resolveConversationModel";
import {
  agentState,
  hasUsableModel,
  keyProblems,
  readiness,
  unlistedProviders,
  type AgentState,
  type KeyProblem,
  type Readiness,
  type Unlisted,
} from "./readiness";

function signedIn(catalog: ProviderCatalog): boolean {
  return Object.values(catalog.runtimeHealth).some(
    (health) => health.state === "ready" && health.health.authenticated,
  );
}

type Models = {
  loading: boolean;
  problems: KeyProblem[];
  unlisted: Unlisted[];
  agent: AgentState;
  usable: boolean;
  /** Why the models or agents could not be read. */
  readError: string | null;
};

/** What the drive can answer with, and what is wrong with the rest. */
export function useModels(): Models {
  const catalog = useProviderCatalog();
  const titles = accountTitles(catalog.accounts, catalog.presets);
  const nameOf = (id: string) => titles.get(id) ?? id;
  const failures = catalog.modelList?.failures ?? [];
  const problems = keyProblems(failures, nameOf);
  const modelProviders = catalog.chatModels.map(({ model }) => model.provider_id);
  const agent: AgentState =
    !catalog.read.runtimes && !catalog.runtimesError
      ? { kind: "pending" }
      : agentState(catalog.runtimes, catalog.runtimeHealth);
  return {
    loading: catalog.loading || (!catalog.read.accounts && !catalog.accountsError),
    problems,
    // Without a listing, a provider that is set up is not known to have listed nothing.
    unlisted: catalog.modelList
      ? unlistedProviders({
          failures,
          configured: catalog.accounts.filter(({ enabled }) => enabled).map(({ descriptor }) => descriptor.id),
          modelProviders,
          nameOf,
        })
      : [],
    agent,
    usable: hasUsableModel({ modelProviders, problems, signedInAgent: signedIn(catalog) }),
    readError: catalog.error ?? catalog.runtimesError?.message ?? null,
  };
}

/** Whether a thread using `resolved` can be answered. */
export function useReadiness(resolved: ResolvedConversationModel): Readiness {
  const models = useModels();
  const vault = useRpc("vault.status").data?.state;
  const target = parseModelKey(resolved.key);
  return readiness({
    ...models,
    vault: vault === "missing" || vault === "unavailable" ? vault : null,
    state: resolved.state,
    providerId: target?.kind === "native" ? target.providerId : null,
  });
}
