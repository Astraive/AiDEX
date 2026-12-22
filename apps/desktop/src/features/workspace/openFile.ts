/** Lines read per page of the file preview. */
export const FILE_PAGE_LINES = 200;

/** The file shown in the Files tab and the first line read: one value, so a new file never keeps the last one's line. */
export type OpenFile = { path: string; line: number };

/** Opens `path` at `line`, from the start unless the caller asks for a place in it. */
export function openFileAt(path: string, line = 1): OpenFile {
  return { path, line: Math.max(1, line) };
}

/** `workspace.files.read` params for the open file. */
export function fileReadParams(workspaceId: string, file: OpenFile | null) {
  return {
    workspace_id: workspaceId,
    path: file?.path ?? "",
    start_line: file?.line ?? 1,
    max_lines: FILE_PAGE_LINES,
    max_bytes: 262144,
  };
}
