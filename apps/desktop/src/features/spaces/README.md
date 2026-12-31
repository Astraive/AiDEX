# Spaces feature

A space keeps related threads together, with instructions and defaults they share. It gives them no access to files: linked projects are only offered first when a thread starts. Core side: `protocol/commands/spaces.md`. Visuals: `SpaceHeader`, `SpaceIcon`, `SpaceLookPicker` and `SpaceInstructions` in `@aidex/ui/components/spaces`.

| Route | Page |
| --- | --- |
| `spaces` | `SpacesPage`: every space of the drive, also those that are archived or cannot be read |
| `space-create`, `id` = a thread | `CreateSpacePage`; the thread, if one is named, moves into the new space |
| `space` with `id` | `SpacePage`: the home of the space, with its message field focused |
| `space` with `id` and `tab` | The same page to look around in (`threads`, `settings`), with its title focused |

- `SpaceComposer.tsx` starts a thread in the space (`conversation.create` with `space_id`), with the mode, the model and the first linked project of the space unless the user picks otherwise. Trying again after a message was not sent uses the thread it was tried in, if that is still empty and in the space (`pendingThread.ts`).
- `SpacePage.tsx` keeps the message, the unsaved settings and what is on its way for both tabs, so that a look at the other tab loses and repeats nothing. What is being sent or saved when the user leaves the page is there again if that fails (`useWork.ts`). `useSpace.ts` keeps the space on screen when reading it again fails, unless the drive is locked or the space is gone or damaged.
- `SpaceThreads.tsx` lists all threads of the space, 50 per page, also those the sidebar leaves out. `AddThreadsDialog.tsx` moves several at a time.
- `SpaceSettings.tsx` saves with a button, and only what the user changed (`spaceDraft.ts`). Changed in another window meanwhile, the user chooses whether to keep or discard what was typed. Why a space was not saved is said above the button, or at the name if that is taken, and scrolled into view.
- `DeleteSpaceDialog.tsx` says what is deleted and what is kept, and keeps the threads unless the user picks otherwise. AiDEX Core deletes them only for the fingerprint of exactly the threads the dialog counted.
- `MoveToSpaceItems.tsx` are the items of a thread's menu that do what dragging its row does. A thread whose run is under way stays where it is.
- `spaceText.ts` holds what several screens say. `INSTRUCTIONS_UNUSED` goes once runs read the instructions.

The sidebar group is `layouts/sidebar/SpacesGroup.tsx`; `layouts/sidebar/threadDrag.tsx` lets rows and spaces know of the same drag.
