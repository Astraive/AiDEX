import { cn } from "cn";
import type { CSSProperties } from "react";
import { PaperclipIcon } from "../../icons/actions";
import { AlertTriangleIcon } from "../../icons/interface";

export type DropOverlayProps = {
  label: string;
  /** Replaces the label and shows the drop as refused. */
  blockedReason?: string;
  /** `inset` fills its positioned parent (the composer); `fixed` is placed by `style` (a page). */
  placement: "inset" | "fixed";
  style?: CSSProperties;
};

/**
 * Dashed highlight with a centered paperclip pill shown while files are dragged over a drop target.
 * It ignores the pointer, so the drag keeps targeting the content under it, and it is hidden from
 * assistive technology: dropping is a pointer-only shortcut for the attach button.
 */
export function DropOverlay({ label, blockedReason, placement, style }: DropOverlayProps) {
  const blocked = blockedReason !== undefined;
  const inset = placement === "inset";
  return (
    <div
      className={cn(
        "pointer-events-none z-(--aidex-z-overlay) grid place-items-center border-2 border-dashed p-4",
        // Over the composer it is solid, so the draft does not show through the pill; over a page it is a light tint.
        inset ? "absolute inset-0 rounded-[inherit] bg-popover" : "fixed rounded-3xl",
        blocked ? "border-input" : "border-primary/60",
        !inset && (blocked ? "bg-background/40" : "bg-primary/5"),
      )}
      style={style}
      aria-hidden="true"
      data-aidex-drop-overlay=""
    >
      <span className="inline-flex max-w-full items-center gap-2 rounded-4xl border bg-popover px-4 py-2 text-sm font-medium text-foreground shadow-(--aidex-popup-shadow)">
        {blocked ? (
          <AlertTriangleIcon className="size-4 shrink-0 text-warning" />
        ) : (
          <PaperclipIcon className="size-4 shrink-0 text-accent-text" />
        )}
        <span className="min-w-0 wrap-anywhere">{blocked ? blockedReason : label}</span>
      </span>
    </div>
  );
}
