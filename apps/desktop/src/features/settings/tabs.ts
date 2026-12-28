import type { ComponentType } from "react";
import { HardDriveIcon, KeyboardIcon, PaletteIcon, RefreshIcon, StethoscopeIcon, type IconProps } from "@aidex/ui/icons";
import type { PageTab } from "../../lib/routes";

export type SettingsTab = PageTab<"settings">;

/** Sections of the settings, in the order of the settings navigation. */
export const settingsTabs: readonly { value: SettingsTab; label: string; Icon: ComponentType<IconProps> }[] = [
  { value: "appearance", label: "Appearance", Icon: PaletteIcon },
  { value: "shortcuts", label: "Shortcuts", Icon: KeyboardIcon },
  { value: "drive", label: "Drive and storage", Icon: HardDriveIcon },
  { value: "updates", label: "Updates", Icon: RefreshIcon },
  { value: "diagnostics", label: "Diagnostics", Icon: StethoscopeIcon },
];
