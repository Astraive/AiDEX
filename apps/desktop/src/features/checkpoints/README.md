# Checkpoints feature

The Changes tab of the panel beside a thread (also where the old `checkpoints` and `review` routes lead): snapshots of files taken before an agent changed them, which can be inspected and restored.

- `CheckpointsPanel` pages through the thread's checkpoints with `checkpoint.list`, 20 at a time. It opens on the newest page (and keeps following it as checkpoints are added) and lists each page newest first; Older and Newer move between pages without overlap. The paging rules are pure functions in `checkpointPages.ts`.
- The list is re-read on the conversation's durable events (`useSessionUpdates`, `../../hooks`), and every 5 s while that stream is down or a read of the list failed, only while the user is present (`usePoll`). The conversation itself is not read by the clock: a locked panel comes back through `useOnceUnlocked`, and after another failure there is a "Try again" button.
- The open checkpoint's decrypted original and current content close when any of the panel's reads is refused because the vault locked (`selectionDropped`), and when the drive or daemon changes or stops, so a locked vault leaves no decrypted content on screen; a lock from outside the app re-reads every query at once (`useVaultLocks`, `../../hooks`), so that happens even while nothing polls.
- Selecting a checkpoint reads the current file through `workspace.files.read`, checks it with `checkpoint.compare`, and pages its original content through `checkpoint.content`. Answers are bound to the selection (`latestRequest.ts`), so a late read for an earlier checkpoint, page, or conversation never replaces what is shown.
- Restore asks in a confirmation dialog (Cancel first; a failed restore is reported in it) and sends the checkpoint's digest; the daemon refuses it when the file changed afterwards (`conflict`). After a restore the conversation and the list are re-read.

Tests (`checkpointPages.test.ts`, `latestRequest.test.ts`, `node:test`) run with `bun test src/features/checkpoints`.
