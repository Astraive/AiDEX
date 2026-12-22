import type {
  FileContent,
  FileReadParams,
  FileSearch,
  FileSearchParams,
  FileTree,
  FileTreeParams,
} from "../dto/files";
import type { GitLog, GitLogParams, GitStatus } from "../dto/git";
import type { HostProfile } from "../dto/host";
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
  "workspace.files.tree": { params: FileTreeParams; result: FileTree };
  "workspace.files.read": { params: FileReadParams; result: FileContent };
  "workspace.files.search": { params: FileSearchParams; result: FileSearch };
  "workspace.git.status": { params: { workspace_id?: string }; result: GitStatus };
  "workspace.git.log": { params: GitLogParams; result: GitLog };
  /** Facts about this computer; the same for every project. */
  "workspace.environment": { params: undefined; result: HostProfile };
};
