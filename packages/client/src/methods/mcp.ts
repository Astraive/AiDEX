import type {
  McpImportResult,
  McpLogsResult,
  McpServer,
  McpServerList,
  McpServerSpec,
  McpToolsResult,
} from "../dto/mcp";

/** MCP servers and their tools. */
export type McpMethods = {
  "mcp.list": { params: { workspace_id?: string } | undefined; result: McpServerList };
  "mcp.add": { params: McpServerSpec; result: McpServer };
  /** Stops a running server so its next start uses the new configuration. */
  "mcp.update": { params: McpServerSpec; result: McpServer };
  "mcp.remove": { params: { id: string }; result: { removed: boolean } };
  "mcp.set_enabled": { params: { id: string; enabled: boolean }; result: McpServer };
  "mcp.start": { params: { id: string }; result: McpServer };
  "mcp.stop": { params: { id: string }; result: McpServer };
  "mcp.restart": { params: { id: string }; result: McpServer };
  "mcp.tools": { params: { id: string }; result: McpToolsResult };
  "mcp.logs": { params: { id: string; limit?: number }; result: McpLogsResult };
  /** Saves each valid `.mcp.json` entry of the workspace as a DISABLED server (`dry_run` previews). */
  "mcp.import": {
    params: { workspace_id?: string; dry_run?: boolean } | undefined;
    result: McpImportResult;
  };
};
