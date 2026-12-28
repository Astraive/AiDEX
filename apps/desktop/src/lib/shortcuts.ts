// Client-side shortcut constants. `AppPreferences.shortcuts` must not gain new actions (an older
// daemon would reject the stored blob), so shortcuts without a preference key live here.

/** Opens or closes the conversation model picker. */
export const MODEL_PICKER_SHORTCUT = "Mod+Shift+M";
/** Opens or closes the panel beside the thread. */
export const PANEL_SHORTCUT = "Mod+Alt+B";
export const SETTINGS_SHORTCUT = "Mod+,";
/** Defaults used when `AppPreferences.shortcuts` has no binding for an action. */
export const DEFAULT_PROVIDERS_SHORTCUT = "Mod+Shift+p";
export const DEFAULT_NEW_SESSION_SHORTCUT = "Mod+k";
export const DEFAULT_SEARCH_SHORTCUT = "Mod+p";
export const DEFAULT_TOGGLE_SIDEBAR_SHORTCUT = "Mod+b";
