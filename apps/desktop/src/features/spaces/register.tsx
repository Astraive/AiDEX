import { LayersIcon, PlusCircleIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { SpacesGroup } from "../../layouts/sidebar/SpacesGroup";
import { CreateSpacePage } from "./CreateSpacePage";
import { SpacePage } from "./SpacePage";
import { SpacesPage } from "./SpacesPage";

export const register: Register = () => ({
  pages: { spaces: SpacesPage, space: SpacePage, "space-create": CreateSpacePage },
  SidebarGroup: SpacesGroup,
  commands: [
    { id: "spaces", label: "All spaces", Icon: LayersIcon, run: ({ navigate }) => navigate({ page: "spaces" }) },
    { id: "new-space", label: "New space", Icon: PlusCircleIcon, run: ({ navigate }) => navigate({ page: "space-create" }) },
  ],
});
