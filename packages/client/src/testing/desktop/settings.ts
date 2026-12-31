import {
  APPEARANCE_DEFAULTS,
  type Appearance,
  type AppPreferences,
  type ModelPreferences,
} from "../../dto/preferences";
import type { SettingsMethods } from "../../methods/settings";
import type { Handlers } from "../handlers";
import { whileUnlocked, type DesktopState } from "./state";

const RULES_KEY = "aidex-mock-keybindings";

export function settingsHandlers(state: DesktopState): Handlers<SettingsMethods> {
  let settings: AppPreferences = {
    accent: "#1a8cff",
    theme: state.theme,
    density: "comfortable",
    reduce_motion: false,
    keyboard_hints: true,
    model_id: state.empty ? "" : "anthropic/claude-sonnet",
    workspace_id: state.empty ? "" : "wsp_01FINAPP",
    permission_mode: state.empty ? null : "supervised",
    instructions: "",
    fallback_model: null,
    max_steps: 16,
    max_tokens: 4096,
    shortcuts: {
      new_session: "Mod+k",
      search: "Mod+p",
      toggle_sidebar: "Mod+b",
      providers: "Mod+Shift+p",
    },
  };
  // The shortcut rules outlive a reload of the page, as they outlive a restart of the app on a drive.
  const storage = typeof sessionStorage === "undefined" ? undefined : sessionStorage;
  let appearance: Appearance = {
    ...APPEARANCE_DEFAULTS,
    keybindings: JSON.parse(storage?.getItem(RULES_KEY) ?? "[]"),
  };
  let models: ModelPreferences = {
    favorite_models: state.empty ? [] : ["anthropic/claude-sonnet"],
    hidden_models: [],
  };

  return whileUnlocked<Handlers<SettingsMethods>>(state, {
    "settings.get": () => settings,
    "settings.set": ({ patch }) => (settings = { ...settings, ...patch }),
    "appearance.get": () => appearance,
    "appearance.set": (patch) => {
      appearance = { ...appearance, ...patch };
      if (patch.keybindings) storage?.setItem(RULES_KEY, JSON.stringify(patch.keybindings));
      return appearance;
    },
    "model.preferences.get": () => models,
    "model.preferences.set": (patch) => (models = { ...models, ...patch }),
  });
}
