import { PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { useNavigation } from "../../app/providers/navigation";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { tabOf } from "../../lib/routes";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LocalModelsPanel } from "./LocalModelsPanel";
import { ProvidersPanel } from "./ProvidersPanel";

/** Providers and agent runtimes, or the models on the drive; the settings navigation picks one. */
export function ModelCenterPage() {
  const { route } = useNavigation();
  const local = tabOf(route, "models") === "local";
  const { daemonRunning, loading } = useAidexStatus();
  return (
    <PageFrame width="wide">
      <PageHeader
        title={local ? "Local models" : "Models and providers"}
        description={
          local
            ? "Models that run on this computer from the drive."
            : "Where models come from: accounts, API keys and agent runtimes."
        }
      />
      {!daemonRunning && !loading ? (
        // One notice instead of one for every list that cannot be read.
        <CoreStatusNotice requires="daemon" />
      ) : local ? (
        <LocalModelsPanel />
      ) : (
        <ProvidersPanel />
      )}
    </PageFrame>
  );
}
