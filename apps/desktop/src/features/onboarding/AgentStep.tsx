import { KeyValueList, Notice } from "@aidex/ui/components";
import { PlusIcon, RefreshIcon } from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import type { RuntimeConfig } from "@aidex/client/dto/runtime";
import { ompSourceText, ompVersionText } from "../model-manager/catalog/omp";
import { useRpc } from "../../hooks/useRpc";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { BUNDLED_OMP } from "../model-manager/catalog/runtimes";
import { agentNotice } from "./agentNotice";
import { runtimeSummary } from "../model-manager/providers/providerItems";
import { useProviderActions } from "../model-manager/providers/useProviderActions";
import { uniqueId } from "../model-manager/providers/wizard/wizardLogic";

/** Adds the Oh My Pi that comes with AiDEX, and says what AiDEX Core found when it checked it. */
export function AgentStep({ runtime }: { runtime: RuntimeConfig | undefined }) {
  const catalog = useProviderCatalog();
  const actions = useProviderActions();
  const health = runtime ? catalog.runtimeHealth[runtime.id] : undefined;
  const report = health?.state === "ready" ? health.health : null;
  const offline = useRpc("network.status").data?.offline ?? false;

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

  if (catalog.runtimesError)
    return (
      <Stack gap={4}>
        <Notice tone="warning">Agent settings cannot be read: {catalog.runtimesError.message}</Notice>
        <Button variant="outline" icon={<RefreshIcon />} onClick={catalog.reload}>
          Try again
        </Button>
      </Stack>
    );

  const summary = runtime ? runtimeSummary(runtime, health, "Oh My Pi") : null;
  const notice = summary ? agentNotice(summary, report, offline) : null;
  return (
    <Stack gap={4}>
      {runtime && !runtime.enabled ? (
        <>
          <Text tone="secondary">Oh My Pi is turned off on this drive.</Text>
          <Button
            variant="primary"
            size="lg"
            align="center"
            fullWidth
            disabled={actions.busy !== null}
            onClick={async () => {
              await actions.run("enable", () => call("runtime.update", { ...runtime, enabled: true }));
              catalog.reload();
            }}
          >
            Turn it on
          </Button>
        </>
      ) : runtime && notice ? (
        <>
          <Notice tone={report && !report.protocol_ready ? "warning" : "info"} role="status">
            {health?.state === "loading" ? "Checking Oh My Pi…" : notice}
          </Notice>
          <KeyValueList
            items={[
              { label: "Source", value: ompSourceText(runtime.executable, report) },
              { label: "Version", value: ompVersionText(report) },
            ]}
          />
          <Button
            variant="outline"
            align="center"
            fullWidth
            icon={<RefreshIcon />}
            disabled={health?.state === "loading"}
            onClick={() => void catalog.checkRuntime(runtime.id)}
          >
            Check again
          </Button>
        </>
      ) : (
        <>
          <Text tone="secondary">
            Oh My Pi is not set up on this drive yet. AiDEX uses the copy on the drive, so it works on any computer.
          </Text>
          <Button
            variant="primary"
            size="lg"
            align="center"
            fullWidth
            icon={<PlusIcon />}
            disabled={actions.busy !== null || !catalog.read.runtimes}
            onClick={() => void add()}
          >
            {actions.busy ? "Adding…" : "Add Oh My Pi"}
          </Button>
        </>
      )}
      {actions.error ? (
        <Notice tone="danger" role="alert">
          {actions.error}
        </Notice>
      ) : null}
    </Stack>
  );
}
