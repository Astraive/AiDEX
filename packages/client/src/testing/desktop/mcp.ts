import type {
  McpServer,
  McpServerSpec,
  McpStatus,
  McpToolSpec,
  McpTransport,
} from "../../dto/mcp";
import type { McpMethods } from "../../methods/mcp";
import { find, type Handlers } from "../handlers";
import { isoAgo, type DesktopState } from "./state";

const tools: McpToolSpec[] = [
  ["search_issues", "Search issues and pull requests"],
  ["create_issue", "Create an issue"],
  ["list_pull_requests", "List pull requests"],
  ["get_file", "Read a file from a repository"],
].map(([name, description]) => ({ name, description, input_schema: { type: "object" } }));

const server = (
  id: string,
  name: string,
  transport: McpTransport,
  endpoint: string,
  status: McpStatus,
  extra: Partial<McpServer> = {},
): McpServer => {
  const running = status === "running";
  const enabled = status !== "stopped";
  return {
    id,
    name,
    transport,
    endpoint,
    enabled,
    status,
    tool_count: running ? tools.length : 0,
    tools: running ? tools.map(({ name, description }) => ({ name, description })) : [],
    source: "drive",
    secret_names: [],
    config: {
      version: 1,
      id,
      name,
      transport,
      ...(transport === "stdio" ? { command: endpoint } : { url: endpoint }),
      args: [],
      env_allowlist: [],
      enabled,
      workspaces: [],
      auto_approve_tools: [],
    },
    ...extra,
  };
};

export function mcpHandlers(state: DesktopState): Handlers<McpMethods> {
  let servers: McpServer[] = state.empty
    ? []
    : [
        server("github", "GitHub", "http", "https://api.githubcopilot.com", "running", {
          secret_names: ["github-token"],
          server: {
            name: "github-mcp-server",
            version: "0.9.1",
            protocol_version: "2025-06-18",
            tools: true,
          },
          started_at: isoAgo(50),
        }),
        server("files", "Local files", "stdio", "mcp-files", "stopped"),
        server("tracker", "Tracker", "http", "https://mcp.tracker.example", "needs_auth", {
          error: { reason: "needs_auth", message: "The server refused the token (401)" },
        }),
      ];
  const byId = (id: string) => find(servers, (candidate) => candidate.id === id, "MCP server");
  const save = (saved: McpServer) => {
    const known = servers.some(({ id }) => id === saved.id);
    servers = known
      ? servers.map((candidate) => (candidate.id === saved.id ? saved : candidate))
      : [...servers, saved];
    return saved;
  };
  const configured = ({ id, name, transport, command, url, enabled = true }: McpServerSpec) => ({
    ...server(id, name ?? id, transport, command ?? url ?? "", "stopped"),
    enabled,
  });
  const move = (id: string, status: McpStatus) => {
    const { name, transport, endpoint, secret_names } = byId(id);
    return save(server(id, name, transport, endpoint, status, { secret_names, enabled: true }));
  };

  return {
    "mcp.list": () => ({ servers, invalid: [], tools_omitted: false }),
    "mcp.add": (spec) => save(configured(spec)),
    "mcp.update": (spec) => save(configured(spec)),
    "mcp.remove": ({ id }) => {
      const removed = byId(id);
      servers = servers.filter((candidate) => candidate !== removed);
      return { removed: true };
    },
    "mcp.set_enabled": ({ id, enabled }) =>
      save(enabled ? { ...byId(id), enabled } : { ...move(id, "stopped"), enabled }),
    "mcp.start": ({ id }) => move(id, "running"),
    "mcp.stop": ({ id }) => move(id, "stopped"),
    "mcp.restart": ({ id }) => move(id, "running"),
    "mcp.tools": ({ id }) => {
      byId(id);
      return { id, tools, total: tools.length, truncated: false, notes: [] };
    },
    "mcp.logs": ({ id }) => {
      byId(id);
      return { id, lines: [{ at: isoAgo(50), stream: "client", text: "initialized" }], dropped: 0 };
    },
  };
}
