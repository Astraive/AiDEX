import { PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { useNavigation } from "../../app/providers/navigation";
import { tabOf } from "../../lib/routes";
import { LocalModelsPanel } from "./LocalModelsPanel";
import { ProvidersPanel } from "./ProvidersPanel";

/** Providers and agent runtimes, or the models on the drive; the settings navigation picks one. */
export function ModelCenterPage() {
  const { route } = useNavigation();
  const local = tabOf(route, "models") === "local";
  return (
    <PageFrame width="wide">
      <PageHeader
        title={local ? "Local models" : "Providers"}
        description={
          local
            ? "Models that run on this computer from the drive."
            : "Where models come from: accounts, API keys and agent runtimes."
        }
      />
      {local ? <LocalModelsPanel /> : <ProvidersPanel />}
    </PageFrame>
  );
}
