# Sessions feature

Owns All threads (`history` route) and the stored messages of a conversation.

- `AllThreadsPage`: every conversation of the drive from `conversation.list`, 50 per page with Previous and Next and the total, also those the sidebar leaves out. A filter narrows it to snoozed, done or archived ones, and such a row says so and offers to bring it back. Search filters the current page. It is read again when an event says that a thread changed (`useThreads`). Each row opens its chat or agent conversation, shows its state and mode and its creation date (`formatDateTime`) in two meta columns, and can be pinned (a pin toggle of fixed size, so rows keep their columns) or deleted (after a confirmation dialog that starts on Cancel and reports a failure in it; project files are kept). After a delete, focus moves to the row that took its place, or to the page title once none is left (`useRemovalFocus`, `../../hooks`). Locked conversations ask for the vault to be unlocked.
- `HistoryMessages` pages through stored messages (`history.list`, 20 at a time) and renders them with the chat feature's `Transcript`, so tool calls, artifacts, and plans look as they do in the conversation (rows whose result is on another page show no status). With `live` it re-reads the page every second, and once more when `live` turns off. The Plan and tasks tab and a conversation's "Earlier messages" use it.
- `pageRange.ts` formats "21–40 of 75" labels (an empty page reads "0 of N").

Tests (`pageRange.test.ts`, `node:test`) run with `bun test src/features/sessions`.
