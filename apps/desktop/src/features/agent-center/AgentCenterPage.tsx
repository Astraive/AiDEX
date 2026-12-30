import { useState } from "react";
import { EntityCard, List, ListRow, Notice, PageHeader, SectionHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { BotIcon, BrandIcon, CheckCircleIcon, hasBrandIcon, PlusIcon, SettingsIcon } from "@aidex/ui/icons";
import { Badge, Button, IconBadge, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import { ErrorKind, toAidexError } from "@aidex/client/errors";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { RUNTIME_DEFAULT_MODEL, type RuntimeConfig } from "@aidex/client/dto/runtime";
import { useNavigation } from "../../app/providers/navigation";
import { usePreferences } from "../../app/providers/preferences";
import { useToast } from "../../app/providers/toast";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { parseModelKey, runtimeModelKey } from "../model-manager/catalog/modelKeys";
import { runtimeBrand, runtimeName } from "../model-manager/catalog/runtimes";
import { runtimeSummary } from "../model-manager/providers/providerItems";
import { providerSelectionId } from "../model-manager/providers/selection";
import { Read } from "../settings/Read";
import { NATIVE_AGENT_ID } from "./nativeDefaults";
import { OmpCard } from "./OmpCard";

/**
 * Agents: Oh My Pi first, then AiDEX Native and the other runtimes of this drive, with their status. The
 * default for new chats is the saved default model (`AppPreferences.model_id`): a native key makes
 * AiDEX Native the default, a `runtime:<id>/<model>` key makes that runtime the default.
 */
export function AgentCenterPage() {
  const { navigate } = useNavigation();
  const preferences = usePreferences();
  const catalog = useProviderCatalog();
  const notify = useToast();
  const { daemonRunning } = useAidexStatus();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const saved = parseModelKey(preferences.modelId);
  const defaultRuntimeId = saved?.kind === "runtime" ? saved.runtimeId : null;
  // The first Oh My Pi runtime has the card; any other is listed with the rest.
  const omp = catalog.runtimes.find((runtime) => runtime.driver === "omp" && runtime.id === defaultRuntimeId)
    ?? catalog.runtimes.find((runtime) => runtime.driver === "omp");
  const others = catalog.runtimes.filter((runtime) => runtime !== omp);
  // A locked drive and a stopped Core are said by the runtimes read below; any other reason here.
  const saidBelow = !daemonRunning || catalog.runtimesError?.kind === ErrorKind.vaultLocked;
  const failure = error ?? (saidBelow && !preferences.loaded ? null : preferences.error);
  const runtimeList = {
    data: catalog.read.runtimes ? catalog.runtimes : undefined,
    error: catalog.runtimesError,
    loading: catalog.runtimesLoading,
    refetch: catalog.reload,
  };
  const openProviders = (runtimeId?: string) =>
    navigate({
      page: "models",
      tab: "providers",
      id: runtimeId ? providerSelectionId("runtime", runtimeId) : undefined,
    });

  const setDefault = async (modelId: string, name: string) => {
    setBusy(true);
    setError(undefined);
    try {
      await preferences.updateSettings({ model_id: modelId });
      notify(`${name} is now the default for new chats.`);
    } catch (caught) {
      setError(toAidexError(caught).message);
    } finally {
      setBusy(false);
    }
  };

  const runtimeRow = (runtime: RuntimeConfig) => {
    const name = runtimeName(runtime, catalog.runtimeDrivers);
    const brand = runtimeBrand(runtime.driver);
    const summary = runtimeSummary(runtime, catalog.runtimeHealth[runtime.id], name);
    const isDefault = runtime.id === defaultRuntimeId;
    return (
      <ListRow
        key={runtime.id}
        media={<BrandIcon brand={brand} title={hasBrandIcon(brand) ? undefined : name} size={28} aria-hidden />}
        title={name}
        subtitle={summary.detail}
        meta={[
          <StatusIndicator key="status" tone={summary.tone} label={summary.headline} />,
          ...(isDefault
            ? [
                <Badge key="default" icon={<CheckCircleIcon />}>
                  Default
                </Badge>,
              ]
            : []),
        ]}
        trailing={
          <Stack direction="row" gap={2}>
            <Button
              variant="outline"
              size="md"
              aria-label={`Configure ${name}`}
              onClick={() => openProviders(runtime.id)}
            >
              Configure
            </Button>
            {isDefault ? null : (
              <Button
                variant="ghost"
                size="md"
                aria-label={`Set ${name} as default`}
                title={runtime.enabled ? undefined : "Enable this runtime in Models and providers first."}
                disabled={busy || !runtime.enabled || !preferences.loaded}
                onClick={() => void setDefault(runtimeModelKey(runtime.id, RUNTIME_DEFAULT_MODEL), name)}
              >
                Set as default
              </Button>
            )}
          </Stack>
        }
      />
    );
  };

  return (
    <PageFrame width="default">
      <PageHeader
        title="Agents"
        description="Oh My Pi, AiDEX Native and the other agents on this drive. New chats start with the default."
        actions={
          <Button variant="outline" size="md" icon={<SettingsIcon />} onClick={() => openProviders()}>
            Manage runtimes
          </Button>
        }
      />
      {failure && (
        <Notice tone="danger" role="alert">
          {failure}
        </Notice>
      )}
      {catalog.runtimesError?.kind === ErrorKind.methodNotFound ? (
        <Notice tone="warning">
          Agent runtimes need a newer AiDEX Core. Update AiDEX to use Oh My Pi and other runtimes.
        </Notice>
      ) : (
        <Read query={runtimeList} what="agent runtimes" isEmpty={() => false}>
          {() => (
            <OmpCard
              runtime={omp}
              isDefault={!!omp && omp.id === defaultRuntimeId}
              defaultBusy={busy || !preferences.loaded}
              onSetDefault={(modelId, name) => void setDefault(modelId, name)}
              onConfigure={openProviders}
            />
          )}
        </Read>
      )}
      <section>
        <Stack gap={4}>
          <Stack gap={2}>
            <SectionHeader title="Other agents" />
            <Text tone="secondary">AiDEX's own agent, and agents such as Codex and Claude Code that you add.</Text>
          </Stack>
          <EntityCard
            media={<IconBadge icon={<BotIcon />} tone={preferences.loaded && !defaultRuntimeId ? "accent" : "neutral"} />}
            title="AiDEX Native"
            subtitle="Built in"
            badges={
              preferences.loaded && !defaultRuntimeId ? <Badge icon={<CheckCircleIcon />}>Default</Badge> : undefined
            }
            description="Runs your connected and local models with AiDEX's own tools, approvals, and checkpoints. Configure its default model, permission, instructions, and limits."
            footer={
              <Stack direction="row" gap={2} wrap>
                <Button
                  variant="outline"
                  size="md"
                  aria-label="Configure AiDEX Native"
                  onClick={() => navigate({ page: "agent-config", id: NATIVE_AGENT_ID })}
                >
                  Configure
                </Button>
                {defaultRuntimeId || !preferences.loaded ? (
                  <Button
                    variant="ghost"
                    size="md"
                    aria-label="Set AiDEX Native as default"
                    disabled={busy || !preferences.loaded}
                    // An empty key uses the Models default model (`model.use`).
                    onClick={() => void setDefault("", "AiDEX Native")}
                  >
                    Set as default
                  </Button>
                ) : null}
              </Stack>
            }
          />
          {daemonRunning && catalog.read.runtimes ? (
            <List metaWidth="160px">
              {others.map(runtimeRow)}
              <ListRow
                media={<IconBadge size="md" icon={<PlusIcon />} />}
                title="Add a runtime"
                subtitle="Connect Codex, Claude Code, or another agent."
                onSelect={() => openProviders()}
              />
            </List>
          ) : null}
        </Stack>
      </section>
    </PageFrame>
  );
}
