import type { Register } from "../../app/feature";
import { SettingsPage } from "./SettingsPage";
import { settingsTabs } from "./tabs";

export const register: Register = () => ({
  pages: { settings: SettingsPage },
  settings: settingsTabs.map(({ value, label, Icon }) => ({
    id: value,
    group: "General",
    label,
    Icon,
    route: { page: "settings", tab: value },
  })),
});
