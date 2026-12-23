# `mcp.*`

MCP servers whose tools runs can use.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `mcp.list` | `{workspace_id?}` (id or name: only servers offered there) | `{servers: [McpServer...], invalid: [{id, error}], tools_omitted}`; never starts a server. `tools_omitted` is `true` when tool lists were dropped to fit one message. Enabled, trusted plugins' `.mcp.json` servers appear as DISABLED entries (`source: "plugin"`, `source_owner`, id `<plugin>-<server>`); they are added and removed as plugins are enabled, disabled, uninstalled, or lose their trust |
| `mcp.add` | `McpServerSpec` | `McpServer` (`conflict` if the id exists; `extension.enabled` when added enabled) |
| `mcp.update` | `McpServerSpec` | `McpServer`; replaces the configuration (keeping its source) and stops the server so the next start uses it |
| `mcp.remove` | `{id}` | `{removed: bool}` (the server is stopped and its logs dropped) |
| `mcp.set_enabled` | `{id, enabled}` | `McpServer`; disabling stops it; `extension.enabled`/`extension.disabled` (`extension_id: "mcp:<id>"`, kind `mcp`) when it changes |
| `mcp.start` | `{id}` | `McpServer` with status `running`; launches (stdio) or connects (http), runs `initialize`, and lists tools. A disabled server is `conflict` (`data.reason = "disabled"`). For a plugin's server, `mcp.start`, `mcp.restart`, and `mcp.tools` re-verify the plugin first, so a plugin whose files changed loses its servers (`not_found`) instead of starting |
| `mcp.stop` | `{id}` | `McpServer` (status `stopped`); interrupts a request in flight |
| `mcp.restart` | `{id}` | `McpServer` |
| `mcp.tools` | `{id}` (starts the server on demand) | `{id, tools: [{name, description, input_schema}], total, truncated, notes}`; tools that do not fit one message are left out (`truncated`) |
| `mcp.logs` | `{id, limit?}` (`limit` 1-400, default 200) | `{id, lines: [{at, stream: "stderr"\|"server"\|"client", text}], dropped}` (newest last; scrubbed of the server's secret values and redacted) |
| `mcp.import` | `{workspace_id?, dry_run?}` (default: the selected workspace) | `{workspace_id, path: ".mcp.json", dry_run, servers: [{status: "added"\|"new"\|"exists"\|"invalid", original_name, config?, error?, dropped_env, dropped_headers, warnings}]}`; reads the workspace's `.mcp.json` and saves each valid entry as a DISABLED server offered only in that workspace (`new`: `dry_run` would add it; `exists`: an id that is already configured is left unchanged). Environment and header values are never imported |

`McpServerSpec` is `{id, name?, transport: "stdio"|"http", command?, args?, env_allowlist?, url?, headers_from_secrets?: [{header, secret_name}], env_from_secrets?: [{env, secret_name}], enabled?: false, workspaces?: [workspace_id], auto_approve_tools?: [tool]}` (closed: unknown fields are `invalid_params`). Ids are `[a-z0-9][a-z0-9_-]{0,63}` and name the vault consumer `mcp:<id>`; secret values are stored with `vault.secret.set` and never accepted here. A stdio server needs `command`; an http server needs an `https://` URL (`http://` only on loopback) without user info, query, or fragment. Command lines and URLs that look like they contain a credential are refused (`invalid_config`).

`McpServer` is `{id, name, transport, endpoint (the redacted command line or the URL origin), enabled, status: "stopped"|"starting"|"running"|"failed"|"needs_auth", error?: {reason, message}, tool_count, tools: [{name, description}], source: "drive"|"workspace"|"plugin", source_owner?, secret_names, config: {version, id, name, transport, command?, args, env_allowlist, url?, enabled, workspaces, auto_approve_tools, headers_from_secrets?, env_from_secrets?, source?}, server?: {name, version, protocol_version, tools}, started_at?}`.

Stdio servers run in the sandbox with a cleared environment (the sandbox basics plus `env_allowlist`) and their `env_from_secrets` values; every remote request passes the offline switch (loopback servers excepted), the emergency stop, and a `network.request` policy decision (approval verdicts refuse). The daemon stops every server on shutdown, vault lock, and emergency stop.

MCP errors carry `data.reason`: `invalid_config`/`invalid_request` (-32001), `not_found`, `conflict`/`disabled` (-32004), `vault_locked`, `policy_denied`, `cancelled`, and `unavailable` with `needs_auth`, `offline_refused`, `launch_failed`, `protocol`, `output_limit`, `server_error`, `disconnected`, `session_expired`, `timeout`, `io`, or `unavailable`; if the MCP service could not start, every `mcp.*` method is `unavailable` with `data.reason = "mcp_unavailable"`.
