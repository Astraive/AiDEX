"use client";

import { cn } from "cn";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type FormEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
  type SyntheticEvent,
} from "react";
import { InputGroup, InputGroupAddon, InputGroupTextarea } from "#components/ui/input-group";
import { ArrowUpIcon, PaperclipIcon } from "../../icons/actions";
import { InfoIcon, UploadIcon } from "../../icons/interface";
import { IconButton } from "../../primitives/IconButton";
import { useOverflowEdges } from "../../utils/useOverflowEdges";
import { DropOverlay } from "../attachments/DropOverlay";
import { useInsideFileDropZone } from "../attachments/FileDropZone";
import { isLargePaste, LARGE_PASTE_BYTES, shouldClaimFilePaste, type FileIntakeSource } from "../attachments/model";
import { useFileDrop } from "../attachments/useFileDrop";
import { commandMenuFieldProps, type CommandMenuFieldState } from "../overlay/CommandMenu/model";
import { ComposerAttachMenu, type ComposerAttachAction } from "./ComposerAttachMenu";

export type { ComposerAttachAction } from "./ComposerAttachMenu";

/** Where files entered the composer. */
export type ComposerFileSource = FileIntakeSource;

/** Ctrl/Cmd+Shift+V marks the next paste as "keep as text" for this long. */
const PLAIN_PASTE_WINDOW_MS = 1000;
/** WebKit gives the Enter that confirms an input method's word this code, after the composition has ended. */
const INPUT_METHOD_KEY = 229;

/**
 * The input group dims as soon as a control in it is disabled. Here Send is, until there is something to send,
 * and during a run everything is except the button that stops it. So each part shows its own state instead.
 */
const SURFACE =
  "bg-popover dark:bg-popover has-disabled:[&:not(:has([popover]_:disabled))]:bg-popover has-disabled:[&:not(:has([popover]_:disabled))]:opacity-100 dark:has-disabled:[&:not(:has([popover]_:disabled))]:bg-popover";

/**
 * The controls at the start take the room that is left. Text among them gives way first, and is only spoken in
 * a narrow composer; when even the buttons do not fit, they scroll sideways and fade at the edge. Scrolling
 * clips what is drawn outside, so focus rings are drawn inside.
 */
const TOOLBAR_START = cn(
  "flex min-w-0 flex-1 items-center gap-(--aidex-control-gap-sm) overflow-x-auto overflow-y-hidden overscroll-x-contain scrollbar-none [&_:focus-visible]:-outline-offset-2",
  "[&>span]:min-w-0 [&>span]:truncate [&>span]:text-[length:var(--aidex-text-label)]! @max-[520px]/composer:[&>span]:sr-only",
  "data-overflow-start:mask-l-from-[calc(100%-var(--aidex-space-4))] data-overflow-end:mask-r-from-[calc(100%-var(--aidex-space-4))]",
);

