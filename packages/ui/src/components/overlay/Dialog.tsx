"use client";

import { cn } from "cn";
import { useContext, useRef, type ReactNode, type RefObject } from "react";
import {
  Dialog as BaseDialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "#components/ui/dialog";
import { XIcon } from "../../icons/interface";
import { IconButton } from "../../primitives/IconButton";
import { ScrollArea } from "../../primitives/ScrollArea";
import { PopupColors } from "../../primitives/popupColors";
import { builtInColors } from "../../themes/builtInColors";
import { FileDropZoneContext } from "../attachments/FileDropZone";
import { containFileDrag } from "../attachments/fileDropGuard";
import { initialModalFocus, useModalProps } from "./modalFocus";

export type DialogProps = {
  open: boolean;
  title: string;
  onClose: () => void;
  /** Supporting text under the title, linked as the dialog's description. */
  description?: ReactNode;
  /** Width: `md` 512px (default), `lg` 720px, `xl` 960px; always clamped to the window. */
  size?: "md" | "lg" | "xl";
  /** Actions pinned under the scrolling body, e.g. Cancel and Save. */
  footer?: ReactNode;
  /**
   * Element focused on open. Without it, focus stays on an element the content focused itself
   * (e.g. a field with `autoFocus`), else goes to the first `[data-autofocus]` element in the body,
   * then the first focusable element in the body, then the body itself when it is only text that
   * scrolls (so the keyboard can scroll it), then the footer, then the Close button.
   */
  initialFocusRef?: RefObject<HTMLElement | null>;
  /**
   * Where focus goes as the dialog closes, in place of the element that opened it, e.g. so a confirmed
   * delete that removed its opener can focus the row that took its place. Returning nothing (or an
   * element that is gone) keeps the default. A disabled one gets focus once it is enabled.
   */
  returnFocus?: () => HTMLElement | null | undefined;
  /** Whether Escape and a press on the backdrop close the dialog (default true). Close always does. */
  dismissible?: boolean;
  /**
   * Keeps the content mounted (hidden) while closed, so its state survives a reopen. By default the
   * content unmounts once the exit transition ends.
   */
  keepMounted?: boolean;
  /** Keeps the built-in colors under any theme, for what asks for trust or a secret (default false). */
  builtInColors?: boolean;
  children: ReactNode;
};

const WIDTHS = {
  md: "sm:max-w-[min(var(--aidex-dialog-width-md),calc(100%-2rem))]",
  lg: "sm:max-w-[min(var(--aidex-dialog-width-lg),calc(100%-2rem))]",
  xl: "sm:max-w-[min(var(--aidex-dialog-width-xl),calc(100%-2rem))]",
} as const;

/**
 * Modal dialog: traps focus, locks page scroll, closes on Escape or a press on the backdrop, and
 * returns focus to the element that opened it. Focus starts in the body, not on the Close button. The
 * header and `footer` stay put while the body scrolls. Popovers, menus, selects, tooltips and toasts
 * opened from inside sit above it. Files dragged over it never reach a drop target behind it.
 *
 * To confirm something that deletes or cannot be undone, use `AlertDialog`.
 */
export function Dialog({
  open,
  title,
  onClose,
  description,
  size = "md",
  footer,
  initialFocusRef,
  returnFocus,
  dismissible = true,
  keepMounted = false,
  builtInColors: pinned = false,
  children,
}: DialogProps) {
  const bodyRef = useRef<HTMLDivElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const footerRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  // While the exit transition runs, keep showing what was there when it closed: owners often
  // derive the title or content from the state that closing clears.
  const shownRef = useRef({ title, description, footer, children });
  if (open) shownRef.current = { title, description, footer, children };
  const shown = shownRef.current;
  const modalProps = useModalProps(open, returnFocus);
  const aroundColors = useContext(PopupColors);
  const colors = pinned ? builtInColors : aroundColors;

  return (
    <BaseDialog
      open={open}
      dismissible={dismissible}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogContent
        {...modalProps}
        {...colors}
        keepMounted={keepMounted}
        showCloseButton={false}
        initialFocus={() =>
          initialModalFocus(
            {
              content: modalProps.ref.current,
              body: bodyRef.current,
              viewport: viewportRef.current,
              footer: footerRef.current,
              close: closeRef.current,
            },
            initialFocusRef?.current,
          )
        }
        className={cn("flex max-h-[calc(100dvh-2rem)] flex-col gap-0 overflow-hidden p-0", WIDTHS[size])}
        onDragEnter={containFileDrag}
        onDragOver={containFileDrag}
        onDrop={containFileDrag}
      >
        {/* No page-level drop zone receives drops from inside a modal, so composers here take their own. */}
        <PopupColors.Provider value={colors}>
          <FileDropZoneContext.Provider value={false}>
            <DialogHeader className="shrink-0 p-(--aidex-space-4) pr-(--aidex-space-12) pb-(--aidex-space-3)">
              <DialogTitle className="leading-snug wrap-anywhere">{shown.title}</DialogTitle>
              {shown.description ? (
                <DialogDescription render={<div />}>{shown.description}</DialogDescription>
              ) : null}
            </DialogHeader>
            <ScrollArea viewportRef={viewportRef}>
              {/* 4px at the top keeps the first field's focus ring clear of the scroll edge. */}
              <div
                ref={bodyRef}
                className="flex flex-col gap-(--aidex-space-3) px-(--aidex-space-4) pt-(--aidex-space-1) pb-(--aidex-space-4)"
              >
                {shown.children}
              </div>
            </ScrollArea>
            {shown.footer ? (
              <DialogFooter ref={footerRef} className="mx-0 mb-0 shrink-0 flex-row flex-wrap justify-end">
                {shown.footer}
              </DialogFooter>
            ) : null}
            {/* After the body in the page, so Tab reaches the content first. */}
            <IconButton
              ref={closeRef}
              className="absolute top-(--aidex-space-2) right-(--aidex-space-2)"
              label="Close dialog"
              icon={<XIcon />}
              onClick={onClose}
            />
          </FileDropZoneContext.Provider>
        </PopupColors.Provider>
      </DialogContent>
    </BaseDialog>
  );
}
