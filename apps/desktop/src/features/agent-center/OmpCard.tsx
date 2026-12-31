import { useState, type ReactNode } from "react";
import { KeyValueList, Notice, SettingsSection } from "@aidex/ui/components";
import { CheckCircleIcon, PlusIcon, RefreshIcon, SettingsIcon, ShieldCheckIcon } from "@aidex/ui/icons";
import { Badge, Button, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { RUNTIME_DEFAULT_MODEL, type RuntimeConfig } from "@aidex/client/dto/runtime";
import {
  ompAccountText,
  ompCapabilities,
  ompLimitations,
  ompSourceText,
  ompVersionText,
} from "../model-manager/catalog/omp";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { runtimeModelKey } from "../model-manager/catalog/modelKeys";
import { BUNDLED_OMP, runtimeInstalledText } from "../model-manager/catalog/runtimes";
import { runtimeSummary } from "../model-manager/providers/providerItems";
import { useProviderActions } from "../model-manager/providers/useProviderActions";
import { uniqueId } from "../model-manager/providers/wizard/wizardLogic";

type Props = {
  /** The Oh My Pi runtime of this drive; none while it was never added. */
  runtime: RuntimeConfig | undefined;
  isDefault: boolean;
  /** A default is being saved, or the preferences are not read yet. */
  defaultBusy: boolean;
  onSetDefault: (modelId: string, name: string) => void;
  onConfigure: (runtimeId: string) => void;
};

/** Oh My Pi, first among the agents: where it comes from, its version, its account and its limits. */
export function OmpCard({ runtime, isDefault, defaultBusy, onSetDefault, onConfigure }: Props) {
  const catalog = useProviderCatalog();
  const actions = useProviderActions();
  const [checked, setChecked] = useState<string>();
  const driver = catalog.runtimeDrivers.find((info) => info.driver === "omp");
  const health = runtime ? catalog.runtimeHealth[runtime.id] : undefined;
  const report = health?.state === "ready" ? health.health : null;
  const summary = runtime ? runtimeSummary(runtime, health, "Oh My Pi") : null;
  const capabilities = driver ? ompCapabilities(driver) : [];
  const limitations = ompLimitations(driver, report);

  const add = async () => {
    await actions.run("add", () =>
      call("runtime.add", {
        id: uniqueId("omp", new Set(catalog.runtimes.map(({ id }) => id))),
        driver: "omp",
        executable: BUNDLED_OMP,
        argv: [],
        enabled: true,
        auth: { kind: "none" },
        profile: null,
      }),
    );
    catalog.reload();
  };
  const verify = async () => {
    const result = await actions.run("verify", () => call("runtime.install", { driver: "omp" }));
    if (result) setChecked(runtimeInstalledText("Oh My Pi", result.executable));
  };

  return (
    <SettingsSection
      title="Oh My Pi"
      titleLevel={2}
      description="The agent that comes with AiDEX. It works inside a project you choose, with its own tools."
      actions={
        runtime ? (
          <>
            {isDefault ? <Badge icon={<CheckCircleIcon />}>Default</Badge> : null}
            <Button
              variant="outline"
              icon={<RefreshIcon />}
              disabled={health?.state === "loading"}
              onClick={() => void catalog.checkRuntime(runtime.id)}
            >
              {health?.state === "loading" ? "Checking…" : "Check status"}
            </Button>
          </>
        ) : undefined
      }
    >
      {summary ? (
        <Stack direction="row" gap={2} align="center" wrap>
          <StatusIndicator tone={summary.tone} label={summary.headline} />
          {summary.detail ? <Text tone="secondary">{summary.detail}</Text> : null}
        </Stack>
      ) : (
        <Text tone="secondary">Oh My Pi is not set up on this drive yet.</Text>
      )}
      {report?.compatibility === "untested" ? (
        <Notice tone="warning">AiDEX is not tested with this version of Oh My Pi. It still runs.</Notice>
      ) : null}
      <KeyValueList
        items={[
          ...(runtime
            ? [
                { label: "Source", value: ompSourceText(runtime.executable, report) },
                { label: "Version", value: ompVersionText(report) },
                { label: "Account", value: ompAccountText(runtime, report) },
              ]
            : []),
          { label: "Protocol", value: driver ? `${driver.protocol === "omp_rpc" ? "OMP RPC" : driver.protocol}` : "Not known" },
        ]}
      />
      {capabilities.length ? <Lines title="What it can do" lines={capabilities} /> : null}
      {limitations.length ? <Lines title="Limitations" lines={limitations} /> : null}
      {checked ? <Notice tone="success">{checked}</Notice> : null}
      {actions.error ? (
        <Notice tone="danger" role="alert">
          {actions.error}
        </Notice>
      ) : null}
      <Stack direction="row" gap={2} wrap>
        {runtime ? (
          <>
            <Button variant="outline" icon={<SettingsIcon />} onClick={() => onConfigure(runtime.id)}>
              Configure Oh My Pi
            </Button>
            {isDefault ? null : (
              <Button
                variant="ghost"
                disabled={defaultBusy || !runtime.enabled}
                title={runtime.enabled ? undefined : "Turn Oh My Pi on in Models and providers first."}
                onClick={() => onSetDefault(runtimeModelKey(runtime.id, RUNTIME_DEFAULT_MODEL), "Oh My Pi")}
              >
                Set as default
              </Button>
            )}
          </>
        ) : (
          <Button variant="primary" icon={<PlusIcon />} disabled={actions.busy !== null} onClick={() => void add()}>
            {actions.busy === "add" ? "Adding…" : "Add Oh My Pi"}
          </Button>
        )}
        {!runtime || runtime.executable === BUNDLED_OMP ? (
          <Button variant="ghost" icon={<ShieldCheckIcon />} disabled={actions.busy !== null} onClick={() => void verify()}>
            {actions.busy === "verify" ? "Checking files…" : "Check the files in AiDEX"}
          </Button>
        ) : null}
      </Stack>
    </SettingsSection>
  );
}

function Lines({ title, lines }: { title: string; lines: readonly string[] }): ReactNode {
  return (
    <Stack gap={1}>
      <Text variant="label" tone="muted">
        {title}
      </Text>
      {lines.map((line) => (
        <Text key={line} tone="secondary">
          {line}
        </Text>
      ))}
    </Stack>
  );
}
