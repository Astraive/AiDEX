import { Notice } from "@aidex/ui/components";
import { useAidexStatus } from "../../../hooks/useAidexStatus";
import { useRpc } from "../../../hooks/useRpc";
import { asSentence } from "../../../lib/errorText";
import { useProviderCatalog } from "../../model-manager/catalog/ProviderCatalog";
import { LOCAL_PROVIDER_ID } from "../../model-manager/catalog/providerAccounts";
import { LocalInferenceNotice } from "../../model-manager/LocalInferenceNotice";
import type { Readiness } from "../../home/readiness";
import { CoreStatusNotice } from "../../system/CoreStatusNotice";
import { ModelStateNotice } from "../ModelStateNotice";
import { needsLocalCatalog } from "../resolveConversationModel";
import { saysWhy } from "./threadReadiness";
import type { ThreadSetup } from "./useThreadSetup";

type Props = {
  setup: ThreadSetup;
  /** What the start screen of a new thread says, which is not said twice. */
  start: Readiness | undefined;
  /** Why the last action of the thread did not work. */
  error: string | undefined;
  /** The vault is locked, which the thread says itself. */
  isLocked: boolean;
};

/** Over the composer: why a message cannot be sent now, and what to do about it. */
export function ThreadNotices({ setup, start, error, isLocked }: Props) {
  const { daemonRunning } = useAidexStatus();
  const catalog = useProviderCatalog();
  const { inference } = catalog;
  const { resolved, model, current, isLoading } = setup;
  const isReading = catalog.loading || isLoading;
  // Installed local models, only to name one. A failed read is not said: the model's id stands in.
  const local = useRpc("inference.catalog", undefined, {
    enabled: needsLocalCatalog({
      state: resolved.state,
      hasModels: catalog.models.length > 0,
      loading: isReading,
      inference,
    }),
  });
  const installed = local.data?.models;
  const ownId = model?.kind === "native" && model.providerId === LOCAL_PROVIDER_ID ? model.modelId : undefined;
  const suggestedId = inference?.model_id ?? local.data?.settings?.model_id;
  const catalogError = start?.kind === "unread" ? null : catalog.error;
  const problem = error ?? (catalogError ? asSentence(catalogError) : setup.projectsError);
  return (
    <>
      <CoreStatusNotice requires="daemon" />
      {problem && !isLocked ? (
        <Notice tone="danger" role="alert">
          {problem}
        </Notice>
      ) : null}
      <LocalInferenceNotice status={inference} onRefresh={catalog.refreshInference} />
      {daemonRunning && !isLocked && !isLoading && !(start && saysWhy(start, resolved.state)) ? (
        <ModelStateNotice
          state={resolved.state}
          name={current.name}
          installedLocalName={(installed?.find(({ id }) => id === suggestedId) ?? installed?.[0])?.name}
          localName={ownId && (installed?.find(({ id }) => id === ownId)?.name ?? current.name)}
          hasModels={catalog.models.length > 0}
          loading={catalog.loading || (setup.isExternal && catalog.runtimesLoading)}
          // It is about the model that starts or failed, which may be another one than the thread's.
          localNoticeShown={
            (inference?.state === "starting" || inference?.state === "failed") &&
            (!ownId || !inference.model_id || inference.model_id === ownId)
          }
        />
      ) : null}
    </>
  );
}
