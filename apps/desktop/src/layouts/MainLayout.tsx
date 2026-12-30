import { useMemo, useRef, useState, type ReactNode } from "react";
import { PanelLeftIcon, PanelRightIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { ShellFrame, ShellHeader } from "@aidex/ui/shell";
import { commands, panelTabs } from "../app/features";
import { useAppearance } from "../app/providers/appearance";
import { useNavigation } from "../app/providers/navigation";
import { useThreads } from "../app/providers/threads";
import { Palette } from "../features/palette/Palette";
import { useCommandKeys, useCommandLabel } from "../hooks/useKeybindings";
import { viewOf } from "../lib/places";
import type { CommandId } from "../lib/shortcuts";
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
  const { route, navigate, leaveSettings, setPanel } = useNavigation();
  const { appearance, ready, unsupported, update } = useAppearance();
  const { setFold } = useThreads();
  const [searching, setSearching] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const newThreadRef = useRef<HTMLButtonElement>(null);
  const contentRef = useRef<HTMLElement>(null);
  const view = viewOf(route);

  const sidebar = useSidebarRegion(appearance.sidebar_width, appearance.sidebar_auto_collapse);
  const panel = usePanelRegion(view === "thread" && panelTabs.length > 0, sidebar.docked && sidebar.open ? sidebar.width : 0);
  // The sidebar was opened to show something, so the page change behind it leaves it open.
  const revealing = useRef(false);
  useArrival(contentRef, sidebar.covers || panel.covers, (sameScreen) => {
    if (revealing.current) revealing.current = false;
    else sidebar.arrived();
    if (!sameScreen) panel.arrived();
  });

  const shell = useMemo<Shell>(() => ({ navigate, startNewSession: onNewSession, newThreadRef }), [navigate, onNewSession]);
  // What each command does here; the keys run these and the palette offers them.
  const handlers: Partial<Record<CommandId, () => void>> = {
    ...Object.fromEntries(commands.map(({ id, run }) => [id, () => run(shell)])),
    search: () => setSearching(true),
    providers: () => navigate({ page: "models", tab: "providers" }),
    settings: () => view !== "settings" && navigate({ page: "settings" }),
    sidebar: sidebar.toggleByKey,
    panel: panel.exists ? panel.toggleByKey : undefined,
  };
  useCommandKeys(handlers);
  const keyLabel = useCommandLabel();
  const showSpace = (id: string) => {
    // The settings have a sidebar of their own, without the spaces.
    if (view === "settings") {
      revealing.current = true;
      leaveSettings();
    }
    setFold(id, true);
    sidebar.setOpen(true);
  };

  const hideButton = (
    <IconButton
      ref={sidebar.hideRef}
      size="sm"
      label="Hide sidebar"
      icon={<PanelLeftIcon />}
      shortcut={keyLabel("sidebar")}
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
                  newThread: keyLabel("new-thread"),
                  search: keyLabel("search"),
                  settings: keyLabel("settings"),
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
                  <ThreadPanel ref={panel.ref} onClose={() => setPanel({ open: false })} closeShortcut={keyLabel("panel")} />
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
                  shortcut={keyLabel("sidebar")}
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
                  shortcut={keyLabel("panel")}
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
      <Palette
        open={searching}
        onClose={() => setSearching(false)}
        inputRef={searchRef}
        // The palette is still on screen as its pick runs, so these two do not wait for it to be gone.
        handlers={{
          ...handlers,
          panel: panel.exists ? panel.toggle : undefined,
          sidebar: () => sidebar.setOpen(!sidebar.open),
        }}
        onShowSpace={showSpace}
      />
    </ShellContext.Provider>
  );
}
