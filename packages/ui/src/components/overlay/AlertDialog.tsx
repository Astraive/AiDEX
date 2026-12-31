"use client";

import { useContext, useRef, type ReactNode } from "react";
import {
  AlertDialog as BaseAlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "#components/ui/alert-dialog";
import { Button } from "../../primitives/Button";
import { PopupColors } from "../../primitives/popupColors";
import { builtInColors } from "../../themes/builtInColors";
import { containFileDrag } from "../attachments/fileDropGuard";
import { useModalProps } from "./modalFocus";

export type AlertDialogProps = {
  open: boolean;
  /** The question, e.g. "Delete this conversation?". */
  title: string;
  /** What happens and what is kept. Announced with the title as the dialog opens. */
  description: ReactNode;
  /** The action, named after what it does, e.g. "Delete conversation". */
  confirmLabel: string;
  cancelLabel?: string;
  /** `danger` (default) for deleting or anything that cannot be undone; `primary` for other decisions. */
  tone?: "danger" | "primary";
  /** Runs the action. The dialog stays open until the owner closes it. */
  onConfirm: () => void;
  /** Cancel or Escape. A press outside does nothing: the question needs an answer. */
  onClose: () => void;
  /** The action is running: neither button nor Escape does anything until it ends. */
  busy?: boolean;
  /** Why the action failed, announced as it appears. */
  error?: ReactNode;
  /** Where focus goes as the dialog closes, in place of the element that opened it (see `Dialog`). */
  returnFocus?: () => HTMLElement | null | undefined;
  /** Keeps the built-in colors under any theme, for what asks for trust or a secret (default false). */
  builtInColors?: boolean;
  /** More about what is affected, under the description. */
  children?: ReactNode;
};

/**
 * Asks before something that deletes or cannot be undone. It is announced as an alert, focus starts on
 * Cancel, and only Cancel, Escape or the action close it.
 */
export function AlertDialog({
  open,
  title,
  description,
  confirmLabel,
  cancelLabel = "Cancel",
  tone = "danger",
  onConfirm,
  onClose,
  busy = false,
  error,
  returnFocus,
  builtInColors: pinned = false,
  children,
}: AlertDialogProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  // The question stays as it was asked while the dialog fades out.
  const shownRef = useRef({ title, description, confirmLabel, error, children });
  if (open) shownRef.current = { title, description, confirmLabel, error, children };
  const shown = shownRef.current;
  const modalProps = useModalProps(open, returnFocus);
  const aroundColors = useContext(PopupColors);
  const colors = pinned ? builtInColors : aroundColors;

  return (
    <BaseAlertDialog
      open={open}
      onOpenChange={(next, details) => {
        if (next) return;
        if (busy) details.cancel();
        else onClose();
      }}
    >
      <AlertDialogContent
        {...modalProps}
        {...colors}
        initialFocus={() => cancelRef.current}
        className="max-h-[calc(100dvh-2rem)] overflow-y-auto data-[size=default]:max-w-[calc(100%-2rem)] data-[size=default]:sm:max-w-md"
        onDragEnter={containFileDrag}
        onDragOver={containFileDrag}
        onDrop={containFileDrag}
      >
        <AlertDialogHeader className="place-items-start text-left">
          <AlertDialogTitle className="wrap-anywhere">{shown.title}</AlertDialogTitle>
          <AlertDialogDescription render={<div />} className="text-left text-wrap wrap-anywhere">
            {shown.description}
          </AlertDialogDescription>
        </AlertDialogHeader>
        {shown.children}
        {shown.error ? (
          <p role="alert" className="text-sm wrap-anywhere text-destructive">
            {shown.error}
          </p>
        ) : null}
        <AlertDialogFooter className="flex-row flex-wrap justify-end">
          <Button ref={cancelRef} disabled={busy} focusableWhenDisabled onClick={onClose}>
            {cancelLabel}
          </Button>
          <Button
            variant={tone}
            disabled={busy}
            focusableWhenDisabled
            aria-busy={busy || undefined}
            onClick={onConfirm}
          >
            {shown.confirmLabel}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </BaseAlertDialog>
  );
}
