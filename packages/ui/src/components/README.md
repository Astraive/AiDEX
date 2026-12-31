# Shared components

Product-level components shared across desktop, installer, and mobile. Each family has its own folder and `index.ts`, and its own export (`@aidex/ui/components/overlay`), so work on one family does not touch another. `@aidex/ui/components` re-exports all of them.

- `overlay/`: `Dialog`, the toasts (`ToastProvider` with `useToastManager`, and `ToastRegion` for an owner-kept list), and `CommandMenu/`: the composer's `$` skills and `/` command popup (`CommandMenu`) and the search dialog (`CommandPalette`). Option ids, field ARIA, match highlighting, and the highlight and key logic (`resolveCommandMenuActive`, `commandMenuKeyAction`) live in `CommandMenu/model.ts`.
- `data/`: lists, key-value rows, info cards and media items, provider rows and tiles, stat tiles, meters, charts, tables, entity cards, and artifact cards.
- `feedback/`: `AsyncView` (loading, empty, error, locked and offline for one read), notices, inline errors, skeletons, and empty states.
- `settings/`: setting rows, settings sections, and the danger zone.
- `content/`: messages, tool traces and groups live in `../chat/` and are re-exported here as `ChatMessage`, `WorkLogRow` and `WorkLogGroup`. Its own parts: markdown (pure parser in `parseMarkdown.ts`), `$skill` chips (token grammar in `skillTokens.ts`), web search results, plan steps, plan cards (title and preview logic in `planText.ts`), activity logs, task graphs, code blocks (colored by `HighlightedCode.tsx`, loaded on demand), transcript dividers, file trees, timelines, and the decorative pairing-code pattern.
- `composer/`: `Composer`, its attach menu (`ComposerAttachMenu`, on the `Menu` primitive), and the `/`, `@` and `$` menus (`useTriggerMenu`, with the rules in `trigger.ts`).
- `attachments/`: the composer's attachment tray (`AttachmentTray`), sent-message attachments (`MessageAttachments`), the image viewer (`ImageLightbox`), the page-level drop target (`FileDropZone`), the window drop guard (`useFileDropGuard`), and the drag guard for modals (`containFileDrag`, used by `Dialog` and `ImageLightbox`). Paste, drag, size, and data-URL rules live in `model.ts`; the shared drag-over state in `useFileDrop.ts`.
- `ModelPicker/`: the provider-grouped model picker (`ModelPicker`, `ModelPickerTrigger`). Pure search ranking lives in `search.ts` and view derivation in `view.ts`, so both stay testable without a DOM.
- `diff/`: `CodeDiff`, with its renderer loaded on demand.
- `terminal/`: `Terminal`.
- `spaces/`: a space's icon in its color (`SpaceIcon`), the pickers for both (`SpaceLookPicker`), the top of its page, and its instructions in short. The icons and colors, by the names the daemon saves, are in `spaceLook.ts`.
- `plugins/`: empty until its screens are built.
- `installer/`: the installer's window and step track, exported as `@aidex/ui/installer`.
- `ui/`: vendored UI SDK sources that the other families wrap. Not exported; see `ui/README.md`.

URL checks for untrusted links (`safeExternalUrl`, `urlHost`) live in `../utils/url.ts`; byte and date formatting in `../utils/format.ts`.
