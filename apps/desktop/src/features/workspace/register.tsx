import { FolderIcon, PlusCircleIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { ProjectsGroup } from "../../layouts/sidebar/ProjectsGroup";
import { CreateWorkspacePage } from "./CreateWorkspacePage";
import { LiveWorkspacePage } from "./LiveWorkspacePage";
import { WorkspacesPage } from "./WorkspacesPage";

export const register: Register = () => ({
  pages: { workspaces: WorkspacesPage, workspace: LiveWorkspacePage, "workspace-create": CreateWorkspacePage },
  SidebarGroup: ProjectsGroup,
  commands: [
    { id: "projects", label: "All projects", Icon: FolderIcon, run: ({ navigate }) => navigate({ page: "workspaces" }) },
    {
      id: "add-project",
      label: "Add project",
      Icon: PlusCircleIcon,
      run: ({ navigate }) => navigate({ page: "workspace-create" }),
    },
  ],
});
