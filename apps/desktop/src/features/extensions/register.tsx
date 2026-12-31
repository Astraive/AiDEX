import { GridIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { ExtensionsPage } from "./ExtensionsPage";

const plugins = { id: "plugins" as const, label: "Plugins", Icon: GridIcon };

export const register: Register = () => ({
  pages: { extensions: ExtensionsPage },
  sidebar: [{ ...plugins, route: { page: "extensions" } }],
  commands: [{ ...plugins, run: ({ navigate }) => navigate({ page: "extensions" }) }],
});
