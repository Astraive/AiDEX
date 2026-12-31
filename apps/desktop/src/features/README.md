# Desktop features

Each folder owns one area of the desktop UI: its pages, what it adds to the shell, and its data. Its `register.tsx` returns that (pages, a sidebar row or group, tabs of the panel, settings sections, commands for the search), or `null` while there is nothing that works; `../app/features.ts` lists them all. See `../layouts/README.md` for the shell. Screens are composed only from `@aidex/ui` and read live data from AiDEX Core through `../hooks` (`useAidexStatus`, `useRpc`, `useBridgeQuery`, `useSessionUpdates`). There is no sample data: a control with no working service behind it is not shown, and Remote access (issue #29) has no page. See `../services/README.md` for wiring a new daemon-backed screen.

Live today: `launch` (drive, AiDEX Core, vault create and unlock, host and sandbox detection), threads with the model picker, approvals, Resume, and per-conversation settings, Agents (AiDEX Native defaults and the configured runtimes), Models (providers, agent runtimes with their managed accounts, local models, model details), Plugins (skills, MCP servers, plugins, web search), projects (registry, files, Git, environment, sessions, memory), spaces, the list of all threads, the Changes tab (checkpoints), the Plan and tasks tab with live run and process output, Security (vault, sandbox, audit, approvals), and Settings (Updates, Diagnostics, Drive).

- `palette`: the command palette (Mod+K) over actions, threads, projects, spaces and settings, and the settings page that changes the keys.
- `system`: shared live-status pieces: `CoreStatusNotice` (no drive, AiDEX Core stopped with Start, incompatible, outside the app), `LockedNotice` (the drive is locked, with the way to unlock it), `RecentEvents` (`events.latest` + `events.replay`), and labels for host, sandbox, drive, and event data.
- `launch`: drive selection, drive and vault check, and host/runtime detection, shown before the workspace.
- `home`: nothing of its own; the empty thread is the start screen.
- `spaces`: threads kept together with shared instructions and defaults: the list of all spaces, a new one, and the home of a space with its message field, threads and settings.
- `workspace`: workspace list, add or import, overview (files, git, environment, sessions), and context and memory.
- `chat`: conversations with attachments, mode switch, the provider-aware model picker (`Mod+Shift+M`), inline approvals, Resume for interrupted runs, and per-conversation settings.
- `agent`: the Plan and tasks tab of the panel: persisted task graph snapshots with graph and node status, roles, dependencies, step budgets and usage, input/output artifact ids, errors, and verifier result; each root and child run with its status, steps, model and output limit, retries, context trimming, and error, its live text while it runs (`agent.run_delta`, keyed by run), queued tool calls and Cancel, the conversation's process output (`process.started`, `process.output`, `process.exited`), and each run's saved tool and model history.
- `diffs`: nothing yet; `checkpoints` shows what changed until AiDEX Core exposes workspace diffs and test runs.
- `sessions`: All threads (50 per page, with a filter for snoozed, done and archived ones, search within the page, pin, and delete), and the paged stored-message view (`HistoryMessages`) that the Plan and tasks tab and conversations share.
- `checkpoints`: the Changes tab of the panel: a conversation's checkpoints, 20 per page and newest first, re-read as the conversation's events arrive; a selected checkpoint is compared with the current file and shows its original content, and Restore (after a confirmation) is refused when the file changed since.
- `agent-center`: AiDEX Native and the configured agent runtimes with their status and the default for new chats, Oh My Pi first in a card with its source, version, account and limits, and AiDEX Native's defaults (model, permission, instructions, limits); runtime settings open in Settings → Models and providers.
- `model-manager`: the shared provider and model catalog, the Models and providers screen (accounts, agent runtimes and their managed accounts, add wizard), local models, and model details.
- `extensions`: live skills (search, scope filter, enable, author drive skills), MCP servers (status, start and stop, tools, secrets, logs, `.mcp.json` import), plugins (install, review, trust, enable, uninstall), and web search settings with a test search.
- `security`: security overview, vault and secrets, sandbox and policies, the audit log, and the approval center.
- `approvals`: the approval center (pending and past requests) and the approval card conversations share.
- `remote-sessions`: nothing until remote access works (issue #29).
- `settings`: the one settings page with its search over agents, models, security and these pages of its own: appearance, shortcuts, updates, diagnostics, and drive health and cleanup.
- `editor`, `tasks`, `terminal` and the other folders with only a `register.tsx`: places for later features, absent from the interface until then.

## Portable chat and project context

Desktop chat opens after vault unlock, with a compact composer, a model picker popover, and modal controls for mode, project context and attachments. New chats have no project context; the globally selected project is not inherited. Project context is explicitly chosen per conversation, or carried by the user's Ask about this file action. The daemon refuses unknown or unavailable project references before saving configuration. An existing conversation can clear its project context while preserving history; checkpoint-bearing conversations retain their original project binding.

The sidebar and the search show the live project registry and encrypted conversation summaries. No sample project or session IDs are submitted. Workspace file navigation reads bounded pages, search opens matching file excerpts, and Git/environment panels use real service reports.
