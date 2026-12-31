# Sessions feature

Owns All threads (`history` route) and the stored messages of a conversation.

- `AllThreadsPage`: every conversation of the drive from `conversation.list`, 50 per page with Previous and Next and the total, also those the sidebar leaves out. A filter narrows it to snoozed, done or archived ones, and such a row says so and offers to bring it back. Typing searches the titles and messages of every thread (`conversation.search`, `useThreadSearch.ts`), following its cursor and offering to look through older threads. Each row opens its thread and has a menu to rename, pin, archive or delete it (the actions of the sidebar, `useThreadActions`; archiving offers Undo, deleting asks first). It is read again when a thread changes (`useThreads`). Loading, locked, stopped, failed and empty are told apart by `AsyncView` (`../settings/Read`).
- `HistoryMessages` pages through stored messages (`history.list`, 20 at a time) and renders them with the chat feature's `Transcript`, so tool calls, artifacts, and plans look as they do in the conversation (rows whose result is on another page show no status). With `live` it re-reads the page every second, and once more when `live` turns off. The Plan and tasks tab and a conversation's "Earlier messages" use it.
- `pageRange.ts` formats "21–40 of 75" labels (an empty page reads "0 of N").

Tests (`pageRange.test.ts`, `node:test`) run with `bun test src/features/sessions`.
