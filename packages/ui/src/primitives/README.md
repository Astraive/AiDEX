# UI primitives

Small accessible controls and layout primitives shared across frontends:

- Actions: `Button`, `IconButton`, `Kbd`.
- Overlays: `Popover` (anchored, non-modal, portalled), `Tooltip` with `TooltipProvider`, and on Base UI `Menu` with its parts. `layers.ts` holds the stack of open layers (top-first Escape and outside presses, `hasModalLayer`, `layerCount`, and the push listener a popover uses to close when a modal opens over it), and the tabbable helpers behind the popover's focus guards. `focusIntent.ts` keeps focus placed by a script from opening a tooltip.
- Scrolling and disclosure: `ScrollArea` (overlay scrollbars, edge fades) and `Collapsible` (animated, reachable by find-in-page).
- Form fields: `TextField`, `SearchField`, `PasswordField`, `TextArea`, `Select` (Base UI, with a native-select change event from `changeEvent.ts`), `Checkbox`, `Switch`, `SegmentedControl`, `ChoiceCardGroup`, `SwatchPicker`. `FieldShell` gives them their label, hint and error.
- Navigation: `Tabs` and `TabPanel`.
- Display: `Avatar`, `Badge`, `StatusDot`, `StatusIndicator`, `IconBadge`, `ProgressBar`, `Divider`, `Card`.
- Layout and type: `Stack`, `Grid`, `Split`, `Container`, `Heading`, `Text`. `Stack` and `Grid` share the token gap scale in `gap.module.css`.

Each component keeps its styles in a sibling CSS Module.
