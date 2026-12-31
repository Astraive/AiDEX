# Desktop UI

What fills the main region of the desktop: the `PageFrame` page body, the `DockLayout` for pages with a docked composer, the `ConversationLayout` lane inside it (with `ConversationEmpty` for a new thread), the `ThreadLayout` of a thread (with `ThreadStart` for a new one), and the `FocusLayout` for launch and setup flows. The frame around them, with the sidebar and the panel, is in [`../shell`](../shell/README.md). Keep cross-device components in `../components/`.

`PageFrame` widths are 896 / 1024 / 1152px (`narrow` / `default` / `wide`) with the page padding and gap tokens. The side padding follows the `aidex-main` container the frame puts around it.
