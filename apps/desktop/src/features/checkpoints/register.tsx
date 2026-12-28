import type { Register } from "../../app/feature";
import { CheckpointsPanel } from "./CheckpointsPanel";

export const register: Register = () => ({
  panelTabs: [{ id: "changes", label: "Changes", Panel: CheckpointsPanel }],
});
