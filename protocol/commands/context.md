# `context.*`, `memory.*`, `rules.*` and `native.memory.*`

The workspace index, the context pack built from it, and what agents remember.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `context.index` | `{workspace_id?}` (id or name; default: the selected workspace) | `{job_id, workspace_id, already_running}`; one background job per workspace, incremental, resumes a cancelled build |
| `context.index.cancel` | `{workspace_id?}` | `{workspace_id, cancelled}` (committed batches are kept) |
| `context.status` | `{workspace_id?}` | `{workspace_id, index: IndexSummary, job: IndexJobStatus\|null}` |
| `context.search` | `{workspace_id?, query, mode?: "lexical"\|"filename"\|"symbol", path_prefix?, limit?}` (`limit` 1-200, default 20) | `{workspace_id, index_state, hits: [{path, line_range: {start, end}, snippet, score, language, symbol?: {name, kind}}]}` |
| `context.pack` | `{workspace_id?, task, budget, session_id?, paths?, rules?, memory?, search?}` (`budget` 1-100000; `rules`/`memory`/`search` default true) | `ContextPack {id, nonce, workspace_id, budget_tokens, total_tokens, items: [{source, text, tokens, score, trust}], dropped: [{source, reason, tokens?}], dropped_unlisted, terms, index_state}` |
| `memory.list` | `{scope?: "user"\|"workspace"\|"session", workspace_id?, session_id?}` (default scope `workspace`) | `{scope, entries: [MemoryEntry...]}` |
| `memory.add` | `{scope?, workspace_id?, session_id?, text, tags?}` | `MemoryEntry` (source `user`) |
| `memory.edit` | `{scope?, workspace_id?, session_id?, id, text?, tags?}` | `MemoryEntry` |
| `memory.remove` | `{scope?, workspace_id?, session_id?, id}` | the removed `MemoryEntry` |
| `rules.show` | `{workspace_id?}` | `{workspace_id, rules: {source, project: {package_manager, tests, lint, build}, never_modify, require_approval, instructions: [{path, text, bytes, truncated, redacted, sha256}]}}` |
| `native.memory.list` | `{workspace_id?}` (exact id; default: the selected workspace) | `{memories: [{id, workspace_id, key, content, updated_at}...]}`: what native runs remember about the workspace, in the encrypted conversation store |
| `native.memory.set` | `{workspace_id?, key, content}` (`key` 1-256 bytes, `content` at most 64 KiB) | the saved record; a record with the same `key` is replaced |
| `native.memory.delete` | `{workspace_id?, id}` | `{deleted: bool}` |

`IndexSummary` is `{workspace_id, state: empty|building|partial|complete, schema_version, files, chunks, symbols, vectors, bytes, runs, last_run_at, last_complete_at, truncated, repository: {vcs, is_workspace_root, branch, head, detached, remotes}|null, recovery: {kind: corrupt|schema_reset, reason, moved_to, at}|null}`; `IndexJobStatus` is `{job_id, workspace_id, state: running|completed|cancelled|failed, progress: {phase, total, processed, changed, removed}, started_at, finished_at, report, error, event_error}`.

Index jobs record `task.created` (role `context.index`, `task_id` = job id), `task.started`, then `task.completed`, `task.cancelled`, or `task.failed`, scoped to the workspace; a job's `state` stays `running` until its terminal event is recorded (or `event_error` is set).

Pack item sources are `{type: file, path, lines}`, `{type: rule}`, `{type: memory, scope, id}`, `{type: summary, index}`, or `{type: project_instructions, path}`; `trust` is `user`, `project`, or `untrusted`; drop reasons are `budget`, `secret_file`, `secret_like`, `stale`, `not_indexed`, `unreadable`. `MemoryEntry` is `{id, text, tags, source: {kind: user}|{kind: agent, session_id}, created_at, updated_at}`.

Context and memory errors carry `data.reason` (`no_workspace_selected`, `invalid_query`, `invalid_request`, `index_busy`, `invalid_rules`, `secret_like`, `invalid_text`, `invalid_tag`, `memory_not_found`, `corrupt_memory`, plus workspace reasons).
