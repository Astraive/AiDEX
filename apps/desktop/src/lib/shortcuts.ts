// The commands a key can be bound to. The list is closed: a saved rule that names anything else does
// nothing, so a key can never approve a request, touch the vault or delete something. Each command
// only opens or shows something. `AppPreferences.shortcuts` must not gain new actions (an older
// daemon would reject the stored blob), so the user's own keys are saved with the appearance.
import type { AppPreferences, KeybindingWhen } from "@aidex/client/dto/preferences";

export type CommandId =
  | "search"
  | "new-thread"
  | "sidebar"
  | "panel"
  | "model-picker"
  | "settings"
  | "providers"
  | "all-threads"
  | "projects"
  | "add-project"
  | "spaces"
  | "new-space"
  | "plugins";

export type KeyCommand = {
  id: CommandId;
  label: string;
  /** Chord such as "Mod+Shift+p"; `Mod` is ⌘ on Apple platforms and Ctrl elsewhere. */
  defaultKey?: string;
  /** Where the default key applies. */
  when?: KeybindingWhen;
  /**
   * A key of `AppPreferences.shortcuts`, which may hold the user's own chord from before rules could
   * be saved. `shipped` is what every drive had saved without the user choosing it.
   */
  preference?: { action: keyof AppPreferences["shortcuts"] & string; shipped: string };
};

export const keyCommands: readonly KeyCommand[] = [
  { id: "search", label: "Search and commands", defaultKey: "Mod+k", preference: { action: "search", shipped: "Mod+p" } },
  { id: "new-thread", label: "New thread", defaultKey: "Mod+n", preference: { action: "new_session", shipped: "Mod+k" } },
  { id: "model-picker", label: "Choose a model", defaultKey: "Mod+Shift+m", when: "in_thread" },
  { id: "providers", label: "Open models and providers", defaultKey: "Mod+Shift+p", preference: { action: "providers", shipped: "Mod+Shift+p" } },
  { id: "sidebar", label: "Toggle sidebar", defaultKey: "Mod+b", preference: { action: "toggle_sidebar", shipped: "Mod+b" } },
  { id: "panel", label: "Toggle the panel beside the thread", defaultKey: "Mod+Alt+b", when: "in_thread" },
  { id: "settings", label: "Open settings", defaultKey: "Mod+," },
  { id: "all-threads", label: "All threads" },
  { id: "projects", label: "All projects" },
  { id: "add-project", label: "Add project" },
  { id: "spaces", label: "All spaces" },
  { id: "new-space", label: "New space" },
  { id: "plugins", label: "Plugins" },
];
