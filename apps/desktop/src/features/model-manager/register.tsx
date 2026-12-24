import { BoxIcon, CloudIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { ModelCenterPage } from "./ModelCenterPage";
import { ModelDetailsPage } from "./ModelDetailsPage";

export const register: Register = () => ({
  pages: { models: ModelCenterPage, model: ModelDetailsPage },
  settings: [
    {
      id: "providers",
      group: "Agents and models",
      label: "Providers",
      Icon: CloudIcon,
      route: { page: "models", tab: "providers" },
    },
    {
      id: "local-models",
      group: "Agents and models",
      label: "Local models",
      Icon: BoxIcon,
      route: { page: "models", tab: "local" },
      pages: ["model"],
    },
  ],
});
