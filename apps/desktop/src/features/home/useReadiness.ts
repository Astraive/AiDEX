import { useProviderCatalog, type ProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { parseModelKey } from "../model-manager/catalog/modelKeys";
import { accountTitles } from "../model-manager/catalog/providerAccounts";
import type { ResolvedConversationModel } from "../chat/resolveConversationModel";
import { hasUsableModel, keyProblems, readiness, type KeyProblem, type Readiness } from "./readiness";

function signedIn(catalog: ProviderCatalog): boolean {
  return Object.values(catalog.runtimeHealth).some(
    (health) => health.state === "ready" && health.health.authenticated,
  );
}

/** What the drive can answer with: the key problems, and whether anything is left to use. */
export function useModels(): { loading: boolean; problems: KeyProblem[]; usable: boolean } {
  const catalog = useProviderCatalog();
  const titles = accountTitles(catalog.accounts, catalog.presets);
  const problems = keyProblems(catalog.modelList?.failures ?? [], (id) => titles.get(id) ?? id);
  return {
    loading: catalog.loading,
    problems,
    usable: hasUsableModel({
      modelProviders: catalog.chatModels.map(({ model }) => model.provider_id),
      problems,
      signedInAgent: signedIn(catalog),
    }),
  };
}

/** Whether a thread using `resolved` can be answered. */
export function useReadiness(resolved: ResolvedConversationModel): Readiness {
  const models = useModels();
  const target = parseModelKey(resolved.key);
  return readiness({
    loading: models.loading,
    state: resolved.state,
    providerId: target?.kind === "native" ? target.providerId : null,
    usable: models.usable,
    problems: models.problems,
  });
}
