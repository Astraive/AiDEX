import type { ComponentPropsWithRef, ReactNode } from "react";
import { cx } from "../../utils/cx";
import { formatNumber, toNonNegative, toRatio } from "./chart";

export type BarDatum = {
  label: string;
  value: number;
  /** Emphasizes this bar; the others recede to gray. */
  highlight?: boolean;
};

export type BarChartProps = Omit<ComponentPropsWithRef<"figure">, "children"> & {
  /** Names what is plotted, e.g. "Tokens per second by quantization"; also the accessible name. */
  caption: ReactNode;
  /** Visually hides the caption when a nearby heading already names the chart. */
  hideCaption?: boolean;
  data: readonly BarDatum[];
  /** Appended to each formatted value, e.g. "tok/s". */
  unit?: string;
  /** Scale maximum; defaults to the largest value. */
  max?: number;
  /** Formats each value label; overrides `unit`. */
  formatValue?: (value: number) => string;
};

/** Horizontal bar chart for comparing one measure across categories; every value is real text. */
export function BarChart({
  caption,
  hideCaption = false,
  data,
  unit,
  max,
  formatValue = (value) => formatNumber(value, unit),
  className,
  ...props
}: BarChartProps) {
  const scaleMax = max ?? Math.max(0, ...data.map((datum) => toNonNegative(datum.value)));
  const hasHighlight = data.some((datum) => datum.highlight);

  return (
    <figure className={cx("min-w-0", className)} {...props}>
      <figcaption className={hideCaption ? "sr-only" : "mb-(--aidex-space-4) text-sm font-semibold"}>{caption}</figcaption>
      {/* Label, bar, and value columns are shared by every row through subgrid, so bars start on one baseline. */}
      <dl className="grid grid-cols-[fit-content(40%)_minmax(0,1fr)_auto] gap-x-(--aidex-space-4) gap-y-(--aidex-space-1) text-sm">
        {data.map((datum, index) => {
          const muted = hasHighlight && !datum.highlight;
          return (
            <div
              key={`${datum.label}-${index}`}
              data-highlight={datum.highlight || undefined}
              // Weight, not just color, marks the emphasized bars.
              className={cx(
                "group/bar col-span-full grid grid-cols-subgrid items-center rounded-(--aidex-radius-sm) px-(--aidex-space-2) py-(--aidex-space-1) transition-colors hover:bg-foreground/3",
                datum.highlight && "font-semibold",
              )}
            >
              <dt className={cx("min-w-0 wrap-anywhere", !datum.highlight && "text-(--aidex-color-text-secondary)")}>
                {datum.label}
              </dt>
              <dd className="col-[2/-1] grid grid-cols-subgrid items-center">
                {/* Hairline baseline; bars grow from it with a square base and a rounded data end. */}
                <span className="flex h-3 border-l border-(--aidex-color-border-strong)" aria-hidden="true">
                  <span
                    className={cx(
                      "rounded-r-(--aidex-radius-xs) transition-[width,filter] group-hover/bar:brightness-115",
                      muted ? "bg-muted-foreground/55" : "bg-chart-1",
                    )}
                    style={{ width: `${toRatio(datum.value, scaleMax) * 100}%` }}
                  />
                </span>
                <span className="text-right whitespace-nowrap tabular-nums">{formatValue(datum.value)}</span>
              </dd>
            </div>
          );
        })}
      </dl>
    </figure>
  );
}
