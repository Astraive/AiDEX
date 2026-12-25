import type { Register } from "../../app/feature";
import { SecurityPage } from "./SecurityPage";
import { securityTabs } from "./tabs";
import { usePendingApprovals } from "./usePendingApprovals";

export const register: Register = () => ({
  pages: { security: SecurityPage },
  settings: securityTabs.map(({ value, label, Icon }) => ({
    id: `security-${value}`,
    group: "Security",
    label,
    Icon,
    route: { page: "security", tab: value },
    useWaiting: value === "approvals" ? usePendingApprovals : undefined,
  })),
});
