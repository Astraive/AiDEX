import type { ReactNode } from "react";
import { PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { useNavigation } from "../../app/providers/navigation";
import { tabOf } from "../../lib/routes";
import { AppearancePanel } from "./AppearancePanel";
import { DiagnosticsPanel } from "./DiagnosticsPanel";
import { DrivePanel } from "./DrivePanel";
import { ShortcutsPanel } from "../palette/ShortcutsPanel";
import { settingsTabs, type SettingsTab } from "./tabs";
import { UpdatesPanel } from "./UpdatesPanel";

const panels: Record<SettingsTab, () => ReactNode> = {
  appearance: () => <AppearancePanel />,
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