export type ComposerProps = {
  value: string;
  onValueChange: (value: string) => void;
  /**
   * Send is enabled only when a handler is provided, the composer is not disabled or blocked, and
   * the draft is not blank (or `canSubmitEmpty` is set).
   */
  onSubmit?: (value: string) => void;
  /**
   * Custom attach action, e.g. the app's own menu; it takes precedence over `attachActions` and the
   * built-in picker. `openFilePicker` opens the hidden file input (only when `onFiles` is set).
   */
  onAttach?: (openFilePicker: () => void) => void;
  /**
   * Files picked, pasted, or dropped. Setting it enables the attach button (a hidden
   * `<input type="file" multiple>`), file paste, and dropping files on the composer. Pasted files
   * become files when the clipboard has no plain text, and a pasted image also when the clipboard's
   * HTML is just that image ("Copy image"); rich copies such as Excel cells paste as text
   * (`shouldClaimFilePaste`).
   */
  onFiles?: (files: File[], source: ComposerFileSource) => void;
  /** File picker filter, e.g. "image/png,image/jpeg,application/pdf,text/*". */
  accept?: string;
  /**
   * More attach choices, e.g. "From project…". The attach button then opens a menu listing
   * "Upload from computer" (with `onFiles`) followed by these.
   */
  attachActions?: readonly ComposerAttachAction[];
  /** Menu label of the picker item (default "Upload from computer"). */
  uploadLabel?: string;
  /** Disables attaching (button, paste, drop) and explains why: the attach tooltip and drop overlay. */
  attachDisabledReason?: string;
  /** Allows sending a blank draft, e.g. when attachments are ready. */
  canSubmitEmpty?: boolean;
  /** Blocks sending and explains why: the send button's tooltip and a hint under the composer. */
  submitBlockedReason?: string;
  /** Overlay text while files are dragged over the composer (default "Drop files to attach"). */
  dropLabel?: string;
  /**
   * Plain-text pastes of `largePasteBytes` or more (characters or UTF-8 bytes) go here instead of
   * into the text, e.g. to attach them as a file. Ctrl/Cmd+Shift+V keeps a paste inline.
   */
  onLargePaste?: (text: string) => void;
  /** Threshold for `onLargePaste` (default 32 KiB). */
  largePasteBytes?: number;
  /** Accessible name for the message field. */
  label: string;
  placeholder?: string;
  attachLabel?: string;
  submitLabel?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  textareaRef?: Ref<HTMLTextAreaElement>;
  /** The composer surface; pass it as a `CommandMenu` `anchorRef` so the menu sits on it and spans its width. */
  ref?: Ref<HTMLFormElement>;
  /**
   * Runs before the composer's own key handling; call `event.preventDefault()` to stop Enter from
   * sending. An open `CommandMenu` handles its keys before this runs.
   */
  onKeyDown?: (event: KeyboardEvent<HTMLTextAreaElement>) => void;
  /** Caret position (selection end) after typing, clicking, or moving it, e.g. to detect a `$` or `/` trigger. */
  onSelectionChange?: (caret: number) => void;
  /** Ties the field to a `CommandMenu` (`aria-controls`, `aria-activedescendant`) while focus stays in it. */
  suggestions?: CommandMenuFieldState;
  /** A popup for the field, typically a `CommandMenu`; it portals, so placing it here only groups the code. */
  menu?: ReactNode;
  /** Content above the text, e.g. an `AttachmentTray`. */
  attachments?: ReactNode;
  /** Controls after the attach button, e.g. a Chat/Agent switch. */
  toolbarStart?: ReactNode;
  /** Controls before the send button, e.g. a model picker. */
  toolbarEnd?: ReactNode;
  /** `compact` is a single-line composer docked under a page. */
  size?: "default" | "compact";
  className?: string;
};

/**
 * Multi-line prompt input with attach and send actions. Enter sends; Shift+Enter adds a line. With
 * `onFiles`, files can also be picked, pasted, or dropped on it (inside a `FileDropZone`, the zone
 * takes the drops instead, unless the composer is inside a `Dialog`).
 */
