import type { SelectedWorkspace, Workspace, WorkspaceList } from "../dto/workspace";

/** Projects on this computer or the drive. */
export type WorkspaceMethods = {
  "workspace.add": {
    params: { path: string; name?: string };
    result: Workspace;
  };
  "workspace.create_drive": { params: { name: string }; result: Workspace };
  "workspace.select": { params: { id_or_name: string }; result: Workspace };
  "workspace.get": { params: { id: string }; result: Workspace };
  "workspace.remove": {
    params: { id: string; delete_data: boolean };
    result: { workspace: Workspace; deleted_data: boolean };
  };
  "workspace.list": { params: undefined; result: WorkspaceList };
  "workspace.selected": { params: undefined; result: SelectedWorkspace };
};
