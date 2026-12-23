import type { ComponentPropsWithRef, ReactNode } from "react";
import { cx } from "../../utils/cx";
import { CHART_COLOR_COUNT, formatNumber, toNonNegative, type ChartColor } from "./chart";

export type MeterSegment = {
  label: string;
  value: number;
  /** Chart slot; defaults to the segment's position so colors follow a fixed order. */
  color?: ChartColor;
};

export type SegmentedMeterProps = Omit<ComponentPropsWithRef<"figure">, "children"> & {
  /** Visible name, also the figure's accessible name, e.g. "Drive storage". */
  label: ReactNode;
  segments: readonly MeterSegment[];
  /** Capacity the segments fill; space past their total shows as the unfilled track. */
  max: number;
  /** Summary beside the label, e.g. "640 GB of 1 TB used". */
  valueText?: ReactNode;
  /** Adds a legend entry for the unfilled track, e.g. "Free". */
  remainderLabel?: string;
  /** Formats legend values; defaults to a grouped number. */
  formatValue?: (value: number) => string;
};

type Part = { label: string; value: number; color: ChartColor };

const FILL: Record<ChartColor, string> = {
  1: "bg-chart-1",
  2: "bg-chart-2",
  3: "bg-chart-3",
  4: "bg-chart-4",
  5: "bg-chart-5",
  6: "bg-chart-6",
};
const UNFILLED = "bg-(--aidex-color-surface-strong)";
const SWATCH = "size-2.5 shrink-0 rounded-[3px]";

// Colors are never cycled: past the last slot, the tail folds into "Other".
function toParts(segments: readonly MeterSegment[]): Part[] {
  const parts = segments.map((segment, index) => ({
    label: segment.label,
    value: toNonNegative(segment.value),
    color: segment.color ?? (((index % CHART_COLOR_COUNT) + 1) as ChartColor),
  }));
  if (parts.length <= CHART_COLOR_COUNT) return parts;
  const head = parts.slice(0, CHART_COLOR_COUNT - 1);
  const rest = parts.slice(CHART_COLOR_COUNT - 1).reduce((sum, part) => sum + part.value, 0);
  return [...head, { label: "Other", value: rest, color: CHART_COLOR_COUNT }];
}

/** Stacked bar showing how a capacity breaks down, with a text legend of every segment. */
export function SegmentedMeter({
  label,
  segments,
  max,
  valueText,
  remainderLabel,
  formatValue = (value) => formatNumber(value),
  className,
  ...props
}: SegmentedMeterProps) {
  const parts = toParts(segments);
  const total = parts.reduce((sum, part) => sum + part.value, 0);
  const remainder = Math.max(toNonNegative(max) - total, 0);

  return (
    <figure className={cx("flex min-w-0 flex-col gap-(--aidex-space-3)", className)} {...props}>
      <figcaption className="flex flex-wrap items-baseline justify-between gap-x-(--aidex-space-3) text-sm wrap-anywhere">
        <span className="min-w-0 font-medium">{label}</span>
        {valueText ? <span className="text-(--aidex-color-text-secondary)">{valueText}</span> : null}
      </figcaption>
      {/* The legend carries every value as text, so the bar itself is hidden from assistive technology.
          The 2px gap lets the surface separate touching segments instead of drawn borders. */}
      <div className="flex h-2.5 gap-0.5 overflow-hidden rounded-full" aria-hidden="true">
        {parts.map((part, index) =>
          part.value > 0 ? (
            <span key={`${part.label}-${index}`} className={cx("min-w-0 basis-0", FILL[part.color])} style={{ flexGrow: part.value }} />
          ) : null,
        )}
        {remainder > 0 ? <span className={cx("min-w-0 basis-0", UNFILLED)} style={{ flexGrow: remainder }} /> : null}
      </div>
      <dl className="flex flex-wrap gap-x-(--aidex-space-5) gap-y-(--aidex-space-2) text-xs wrap-anywhere">
        {parts.map((part, index) => (
          <div key={`${part.label}-${index}`} className="inline-flex min-w-0 items-center gap-(--aidex-space-2)">
            <dt className="inline-flex items-center gap-(--aidex-space-2) text-(--aidex-color-text-secondary)">
              <span className={cx(SWATCH, FILL[part.color])} aria-hidden="true" />
              {part.label}
            </dt>
            <dd>{formatValue(part.value)}</dd>
          </div>
        ))}
        {remainderLabel ? (
          <div className="inline-flex min-w-0 items-center gap-(--aidex-space-2)">
            <dt className="inline-flex items-center gap-(--aidex-space-2) text-(--aidex-color-text-secondary)">
              <span className={cx(SWATCH, UNFILLED)} aria-hidden="true" />
              {remainderLabel}
            </dt>
            <dd>{formatValue(remainder)}</dd>
          </div>
        ) : null}
      </dl>
    </figure>
  );
}
