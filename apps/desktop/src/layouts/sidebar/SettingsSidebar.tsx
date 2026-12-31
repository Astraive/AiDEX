import type { ReactNode } from "react";
import { ArrowLeftIcon } from "@aidex/ui/icons";
import { ShellSidebar, SidebarGroup, SidebarLink, SidebarTitle } from "@aidex/ui/shell";
import type { SettingsSection } from "../../app/feature";
import { settingsGroups } from "../../app/features";
import { useNavigation } from "../../app/providers/navigation";
import { useSettingsSearch } from "../../features/settings/SettingsSearch";
import { isEntryActive } from "./entries";

/** Takes the place of the main sidebar while the settings are open. */
export function SettingsSidebar({ hideButton }: { hideButton: ReactNode }) {
  const { leaveSettings } = useNavigation();
  const search = useSettingsSearch();
  return (
    <ShellSidebar
      label="Settings"
      header={
        <>
          <SidebarTitle actions={hideButton}>
            <SidebarGroup label="Leave the settings">
              <SidebarLink label="Back to AiDEX" icon={<ArrowLeftIcon />} onSelect={leaveSettings} />
            </SidebarGroup>
          </SidebarTitle>
          {search.field}
        </>
      }
    >
      {search.results ??
        [...settingsGroups].map(([group, sections]) => (
          <SidebarGroup key={group} title={group}>
            {sections.map((section) => (
              <SectionLink key={section.id} section={section} />
            ))}
          </SidebarGroup>
        ))}
    </ShellSidebar>
  );
}

const nothing = () => undefined;

function SectionLink({ section }: { section: SettingsSection }) {
  const { route, replace } = useNavigation();
  // Registered once and for good, so a row always calls the same hook.
  const { label, Icon, useWaiting = nothing } = section;
  return (
    <SidebarLink
      label={label}
      icon={<Icon />}
      active={isEntryActive(section, route)}
      count={useWaiting()}
      countLabel="waiting"
      onSelect={() => replace(section.route)}
    />
  );
}
