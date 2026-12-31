# Desktop shell

One window: a sidebar, the page with its header, and beside a thread a panel. Everything is composed from `@aidex/ui/shell`, which draws the frame and handles docking, resizing, focus and Escape.

| File | Responsibility |
| --- | --- |
| `MainLayout.tsx` | Puts the parts together, says what each command does, and opens the palette (`features/palette`). `useSidebarRegion`, `usePanelRegion` and `useArrival` hold the behaviour: what docks and opens, and where the focus goes. |
| `ThreadPanel.tsx` | The panel: the tabs features registered, for the open thread. |
| `useCrumbs.tsx` | Where the page belongs, for the header. |
| `shell.tsx` | `useShell()`: what features may ask of the shell, e.g. to start a thread. |
| `sidebar/` | `MainSidebar` (New thread, Search, registered rows and groups, `DriveFooter`) and `SettingsSidebar`, which takes its place on the settings pages. `ThreadList` and `ThreadItem` are the rows of threads, `useThreadActions` what their menu does. `SpacesGroup` lists the spaces; a thread is moved into one or out of it by dragging its row (`threadDrag.tsx`) or, with the same effect from the keyboard, by its menu. `LockButton` locks the drive, and asks first when that would stop a thread. |

## What features add

`src/app/features.ts` lists the `register.tsx` of every feature. Each returns a `Feature` (`src/app/feature.ts`) or `null`; the shell shows only what is registered. The order in the list is the order in the interface.

- `pages`: one component per page of the main region.
- `sidebar`: a row under Search. `SidebarGroup`: a titled list below, such as Projects.
- `panelTabs`: a tab beside a saved thread; it gets the `threadId`.
- `settings`: a row in the settings navigation, under its `group`. `useWaiting` puts a count at its end, as Approvals does.
- `commands`: an action the palette offers. A key can be bound to it once its id is in `lib/shortcuts.ts`.

## Routes

`src/lib/routes.ts` names every place a link can lead to. `resolveRoute` (`src/lib/places.ts`) maps the names of earlier pages to what took their place:

| Route | Leads to |
| --- | --- |
| `home`, `remote` | An empty thread |
| `execution` | The thread with the Plan and tasks tab |
| `review`, `checkpoints` | The thread with the Changes tab |
| `agents`, `agent-config`, `models`, `model`, `security` | The settings |

`src/lib/navigationState.ts` keeps the history: the settings replace each other in it, so Back to AiDEX returns to the page before them.

## Threads

`ThreadsProvider` (`src/app/providers/threads.tsx`) reads the threads, projects and spaces once for the whole shell, and again when a `conversation`, `task`, `approval` or `space` event arrives, whichever window caused it. A thread is listed once: in its space, else in its project, else under Chats. Locked, archived, snoozed and done threads are only in All threads. `src/lib/threads.ts` holds the rules as pure functions.

Archive, Mark as done and Snooze take a thread away at once and offer Undo for 5 seconds. A thread whose run is under way can only be snoozed, and AiDEX Core brings back any thread that starts to wait for the user, wherever it was put. Moving a thread to another space can be undone the same way. A folded project or space says that a thread in it needs approval, or has news.
