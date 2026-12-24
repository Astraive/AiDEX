import type { ReactNode } from "react";
import { ArrowLeftIcon } from "@aidex/ui/icons";
import { ShellSidebar, SidebarGroup, SidebarLink, SidebarTitle } from "@aidex/ui/shell";
import { settingsGroups } from "../../app/features";
import { useNavigation } from "../../app/providers/navigation";
import { isEntryActive } from "./entries";

/** Takes the place of the main sidebar while the settings are open. */
export function SettingsSidebar({ hideButton }: { hideButton: ReactNode }) {
  const { route, replace, leaveSettings } = useNavigation();
  return (
    <ShellSidebar
      label="Settings"
      header={
        <SidebarTitle actions={hideButton}>
          <SidebarGroup label="Leave the settings">
            <SidebarLink label="Back to AiDEX" icon={<ArrowLeftIcon />} onSelect={leaveSettings} />
          </SidebarGroup>
        </SidebarTitle>
      }
    >
      {[...settingsGroups].map(([group, sections]) => (
        <SidebarGroup key={group} title={group}>
          {sections.map((section) => (
            <SidebarLink
              key={section.id}
              label={section.label}
              icon={<section.Icon />}
              active={isEntryActive(section, route)}
              onSelect={() => replace(section.route)}
            />
          ))}
        </SidebarGroup>
      ))}
    </ShellSidebar>
  );
}
