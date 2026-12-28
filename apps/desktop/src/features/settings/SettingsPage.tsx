import type { ReactNode } from "react";
import { AsyncView, PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { useNavigation } from "../../app/providers/navigation";
import { usePreferences } from "../../app/providers/preferences";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { tabOf } from "../../lib/routes";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { AppearancePanel } from "./AppearancePanel";
import { DiagnosticsPanel } from "./DiagnosticsPanel";
import { DrivePanel } from "./DrivePanel";
import { ShortcutsPanel } from "./ShortcutsPanel";
import { settingsTabs, type SettingsTab } from "./tabs";
import { UpdatesPanel } from "./UpdatesPanel";

const panels: Record<SettingsTab, () => ReactNode> = {
  appearance: () => <SavedAppearance />,
  shortcuts: () => <ShortcutsPanel />,
  updates: () => <UpdatesPanel />,
  diagnostics: () => <DiagnosticsPanel />,
  drive: () => <DrivePanel />,
};

/** One section of the settings that belong to the app and the drive; the settings navigation picks it. */
export function SettingsPage() {
  const { route } = useNavigation();
  const tab = tabOf(route, "settings");
  return (
    <PageFrame width="default">
      <PageHeader title={settingsTabs.find(({ value }) => value === tab)?.label} />
      {panels[tab]()}
    </PageFrame>
  );
}

/** The appearance is saved on the drive, so its rows wait for the saved settings. */
function SavedAppearance() {
  const { loaded, error } = usePreferences();
  const { daemonRunning, loading } = useAidexStatus();
  return (
    <AsyncView
      data={loaded ? true : undefined}
      error={loaded ? null : error}
      offline={!daemonRunning && !loading}
      offlineView={<CoreStatusNotice requires="daemon" />}
      empty={null}
    >
      {() => <AppearancePanel />}
    </AsyncView>
  );
}
