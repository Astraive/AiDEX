"use client";

import { useRef, type ComponentPropsWithRef, type MouseEvent, type ReactNode } from "react";
import { RotateCcwIcon } from "../../icons/actions";
import { IconButton } from "../../primitives/IconButton";
import { cx } from "../../utils/cx";
import { FieldContent, FieldDescription, FieldLabel, FieldTitle } from "../ui/field";

export type SettingRowReset = {
  /** Accessible name and tooltip, e.g. "Reset density". */
  label: string;
  /** Restores the default. Focus then moves to the control, since the button usually disappears. */
  onReset: () => void;
};

const FOCUSABLE = "button, a[href], input, select, textarea, [tabindex]";

/**
 * Focuses the row's control: the element named by `controlId` when it takes focus, otherwise the
 * first tab stop in the control cell other than the reset button. Returns whether focus moved.
 */
function focusControl(cell: HTMLElement | null, controlId: string | undefined, resetButton: Element | null): boolean {
  if (!cell?.isConnected) return false;
  const named = controlId ? document.getElementById(controlId) : null;
  const stops = Array.from(cell.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (element) =>
      !resetButton?.contains(element) &&
      element.tabIndex >= 0 &&
      !element.matches(":disabled") &&
      element.getClientRects().length > 0,
  );
  for (const target of named ? [named, ...stops] : stops) {
    target.focus();
    if (document.activeElement === target) return true;
  }
  return false;
}

export type SettingRowProps = Omit<ComponentPropsWithRef<"div">, "title" | "children"> & {
  title: ReactNode;
  description?: ReactNode;
  /** The setting's control, e.g. a `Switch`, `Select`, or `Button`. */
  control: ReactNode;
  /**
   * Id of the control. When set, the title becomes its `<label>` and the description gets the id
   * `${controlId}-description` for the control's `aria-describedby`. Without it, label the control yourself.
   */
  controlId?: string;
  /**
   * Shows a reset button before the control; pass it only while the value differs from its default.
   * After a reset, focus moves to the control so it is not lost when the button unmounts.
   */
  reset?: SettingRowReset;
};

/**
 * Settings line: title and description on the left, the control on the right. In a row narrower
 * than 512px the control moves under the text and takes the full width.
 */
export function SettingRow({ title, description, control, controlId, reset, className, ...props }: SettingRowProps) {
  const controlRef = useRef<HTMLDivElement>(null);

  const handleReset = (event: MouseEvent<HTMLButtonElement>) => {
    const resetButton = event.currentTarget;
    reset?.onReset();
    // The control is still mounted here, so focus moves before the button unmounts. If the control
    // re-renders as a new element, focus falls to the body, and a roving group (radios, segments)
    // can leave it on a stop that is no longer the tab stop; retry once after that commit.
    focusControl(controlRef.current, controlId, resetButton);
    requestAnimationFrame(() => {
      const current = document.activeElement as HTMLElement | null;
      const stale = !!current && !!controlRef.current?.contains(current) && current.tabIndex < 0;
      if (current === null || current === document.body || stale) {
        focusControl(controlRef.current, controlId, resetButton);
      }
    });
  };

  const titleClass = "w-full min-w-0 text-sm leading-snug font-medium wrap-anywhere select-text";

  return (
    // The row is the size container; the grid lives one level down so the container query can change it.
    // A lone row (e.g. one setting in a Card) has no neighbour to rule off; its container closes it.
    <div
      className={cx("@container min-w-0 border-b border-border px-(--aidex-space-1) py-(--aidex-space-3) only:border-b-0", className)}
      {...props}
    >
      {/* The control column never drops below 160px, so short controls do not squeeze long text. */}
      <div className="grid grid-cols-[minmax(0,1fr)_minmax(160px,auto)] items-center gap-(--aidex-space-8) @max-[512px]:grid-cols-[minmax(0,1fr)] @max-[512px]:gap-(--aidex-space-3)">
        <FieldContent className="min-w-0 gap-(--aidex-space-1)">
          {controlId ? (
            <FieldLabel className={titleClass} htmlFor={controlId}>
              {title}
            </FieldLabel>
          ) : (
            <FieldTitle className={titleClass}>{title}</FieldTitle>
          )}
          {description ? (
            <FieldDescription
              id={controlId ? `${controlId}-description` : undefined}
              className="m-0! text-xs wrap-anywhere"
            >
              {description}
            </FieldDescription>
          ) : null}
        </FieldContent>
        {/* In a narrow row the control goes under the text and fills the width (switches keep their size). */}
        <div
          ref={controlRef}
          className="inline-flex max-w-full min-w-0 items-center gap-(--aidex-space-2) justify-self-end @max-[512px]:flex @max-[512px]:justify-self-stretch @max-[512px]:[&>:not([data-reset],[role=switch])]:min-w-0 @max-[512px]:[&>:not([data-reset],[role=switch])]:flex-auto"
        >
          {reset ? (
            <IconButton
              data-reset=""
              className="shrink-0"
              variant="ghost"
              size="sm"
              label={reset.label}
              icon={<RotateCcwIcon />}
              onClick={handleReset}
            />
          ) : null}
          {control}
        </div>
      </div>
    </div>
  );
}
