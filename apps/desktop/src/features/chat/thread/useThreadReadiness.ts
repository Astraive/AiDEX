import type { Readiness } from "../../home/readiness";
import { useReadiness } from "../../home/useReadiness";
import { useProviderCatalog } from "../../model-manager/catalog/ProviderCatalog";
import { notReadyReason } from "./threadReadiness";
import type { ThreadSetup } from "./useThreadSetup";

/** Whether the thread can be answered with what it works with now, and why not. */
export function useThreadReadiness(setup: ThreadSetup): { ready: Readiness; notReady: string | undefined } {
  const { threadId, isLoading, resolved } = setup;
  const ready = useReadiness(resolved);
  const { runtimeHealth } = useProviderCatalog();
  const check = resolved.runtime && runtimeHealth[resolved.runtime.id];
  // Before the thread is read, nothing is known about its model.
  return { ready, notReady: isLoading ? undefined : notReadyReason({ ready, isSaved: !!threadId, check }) };
}
