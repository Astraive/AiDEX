# `plugin.*`

Bundles of skills and MCP servers, installed from a folder or a `.zip`.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `plugin.list` | none | `{plugins: [PluginSummary...], unregistered: [name...]}` (sorted by name; every plugin is re-hashed) |
| `plugin.show` | `{name}` | `PluginDetail` (summary plus manifest, contents, and tree hash for the review dialog); cut to fit one message (see below) |
| `plugin.install` | `{source_path, replace?}` (absolute folder or `.zip` on this computer) | `PluginDetail` plus `replaced`; installed disabled; cut to fit one message (see below) |
| `plugin.trust` | `{name, tree_sha256, enable?}` (the exact hash the user reviewed) | `PluginSummary` |
| `plugin.set_enabled` | `{name, enabled}` | `PluginSummary` (enabling needs trust in the current tree hash) |
| `plugin.uninstall` | `{name}` | `{name, removed_files, was_enabled}` |

Plugins are portable bundles of skills and MCP servers, never native code that AiDEX runs (`aidex-plugins`). A plugin is a folder with `aidex-plugin.json` or `.claude-plugin/plugin.json` (`{name, version, description, author?: {name, url?}, homepage?, license?, permissions?: {network?: [domain], secrets?: [name], shell?: bool}}`; other manifest keys are reported in `contents.ignored_fields` and never used), `skills/<dir>/SKILL.md`, and an optional `.mcp.json`.

`plugin.install` copies the folder, or extracts the `.zip` (at most 48 MiB; a single top-level folder is accepted), into `plugins/<name>/` on the drive: at most 32 MiB in 4096 files, no symbolic links, junctions, or special files, no absolute, traversing, unportable, or case-colliding names, and no executables (by extension or by PE, ELF, or Mach-O content) unless `.mcp.json` names that exact file as a server command (`${CLAUDE_PLUGIN_ROOT}/...`). Its provenance goes to the new file `private_config/plugins.toml` (closed schema, version 1: `[[plugins]] {name, version, tree_sha256, installed_at, source, trusted_sha256?, enabled}`). The tree hash is SHA-256 over `"aidex-plugin-tree-v1\n"` and, for each regular file sorted by its `/`-separated path, `<path>\0<size>\0<sha256 hex>\n`, so a folder and a `.zip` of the same files hash alike.

Plugins install disabled and untrusted; `plugin.trust` records the exact `tree_sha256` the user reviewed and fails with `hash_mismatch` if the files no longer hash to it, and `plugin.set_enabled {enabled: true}` needs that trust. Every read re-hashes the files: when they differ from the recorded tree (or are missing or invalid), trust is revoked and the plugin disabled (`extension.disabled`, kind `plugin`); an unreadable tree contributes nothing without losing its trust (its MCP servers are stopped and removed, and come back disabled once the files verify again). Only enabled plugins whose current tree is trusted contribute `plugin`-scope skills and disabled MCP server entries.

`PluginSummary` is `{name, version, description?, integrity: "intact"|"modified"|"missing"|"invalid", tree_sha256 (current, null when missing or invalid), installed_sha256 (recorded), trusted_sha256, trusted, enabled, installed_at, source, location (drive-relative), skill_count, mcp_server_count, error?}`; `PluginDetail` adds `manifest_file`, `manifest`, and `contents: {skills: [{dir, path, name?, description?}], skills_truncated, mcp_servers: [{name, transport: "stdio"|"http"|"sse", command?, args, url?, env_keys, header_keys, bundled_command?}], ignored_fields, unsupported_components, file_count, total_bytes, readme?, readme_truncated}`. The review finds a skill's file as skill discovery does (`SKILL.md`, else `skill.md`, else another letter case of it) and skips hidden directories.

`plugin.show` and `plugin.install` results are cut to fit one message: the README is dropped first (`readme_truncated`), then skills from the end (`skills_truncated`), and as a last resort `contents` is null and `error` is set; `skill_count` stays the real count. Environment and header *values* in `.mcp.json` are never read or returned; commands, arguments, URLs, and manifest text are redacted, and control characters in shown plugin text (other than the README's line breaks and tabs) become U+FFFD.

Plugin errors carry `data.reason` (`invalid_request`, `invalid_manifest`, `unsafe_content`, `executable_refused`, `too_large` → -32001; `plugin_not_found` → -32002; `not_trusted` → -32003; `plugin_exists`, `hash_mismatch`, `integrity_failed` → -32004; `invalid_config` → -32001; `io` → -32603); enabling or disabling records `extension.enabled`/`extension.disabled` (kind `plugin`) and a failed append is `internal_error` with `data: {reason: "event_not_recorded", committed: true}`.
