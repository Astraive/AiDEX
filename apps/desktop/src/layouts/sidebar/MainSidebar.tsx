import type { ReactNode } from "react";
import { PlusIcon, SearchIcon } from "@aidex/ui/icons";
import { Brand, ShellSidebar, SidebarGroup, SidebarLink, SidebarTitle } from "@aidex/ui/shell";
import { sidebarEntries, sidebarGroups } from "../../app/features";
import { useNavigation } from "../../app/providers/navigation";
import { useShell } from "../shell";
import { DriveFooter } from "./DriveFooter";
import { isEntryActive } from "./entries";
import { ThreadDragProvider } from "./threadDrag";

type Props = {
  hideButton: ReactNode;
  onSearch: () => void;
  /** Chords as labels, e.g. "Ctrl+K". */
  shortcuts: { newThread?: string; search?: string; settings?: string };
};

/** The way to everything: threads by where they belong, and the pages features registered. */
export function MainSidebar({ hideButton, onSearch, shortcuts }: Props) {
  const { route, navigate } = useNavigation();
  const { startNewSession, newThreadRef } = useShell();
  return (
    <ShellSidebar
      label="Main navigation"
      header={
        <>
          <SidebarTitle actions={hideButton}>
            <Brand size="md" />
          </SidebarTitle>
          <SidebarGroup label="Start">
            <SidebarLink
              ref={newThreadRef}
              label="New thread"
              icon={<PlusIcon />}
              shortcut={shortcuts.newThread}
              active={!route.id && (route.page === "chat" || route.page === "agent")}
              onSelect={() => startNewSession()}
            />
            <SidebarLink label="Search" icon={<SearchIcon />} shortcut={shortcuts.search} onSelect={onSearch} />
            {sidebarEntries.map((entry) => (
              <SidebarLink
                key={entry.id}
                label={entry.label}
                icon={<entry.Icon />}
                active={isEntryActive(entry, route)}
                onSelect={() => navigate(entry.route)}
              />
            ))}
          </SidebarGroup>
        </>
      }
      footer={<DriveFooter settingsShortcut={shortcuts.settings} />}
    >
      <ThreadDragProvider>
        {sidebarGroups.map((Group, index) => (
          <Group key={index} />
        ))}
      </ThreadDragProvider>
    </ShellSidebar>
  );
}
