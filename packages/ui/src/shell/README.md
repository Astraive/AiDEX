# Shell

The desktop frame and what is in it, plus page headings (`PageHeader`, `SectionHeader`) and the brand mark (`Brand`). Exported as `@aidex/ui/shell`; the headings and the mark also through `@aidex/ui/components`.

| Part | What it is |
| --- | --- |
| `ShellFrame` | The window: one sidebar, the main region with its header, and an optional panel on the right |
| `ShellSidebar`, `SidebarTitle`, `SidebarFooter` | The sidebar as a navigation landmark: a fixed header and footer around a scrolling list |
| `SidebarStatus` | A name and its state in the footer, e.g. the drive |
| `SidebarGroup`, `SidebarNote` | A titled list of rows that can fold, and a quiet line for "nothing here" or an error |
| `SidebarLink`, `SidebarBranch`, `ThreadRow` | A page or action, a project or space that unfolds its threads, and a thread |
| `SidebarDrop` | A place to drop a dragged row, e.g. to take it out of a space |
| `SidePanel` | The panel's tabs, full-width switch, close button and scrolling body |
| `ShellHeader` | The bar over the main region: crumbs and icon buttons |

The rows wrap the vendored `sidebar.tsx` and take their colors, heights and focus rings from it. The frame does not use the vendored `resizable.tsx`: its panels are percentages of the window, and the saved sidebar width is in pixels.

## Sizes

`shellLayout.ts` holds the numbers and the rules as pure functions.

| Region | Width | Docks from |
| --- | --- | --- |
| Sidebar | 208-480px, 256 by default | 980px, or its width + 640 for the main region |
| Panel | 320-720px, 420 by default | 1100px, or the docked sidebar + 480 for the main region + 320 |

The app picks the mode with `sidebarDockViewport` and `panelDockViewport`, and the frame keeps a docked region from being resized further than the main region allows.

- **Docked.** The region sits beside main. With `onResizeEnd` it gets a separator: drag it, use the arrow keys (8px, or 32px with Shift), Home and End, or double-click it for `onResetWidth`. The width shows while it moves, and `onResizeEnd` runs once, on release.
- **Floating.** The region lies over main above a scrim. What it covers is inert, focus moves into it, and it closes on a press beside it or on Escape once nothing opened from it is left. It is marked `data-aidex-layer`, so `layerCount()` counts it.
- **Expanded** (panel only). It covers the main region, which keeps its size and scroll position underneath.
- Focus inside a region that closes goes to its `toggleRef`.

A closed sidebar stays mounted, hidden and inert. A closed panel is not rendered, so its content does no work.

`main` and the panel body are both `aidex-main` inline-size containers: a page part that adapts with `@container aidex-main` fits either.

## Status of a thread

`ThreadRow` takes the status as a tone and words, and always shows both: attention (amber), working (accent, pulsing), paused (grey), failed (red), finished (green). News is a bold title, a dot, and the word "Unread" for screen readers. The menu button takes the place of the time on hover and focus, and is always there where nothing can hover.

A `ThreadRow` with `drag` can be dragged. While one is, give the branches that take it an `onDrop`, and show a `SidebarDrop` for what is no branch: both are outlined, and the one under the pointer is filled. The same must be possible from the row's menu, since dragging needs a pointer.

A folded `SidebarBranch` hides those rows, so pass it as `attention` that one of them needs the user, e.g. "Needs approval".
