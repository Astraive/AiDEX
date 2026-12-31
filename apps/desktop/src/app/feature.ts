import type { ComponentType } from "react";
import type { IconProps } from "@aidex/ui/icons";
import type { ShownPageId } from "../lib/places";
import type { Route } from "../lib/routes";
import type { CommandId } from "../lib/shortcuts";
import type { Shell } from "../layouts/shell";

/** What a row or a command looks like. */
type Named = {
  /** Unique within its list. */
  id: string;
  label: string;
  Icon: ComponentType<IconProps>;
};

/** A row under Search that opens a page. */
export type SidebarEntry = Named & {
  route: Route;
  /** Whether the row also stands for `route`, e.g. the details of something listed on its page. */
  covers?: (route: Route) => boolean;
};

/** A section of the settings with a row in the settings navigation. */
export type SettingsSection = SidebarEntry & {
  /** The heading it is listed under; sections of several features can share one. */
  group: string;
  /** A hook: how many things there wait for the user, shown at the end of the row. */
  useWaiting?: () => number | undefined;
};

/** A tab of the panel beside the thread. */
export type PanelTab = {
  /** What `navigationState` keeps and `resolveRoute` asks for. */
  id: string;
  label: string;
  /** Shown only for a saved thread. */
  Panel: ComponentType<{ threadId: string }>;
};

/** An action the palette offers. Its id is listed in `lib/shortcuts.ts`, with its label and default key. */
export type Command = Named & { id: CommandId; run: (shell: Shell) => void };

/**
 * What a feature adds to the shell. Whatever it leaves out does not exist in the interface; nothing is
 * announced before it works.
 */
export type Feature = {
  pages?: Partial<Record<ShownPageId, ComponentType>>;
  sidebar?: readonly SidebarEntry[];
  /** A titled list in the scrolling part of the sidebar. */
  SidebarGroup?: ComponentType;
  panelTabs?: readonly PanelTab[];
  settings?: readonly SettingsSection[];
  commands?: readonly Command[];
};

/** `null` while the feature has nothing to show. */
export type Register = () => Feature | null;
