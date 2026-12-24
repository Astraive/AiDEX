import type { Register } from "../../app/feature";
import { SecurityPage } from "./SecurityPage";
import { securityTabs } from "./tabs";

export const register: Register = () => ({
  pages: { security: SecurityPage },
  settings: securityTabs.map(({ value, label, Icon }) => ({
    id: `security-${value}`,
    group: "Security",
    label,
    Icon,
    route: { page: "security", tab: value },
  })),
});
