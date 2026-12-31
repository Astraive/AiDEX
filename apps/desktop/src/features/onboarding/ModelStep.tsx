import { useEffect, useState } from "react";
import { Dialog, Notice } from "@aidex/ui/components";
import { PlusIcon, RefreshIcon } from "@aidex/ui/icons";
import { Button, Stack } from "@aidex/ui/primitives";
import { useNavigation } from "../../app/providers/navigation";
import { keyHeadline, unlistedHeadline, type KeyProblem, type Unlisted } from "../home/readiness";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { LocalModelsPanel } from "../model-manager/LocalModelsPanel";
import { AddProviderWizard } from "../model-manager/providers/AddProviderWizard";
import { providerSelectionId } from "../model-manager/providers/selection";

type Props = {
  problems: readonly KeyProblem[];
  unlisted: readonly Unlisted[];
  /** A dialog is open: the step stays until it closes, also once a model is there. */
  onDialog: (open: boolean) => void;
};

export function ModelStep({ problems, unlisted, onDialog }: Props) {
  const catalog = useProviderCatalog();
  const { navigate } = useNavigation();
  const [dialog, setDialog] = useState<"provider" | "local" | null>(null);
  useEffect(() => onDialog(dialog !== null), [dialog, onDialog]);
  const recheck = () => void catalog.refresh().catch(() => undefined);
  const close = () => {
    setDialog(null);
    catalog.reload();
  };
  return (
    <Stack gap={4}>
      {catalog.error ? (
        <Notice tone="danger" role="alert">
          Models cannot be read: {catalog.error}
        </Notice>
      ) : null}
      {problems.map((problem) => (
        <Notice key={problem.providerId} tone="warning">
          <Stack gap={2} align="start">
            {keyHeadline(problem)}.
            <Button
              variant="outline"
              onClick={() =>
                navigate({ page: "models", tab: "providers", id: providerSelectionId("provider", problem.providerId) })
              }
            >
              Open {problem.name} settings
            </Button>
          </Stack>
        </Notice>
      ))}
      {unlisted.map((provider) => (
        <Notice key={provider.providerId} tone="warning">
          <Stack gap={2} align="start">
            {unlistedHeadline(provider)}.
            <Button
              variant="outline"
              onClick={() =>
                navigate({ page: "models", tab: "providers", id: providerSelectionId("provider", provider.providerId) })
              }
            >
              Open {provider.name} settings
            </Button>
          </Stack>
        </Notice>
      ))}
      <Button variant="primary" size="lg" align="center" fullWidth icon={<PlusIcon />} onClick={() => setDialog("provider")}>
        Add a provider key
      </Button>
      <Button variant="outline" size="lg" align="center" fullWidth onClick={() => setDialog("local")}>
        Use a local model
      </Button>
      <Button variant="ghost" align="center" fullWidth icon={<RefreshIcon />} onClick={recheck}>
        Check again
      </Button>
      <AddProviderWizard
        open={dialog === "provider"}
        onClose={close}
        onDone={() => catalog.reload()}
        runtimesNotice={catalog.runtimesError?.message ?? null}
      />
      <Dialog open={dialog === "local"} title="Local models" size="lg" onClose={close}>
        {dialog === "local" ? <LocalModelsPanel /> : null}
      </Dialog>
    </Stack>
  );
}
