import type { Register } from "../../app/feature";
import { RunPanel } from "./RunPanel";

export const register: Register = () => ({
  panelTabs: [{ id: "plan", label: "Plan and tasks", Panel: RunPanel }],
});
