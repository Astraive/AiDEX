# Checkpoints feature

The Changes tab of the panel beside a thread (also where the old `checkpoints` and `review` routes lead): snapshots of files taken before an agent changed them, which can be inspected and restored.

- `CheckpointsPanel` pages through the thread's checkpoints with `checkpoint.list`, 20 at a time. It opens on the newest page (and keeps following it as checkpoints are added) and lists each page newest first; Older and Newer move between pages without overlap. The paging rules are pure functions in `checkpointPages.ts`.
- The list is re-read on the conversation's durable events (`useSessionUpdates`, `../../hooks`), and every 5 s while that stream is down or a read failed (so the panel recovers by itself once a locked vault is unlocked again; the drive-wide `vault.unlocked` event never reaches the session stream). Polls run only while the user is present (`usePoll`).
- The list and the checks are shown through `AsyncView` (`../settings/Read`): loading, locked, AiDEX Core not running, a failed read with Try again, and no checkpoints yet each say what they are.
- Selecting a checkpoint replaces the list with that file: `checkpoint.compare` says whether it still is as the agent left it, and `compareContent.ts` reads the whole saved copy (`checkpoint.content`, page by page) and the current file (`workspace.files.read`) and shows the difference with `CodeDiff`. Binary files and files above 512 KiB are not compared, and the view says so. Characters that draw nothing are shown as codes.
- The open checkpoint closes when any of its reads is refused because the vault locked (`selectionDropped`), and when the drive or daemon changes or stops, so a locked vault leaves no decrypted content on screen.
- Restore says what it overwrites (`restoreEffect.ts`), asks in an `AlertDialog` (a failed restore is reported in it) and sends the checkpoint's digest; the daemon refuses it when the file changed afterwards (`conflict`).

Tests (`checkpointPages.test.ts`, `restoreEffect.test.ts`, `node:test`) run with `bun test src/features/checkpoints`.
