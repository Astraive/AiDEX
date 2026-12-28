import { useMemo, useRef, useState, type ReactNode } from "react";
import { PanelLeftIcon, PanelRightIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { ShellFrame, ShellHeader } from "@aidex/ui/shell";
import { panelTabs } from "../app/features";
import { useAppearance } from "../app/providers/appearance";
import { useNavigation } from "../app/providers/navigation";
import { usePreferences } from "../app/providers/preferences";
import { useKeyChord } from "../hooks/useKeyChord";
import { useModifierKeyLabel } from "../hooks/useModifierKeyLabel";
import { formatKeyChord } from "../lib/keyChord";
import { viewOf } from "../lib/places";
import {
  DEFAULT_NEW_SESSION_SHORTCUT,
  DEFAULT_PROVIDERS_SHORTCUT,
  DEFAULT_SEARCH_SHORTCUT,
  DEFAULT_TOGGLE_SIDEBAR_SHORTCUT,
  PANEL_SHORTCUT,
  SETTINGS_SHORTCUT,
} from "../lib/shortcuts";
import { QuickSearch } from "./QuickSearch";
import { ShellContext, type Shell } from "./shell";
import { MainSidebar } from "./sidebar/MainSidebar";
import { SettingsSidebar } from "./sidebar/SettingsSidebar";
import { ThreadPanel } from "./ThreadPanel";
import { useArrival } from "./useArrival";
import { useCrumbs } from "./useCrumbs";
import { usePanelRegion } from "./usePanelRegion";
import { useSidebarRegion } from "./useSidebarRegion";

type Props = {
  onNewSession: (projectId?: string) => void;
  children: ReactNode;
};

/** The window: one sidebar, the page with its header, and beside a thread the panel. */
export function MainLayout({ onNewSession, children }: Props) {
  const { route, navigate, setPanel } = useNavigation();
  const { settings } = usePreferences();
  const { appearance, ready, unsupported, update } = useAppearance();
  const modifier = useModifierKeyLabel();
  const [searching, setSearching] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const newThreadRef = useRef<HTMLButtonElement>(null);
  const contentRef = useRef<HTMLElement>(null);
  const view = viewOf(route);

  const sidebar = useSidebarRegion(appearance.sidebar_width, appearance.sidebar_auto_collapse);
  const panel = usePanelRegion(view === "thread" && panelTabs.length > 0, sidebar.docked && sidebar.open ? sidebar.width : 0);
  useArrival(contentRef, sidebar.covers || panel.covers, (sameScreen) => {
    sidebar.arrived();
    if (!sameScreen) panel.arrived();
  });

  const chords = {
    newThread: settings.shortcuts?.new_session || DEFAULT_NEW_SESSION_SHORTCUT,
    search: settings.shortcuts?.search || DEFAULT_SEARCH_SHORTCUT,
    sidebar: settings.shortcuts?.toggle_sidebar || DEFAULT_TOGGLE_SIDEBAR_SHORTCUT,
    providers: settings.shortcuts?.providers || DEFAULT_PROVIDERS_SHORTCUT,
    panel: PANEL_SHORTCUT,
    settings: SETTINGS_SHORTCUT,
  };
  const label = (chord: string) => formatKeyChord(chord, modifier);
  useKeyChord(chords.newThread, onNewSession);
  useKeyChord(chords.search, () => setSearching(true));
  useKeyChord(chords.providers, () => navigate({ page: "models", tab: "providers" }));
  useKeyChord(chords.settings, () => view !== "settings" && navigate({ page: "settings" }));
  useKeyChord(chords.sidebar, sidebar.toggleByKey);
  useKeyChord(chords.panel, panel.toggleByKey, { enabled: panel.exists });

  const shell = useMemo<Shell>(() => ({ navigate, startNewSession: onNewSession, newThreadRef }), [navigate, onNewSession]);
  const hideButton = (
    <IconButton
      ref={sidebar.hideRef}
      size="sm"
      label="Hide sidebar"
      icon={<PanelLeftIcon />}
      shortcut={label(chords.sidebar)}
      onClick={() => sidebar.setOpen(false)}
    />
  );
  // An older Core cannot save the width, so the separator only shows once it can be.
  const resizable = ready && !unsupported;

  return (
    <ShellContext.Provider value={shell}>
      <ShellFrame
        contentRef={contentRef}
        sidebar={{
          content:
            view === "settings" ? (
              <SettingsSidebar hideButton={hideButton} />
            ) : (
              <MainSidebar
                hideButton={hideButton}
                onSearch={() => setSearching(true)}
                shortcuts={{
                  newThread: label(chords.newThread),
                  search: label(chords.search),
                  settings: label(chords.settings),
                }}
              />
            ),
          mode: sidebar.docked ? "docked" : "floating",
          open: sidebar.open,
          onOpenChange: sidebar.setOpen,
          width: sidebar.width,
          onResizeEnd: resizable ? (width) => void update({ sidebar_width: width }) : undefined,
          onResetWidth: resizable ? () => void update({ sidebar_width: null }) : undefined,
          toggleRef: sidebar.showRef,
        }}
        panel={
          panel.exists
            ? {
                content: (
                  <ThreadPanel ref={panel.ref} onClose={() => setPanel({ open: false })} closeShortcut={label(chords.panel)} />
                ),
                mode: panel.docked ? "docked" : "floating",
                open: panel.open,
                expanded: panel.expanded,
                onOpenChange: (open) => setPanel({ open }),
                width: panel.width,
                onResizeEnd: panel.setWidth,
                onResetWidth: () => panel.setWidth(undefined),
                toggleRef: panel.returnRef,
              }
            : undefined
        }
        header={
          <ShellHeader
            start={
              sidebar.open && sidebar.docked ? null : (
                <IconButton
                  ref={sidebar.showRef}
                  size="sm"
                  label="Show sidebar"
                  icon={<PanelLeftIcon />}
                  shortcut={label(chords.sidebar)}
                  aria-expanded={sidebar.docked ? undefined : sidebar.open}
                  onClick={() => sidebar.setOpen(true)}
                />
              )
            }
            crumbs={useCrumbs()}
            actions={
              panel.exists ? (
                <IconButton
                  ref={panel.toggleRef}
                  size="sm"
                  label="Panel"
                  icon={<PanelRightIcon />}
                  shortcut={label(chords.panel)}
                  selected={panel.open}
                  aria-expanded={panel.open}
                  onClick={panel.toggle}
                />
              ) : null
            }
          />
        }
      >
        {children}
      </ShellFrame>
      <QuickSearch open={searching} onClose={() => setSearching(false)} inputRef={searchRef} />
    </ShellContext.Provider>
  );
}
