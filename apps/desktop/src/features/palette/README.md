# Command palette and keyboard shortcuts

- `Palette`: opened by the search key (Mod+K) or the sidebar's Search. It lists actions, threads, projects, spaces and settings pages; `>` first narrows it to actions.
- `search.ts`: what is listed for what was typed, as pure functions.
- `useMessageSearch`, `messageSearch.ts`: `conversation.search`, read one page at a time on a connection of its own, with progress and Stop. It says when not every thread was read (stopped, or the drive is locked), and a vault lock takes what was found off the screen.
- `ShortcutsPanel`: the Shortcuts settings page. It changes, removes and resets keys, and shows a key used twice.

The commands a key can run are the closed list in `lib/shortcuts.ts`; each only opens or shows something. `lib/keybindings.ts` decides which command a press means: the last matching rule wins. The rules are saved in the appearance record (`keybindings`, at most 256).
