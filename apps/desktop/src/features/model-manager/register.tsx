import { BoxIcon, CloudIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { isFromLocalModels } from "./modelRoute";
import { ModelCenterPage } from "./ModelCenterPage";
import { ModelDetailsPage } from "./ModelDetailsPage";

export const register: Register = () => ({
  pages: { models: ModelCenterPage, model: ModelDetailsPage },
  settings: [
    {
      id: "providers",
      group: "Agents and models",
      label: "Models and providers",
      Icon: CloudIcon,
      route: { page: "models", tab: "providers" },
      covers: (route) => route.page === "model" && !isFromLocalModels(route),
    },
    {
      id: "local-models",
      group: "Agents and models",
      label: "Local models",
      Icon: BoxIcon,
      route: { page: "models", tab: "local" },
      covers: isFromLocalModels,
    },
  ],
});
