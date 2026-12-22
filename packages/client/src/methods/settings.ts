import type { AppPreferences, Appearance, AppearancePatch, ModelPreferences } from "../dto/preferences";

/** Saved preferences: app settings, appearance, and model picker choices. */
export type SettingsMethods = {
  "settings.get": { params: undefined; result: AppPreferences };
  "model.preferences.get": { params: undefined; result: ModelPreferences };
  "model.preferences.set": {
    params: Partial<ModelPreferences>;
    result: ModelPreferences;
  };
  "settings.set": {
    params: { patch: Partial<AppPreferences> };
    result: AppPreferences;
  };
  "appearance.get": { params: undefined; result: Appearance };
  "appearance.set": { params: AppearancePatch; result: Appearance };
};