export function Composer({
  value,
  onValueChange,
  onSubmit,
  onAttach,
  onFiles,
  accept,
  attachActions,
  uploadLabel = "Upload from computer",
  attachDisabledReason,
  canSubmitEmpty = false,
  submitBlockedReason,
  dropLabel = "Drop files to attach",
  onLargePaste,
  largePasteBytes = LARGE_PASTE_BYTES,
  label,
  placeholder,
  attachLabel = "Attach files",
  submitLabel = "Send",
  disabled = false,
  autoFocus = false,
  textareaRef,
  ref,
  onKeyDown,
  onSelectionChange,
  suggestions,
  menu,
  attachments,
  toolbarStart,
  toolbarEnd,
  size = "default",
  className,
}: ComposerProps) {
  const hintId = useId();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const toolbarStartRef = useRef<HTMLDivElement>(null);
  const plainPasteUntil = useRef(0);
  const [attachMenuOpen, setAttachMenuOpen] = useState(false);
  const insideDropZone = useInsideFileDropZone();

  const attachBlocked = attachDisabledReason !== undefined && attachDisabledReason !== "";
  const filesEnabled = onFiles !== undefined && !disabled && !attachBlocked;
  const blocked = submitBlockedReason !== undefined && submitBlockedReason !== "";
  const hasDraft = value.trim().length > 0 || canSubmitEmpty;
  const canSubmit = onSubmit !== undefined && !disabled && !blocked && hasDraft;
  // A send blocked only by `submitBlockedReason` stays focusable, so its reason can be read.
  const sendFocusableWhileBlocked = blocked && onSubmit !== undefined && !disabled;

  const openFilePicker = () => {
    if (filesEnabled) fileInputRef.current?.click();
  };
  const menuActions: ComposerAttachAction[] = [
    ...(onFiles !== undefined
      ? [
          {
            id: "upload",
            label: uploadLabel,
            icon: <UploadIcon />,
            disabled: !filesEnabled,
            disabledReason: attachBlocked ? attachDisabledReason : undefined,
            onSelect: openFilePicker,
          },
        ]
      : []),
    ...(attachActions ?? []),
  ];
  const hasAttachMenu = !onAttach && (attachActions?.length ?? 0) > 0;
  const attachAvailable = !disabled && !attachBlocked && (onAttach !== undefined || hasAttachMenu || filesEnabled);

  // A menu closed because attaching became unavailable must not reopen by itself later.
  useEffect(() => {
    if (!attachAvailable) setAttachMenuOpen(false);
  }, [attachAvailable]);

  const drop = useFileDrop<HTMLFormElement>({
    enabled: filesEnabled && !insideDropZone,
    blockedReason: onFiles !== undefined && attachBlocked && !insideDropZone && !disabled ? attachDisabledReason : undefined,
    onFiles: (files) => onFiles?.(files, "drop"),
  });

  const submit = () => {
    if (canSubmit) onSubmit(value);
  };

  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    submit();
  };

  // Enter keeps its newline behavior unless this composer can actually send.
  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "v") {
      plainPasteUntil.current = Date.now() + PLAIN_PASTE_WINDOW_MS;
    }
    onKeyDown?.(event);
    if (event.defaultPrevented || !onSubmit || disabled) return;
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing || event.keyCode === INPUT_METHOD_KEY) return;
    event.preventDefault();
    submit();
  };

  const handlePaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const keepAsText = Date.now() <= plainPasteUntil.current;
    plainPasteUntil.current = 0;
    const data = event.clipboardData;
    const text = data.getData("text/plain");
    const files = Array.from(data.files);
    // HTML is read only when files are offered: it tells a copied image from a rich copy with a bitmap.
    if (filesEnabled && !keepAsText && files.length > 0 && shouldClaimFilePaste(files, text, data.getData("text/html"))) {
      event.preventDefault();
      onFiles?.(files, "paste");
      return;
    }
    if (onLargePaste && !keepAsText && isLargePaste(text, largePasteBytes)) {
      event.preventDefault();
      onLargePaste(text);
    }
  };

  const handleFileInput = (event: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(event.currentTarget.files ?? []);
    // Reset, so picking the same file again still reports a change.
    event.currentTarget.value = "";
    // Files picked before the composer became busy still arrive; only a disabled-attach reason drops them.
    if (files.length > 0 && !attachBlocked) onFiles?.(files, "picker");
  };

  // With a menu, the menu's trigger opens it; this runs only for a plain attach button.
  const handleAttach = () => {
    if (!attachAvailable) return;
    if (onAttach) onAttach(openFilePicker);
    else openFilePicker();
  };

  const reportCaret = (event: SyntheticEvent<HTMLTextAreaElement>) => {
    onSelectionChange?.(event.currentTarget.selectionEnd);
  };

  // Clicks on the padded surface around the field should still place the caret.
  const focusField = (event: MouseEvent<HTMLElement>) => {
    if (event.target !== event.currentTarget) return;
    event.preventDefault();
    event.currentTarget.closest("form")?.querySelector("textarea")?.focus();
  };

  useOverflowEdges(toolbarStartRef);

  // Attach is blocked but stays focusable, so its tooltip can say why.
  const attachFocusableWhileBlocked = attachBlocked && !disabled;
  const attachButton = (
    <IconButton
      label={attachLabel}
      {...(attachFocusableWhileBlocked ? { title: attachDisabledReason } : null)}
      icon={<PaperclipIcon />}
      variant="soft"
      shape="circle"
      size="sm"
      disabled={!attachAvailable && !attachFocusableWhileBlocked}
      aria-disabled={attachFocusableWhileBlocked ? true : undefined}
      onClick={hasAttachMenu ? undefined : handleAttach}
    />
  );

  return (
    <form ref={ref} data-slot="composer" className={cn("@container/composer relative w-full min-w-0", className)} onSubmit={handleSubmit} {...drop.handlers}>
      <InputGroup
        className={cn(
          "h-auto flex-col items-stretch rounded-3xl",
          disabled ? "cursor-default" : "cursor-text",
          SURFACE,
        )}
        onMouseDown={focusField}
      >
        {attachments ? (
          <InputGroupAddon align="block-start" className="cursor-default px-3 pt-3 pb-0 select-auto" onClick={undefined}>
            {attachments}
          </InputGroupAddon>
        ) : null}
        <InputGroupTextarea
          ref={textareaRef}
          className={cn(
            "max-h-(--aidex-composer-editor-max) flex-none px-4 text-(length:--aidex-text-chat) leading-relaxed text-foreground disabled:opacity-60 md:text-(length:--aidex-text-chat)",
            size === "compact" ? "min-h-0 pt-2.5 pb-0.5" : "min-h-22 pt-3.5 pb-1",
          )}
          value={value}
          placeholder={placeholder}
          aria-label={label}
          rows={size === "compact" ? 1 : 3}
          disabled={disabled}
          autoFocus={autoFocus}
          onChange={(event) => {
            onValueChange(event.target.value);
            reportCaret(event);
          }}
          onSelect={reportCaret}
          onKeyDown={handleKeyDown}
          onPaste={handlePaste}
          {...(suggestions ? commandMenuFieldProps(suggestions) : null)}
        />
        <InputGroupAddon
          align="block-end"
          className={cn("gap-(--aidex-control-gap-sm) font-normal", size === "compact" ? "px-2 pt-0.5 pb-2" : "px-2.5 pt-1 pb-2.5")}
          onMouseDown={focusField}
          onClick={undefined}
        >
          <div ref={toolbarStartRef} className={TOOLBAR_START} onMouseDown={focusField}>
            {hasAttachMenu ? (
              <ComposerAttachMenu
                open={attachMenuOpen && attachAvailable}
                // A press while attaching is blocked must not leave the menu set to open later.
                onOpenChange={(next) => setAttachMenuOpen(next && attachAvailable)}
                trigger={attachButton}
                actions={menuActions}
                label={attachLabel}
              />
            ) : (
              attachButton
            )}
            {toolbarStart}
          </div>
          <div className="ml-auto flex min-w-0 shrink-0 items-center gap-(--aidex-control-gap-sm)">
            {toolbarEnd}
            <IconButton
              type="submit"
              label={submitLabel}
              {...(sendFocusableWhileBlocked ? { title: submitBlockedReason } : null)}
              icon={<ArrowUpIcon />}
              variant={canSubmit ? "primary" : "solid"}
              shape="circle"
              size="md"
              disabled={!canSubmit && !sendFocusableWhileBlocked}
              aria-disabled={sendFocusableWhileBlocked ? true : undefined}
              aria-describedby={blocked ? hintId : undefined}
            />
          </div>
        </InputGroupAddon>
        {drop.active ? (
          <DropOverlay placement="inset" label={dropLabel} blockedReason={drop.blocked ? attachDisabledReason : undefined} />
        ) : null}
      </InputGroup>
      {blocked ? (
        <p id={hintId} className="mt-1.5 flex items-start justify-end gap-1 px-3 text-xs text-muted-foreground">
          <InfoIcon className="mt-px size-(--aidex-icon-sm) shrink-0 text-warning" />
          <span className="min-w-0 wrap-anywhere">{submitBlockedReason}</span>
        </p>
      ) : null}
      {onFiles !== undefined ? (
        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept={accept}
          hidden
          tabIndex={-1}
          aria-hidden="true"
          onChange={handleFileInput}
        />
      ) : null}
      {menu}
    </form>
  );
}
