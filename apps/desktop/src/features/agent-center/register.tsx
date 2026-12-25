import { BotIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { AgentCenterPage } from "./AgentCenterPage";
import { AgentConfigPage } from "./AgentConfigPage";

export const register: Register = () => ({
  pages: { agents: AgentCenterPage, "agent-config": AgentConfigPage },
  settings: [
    {
      id: "agents",
      group: "Agents and models",
      label: "Agents",
      Icon: BotIcon,
      route: { page: "agents" },
      covers: ({ page }) => page === "agent-config",
    },
  ],
});
