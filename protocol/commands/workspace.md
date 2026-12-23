# `workspace.*`

Registered project folders, ephemeral copies of them, and read-only views of
their files and git state.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `workspace.add` | `{path, name?}` (absolute host directory) | `Workspace` |
| `workspace.create_drive` | `{name}` | `Workspace` (kind `drive`) |
| `workspace.list` | none | `{workspaces: [Workspace...], selected: id\|null}` |
| `workspace.get` | `{id}` (id or name) | `Workspace` |
| `workspace.select` | `{id_or_name}` | `Workspace` (selection persisted on the drive) |
| `workspace.selected` | none | `{workspace: Workspace\|null}` |
| `workspace.remove` | `{id, delete_data?}` (exact id) | `{workspace, deleted_data}`; host data is never deleted |
| `workspace.discover` | `{path}` | `{selected_root, enclosing_repository, nested_repositories, vcs, scan_truncated}` |
| `workspace.ephemeral.create` | `{source}` (id or name) | `{workspace, files, bytes, skipped}` |
| `workspace.ephemeral.review` | `{id}` | `{workspace_id, source_id, changes, conflicts, unsupported, digest, total_changes, total_conflicts, truncated}` |
| `workspace.ephemeral.apply` | `{id, paths?, review_digest?}` | `{applied, skipped_conflicts, failed}` |
| `workspace.ephemeral.discard` | `{id}` | `{workspace}` |
| `workspace.files.read` | `{workspace_id?, path, start_line?, max_lines?, max_bytes?}` (`start_line` from 1) | `{path, size, sha256: string\|null, binary, lossy_utf8, content: string\|null, start_line, end_line, truncated, next_line: number\|null}`; `content` is `null` for a binary file |
| `workspace.files.tree` | `{workspace_id?, path?, recursive?, max_depth?, max_entries?, include_ignored?}` (default: the direct children of the workspace root) | `{path, entries: [{path, kind, size: number\|null}...], truncated, unsupported_names}`; `unsupported_names` counts entries left out because their names are not portable |
| `workspace.files.search` | `{workspace_id?, pattern, path?, glob?, case_insensitive?, regex?, max_results?, context_lines?: 0-10, include_ignored?}` | `{matches: [{path, line, text, before: [string...], after: [string...]}...], files_searched, skipped: {binary, too_large, sensitive, unreadable}, truncated}` |
| `workspace.git.status` | `{workspace_id?}` | `{branch: {oid, head, upstream, ahead, behind}, entries: [{path, orig_path: string\|null, kind: "ordinary"\|"renamed"\|"copied"\|"unmerged"\|"untracked", index, worktree}...], truncated}`; `index` and `worktree` are git's status letters, `.` for unchanged |
| `workspace.git.log` | `{workspace_id?, rev?, max_count?, skip?, paths?: [path...]}` (`max_count` 1-200, default 20) | `{commits: [{oid, parents, author_name, author_email, authored_at, subject}...], truncated}` |
| `workspace.environment` | none | the host's `HostProfile`: operating system, architecture, CPU and memory, the shells, git and toolchains found in `PATH`; nothing is executed to find them |

`Workspace` is `{id, name, kind: {type: host|drive|ephemeral, source?}, root: {type: host|drive, path}, created_at, last_opened_at, path, availability: {state: available|unavailable, reason?}, repository: {vcs, root, is_workspace_root}|null}`. Workspace errors carry `data.reason` (`invalid_path`, `escapes_root`, `symlink_leaf`, `root_unavailable`, `workspace_not_found`, `path_not_found`, `forbidden_location`, `conflict`, `review_changed`, `not_a_change`, `wrong_kind`, `ownership_marker`, `too_large`, ...).

A review lists at most 1000 changes and is shrunk to fit one message (`truncated`); `digest` always covers every change, and passing it to `workspace.ephemeral.apply` makes the apply fail with `conflict`/`review_changed` if anything changed since.

`workspace.files.*` and `workspace.git.*` run the read-only `fs.*` and `git.*` tools in the workspace's confined root for the local user; without `workspace_id` (an exact id) they use the selected workspace. A failure is `not_found`, `unavailable` or `conflict` with the tool's message.

The events these methods record are in [vault.md](vault.md#events).
