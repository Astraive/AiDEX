# UI primitives

Small accessible controls and layout primitives shared across frontends:

- Actions: `Button`, `IconButton`, `Kbd`.
- Overlays: `Popover` (anchored, non-modal), `Tooltip` with `TooltipProvider`, and `Menu` with its parts. UI SDK stacks what is open; `openLayers.ts` tells page shortcuts about it (`hasModalLayer`, `layerCount`), and what takes the focus by itself whether that would take it out of a layer (`isBehindLayer`). `tabbable.ts` finds what Tab reaches, for the few places that move focus themselves. `returnFocus.ts` says where focus goes as a popup closes; `ignoreHeldKey` is for any other place that moves focus because of a key. `focusIntent.ts` keeps focus placed by a script from opening a tooltip.
- Scrolling and disclosure: `ScrollArea` (overlay scrollbars, edge fades) and `Collapsible` (animated, reachable by find-in-page).
- Form fields: `TextField`, `SearchField`, `PasswordField`, `TextArea`, `Select` (with a native-select change event from `changeEvent.ts`), `Checkbox`, `Switch`, `SegmentedControl`, `ChoiceCardGroup`, `SwatchPicker`. `FieldShell` gives them their label, hint and error.
- Navigation: `Tabs` and `TabPanel`.
- Display: `Avatar`, `Badge`, `StatusDot`, `StatusIndicator`, `IconBadge`, `ProgressBar`, `Divider`, `Card`.
- Layout and type: `Stack`, `Grid`, `Split`, `Container`, `Heading`, `Text`. `Stack` and `Grid` share the token gap scale in `gap.module.css`.

Controls and overlays wrap the vendored sources in `../components/ui/` and are styled with Tailwind classes. The display and layout parts keep their styles in a sibling CSS Module.
