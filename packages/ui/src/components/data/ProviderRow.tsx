import type { ComponentPropsWithRef, ReactNode } from "react";
import { BrandIcon } from "../../icons/brands/BrandIcon";
import { AlertTriangleIcon, XCircleIcon } from "../../icons/interface";
import { cx } from "../../utils/cx";
import { Item } from "../ui/item";
import { ROW_HOVER, ROW_ITEM } from "./surface";

export type ProviderRowTone = "success" | "warning" | "danger" | "neutral";

export type ProviderRowProps = Omit<ComponentPropsWithRef<"li">, "title" | "onSelect" | "children"> & {
  /** Brand glyph key for the leading tile; unknown keys show a monogram of `title`. */
  brand: string;
  title: string;
  /** Short version or kind tag shown in monospace after the title. */
  version?: string;
  /** Status headline such as "Available" or "Not authenticated". */
  headline: string;
  /** Extra detail appended to the headline after " · ". */
  detail?: string;
  /** Status tone; `warning` and `danger` add their own icon next to the headline that names the status. */
  tone: ProviderRowTone;
  selected?: boolean;
  /** Mutes the row (for example a disabled account); it stays selectable and its text stays readable. */
  disabled?: boolean;
  /** Small `Badge`s after the title. */
  badges?: ReactNode;
  /** Independent controls such as an enable `Switch`, kept outside the select button. */
  trailing?: ReactNode;
  onSelect: () => void;
};

const HEADLINE: Record<ProviderRowTone, string> = {
  success: "text-(--aidex-color-text-secondary)",
  neutral: "text-(--aidex-color-text-secondary)",
  warning: "text-warning",
  danger: "text-destructive",
};

/** Provider or runtime entry in a providers list: brand tile, name, version, status line, and trailing controls. */
export function ProviderRow({
  brand,
  title,
  version,
  headline,
  detail,
  tone,
  selected = false,
  disabled = false,
  badges,
  trailing,
  onSelect,
  className,
  ...props
}: ProviderRowProps) {
  const StatusIcon = tone === "warning" ? AlertTriangleIcon : tone === "danger" ? XCircleIcon : null;
  return (
    <li
      data-disabled={disabled || undefined}
      className={cx(
        "flex min-w-0 items-center gap-(--aidex-space-2) border-b border-border",
        ROW_HOVER,
        // The inset bar is a non-color cue for the current row, alongside the tint.
        selected && "bg-muted shadow-[inset_2px_0_0_var(--aidex-color-accent)] hover:bg-muted",
        className,
      )}
      {...props}
    >
      <Item
        render={
          // Named by what it shows, so a voice user can say what they read; `aria-pressed` says it selects.
          <button type="button" aria-pressed={selected} onClick={onSelect} />
        }
        className={cx(ROW_ITEM, "cursor-pointer px-(--aidex-space-3)")}
      >
        {/* A muted row has a dashed, colorless tile. Its text keeps full strength, so it stays readable. */}
        <span
          className={cx(
            "grid size-(--aidex-control-md) shrink-0 place-items-center rounded-(--aidex-radius-sm) border border-(--aidex-color-border-subtle) bg-(--aidex-color-surface-strong)",
            disabled && "border-dashed border-(--aidex-color-border-strong) bg-transparent grayscale",
          )}
        >
          {/* Unknown brands show a monogram of the row title; the button's own label names the row. */}
          <BrandIcon brand={brand} monogramLabel={title} size={20} tone={disabled ? "mono" : "brand"} aria-hidden />
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-(--aidex-space-0-5)">
          <span className="flex min-w-0 flex-wrap items-center gap-x-(--aidex-space-2)">
            <span
              className={cx(
                "min-w-0 text-sm leading-snug font-medium wrap-break-word",
                disabled && "text-muted-foreground",
              )}
            >
              {title}
            </span>
            {version ? (
              <code className="min-w-0 font-mono text-(length:--aidex-text-2xs) wrap-anywhere text-muted-foreground">
                {version}
              </code>
            ) : null}
            {badges ? (
              <span className="inline-flex flex-wrap gap-(--aidex-space-1)">
                {badges}
              </span>
            ) : null}
          </span>
          <span className="flex min-w-0 items-start gap-(--aidex-space-2) text-xs text-muted-foreground">
            {StatusIcon ? <StatusIcon size={14} className={cx("mt-px shrink-0", HEADLINE[tone])} /> : null}
            <span className="min-w-0 wrap-break-word">
              <span className={HEADLINE[tone]}>{headline}</span>
              {detail ? <span> · {detail}</span> : null}
            </span>
          </span>
        </span>
      </Item>
      {trailing ? (
        <span className="inline-flex shrink-0 items-center gap-(--aidex-space-2) pr-(--aidex-space-3)">{trailing}</span>
      ) : null}
    </li>
  );
}
