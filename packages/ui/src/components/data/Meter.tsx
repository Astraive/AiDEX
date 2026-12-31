import type { ComponentPropsWithRef, ReactNode } from "react";
import { Meter as MeterRoot, MeterIndicator, MeterLabel, MeterTrack } from "@ui-sdk/react/meter";
import { AlertTriangleIcon, XCircleIcon } from "../../icons/interface";
import { cx } from "../../utils/cx";
import { toNonNegative, toRatio } from "./chart";

export type MeterTone = "accent" | "success" | "warning" | "danger";

export type MeterProps = Omit<ComponentPropsWithRef<"div">, "children"> & {
  /** Visible name, also the meter's accessible name, e.g. "Drive storage". */
  label: ReactNode;
  value: number;
  max?: number;
  /** Human-readable reading, e.g. "312 GB of 1 TB"; defaults to a percentage. */
  valueText?: string;
  /** Fixed tone. Without it the tone follows `warnAt` / `dangerAt`, for meters where high is bad. */
  tone?: MeterTone;
  /** Fraction of `max` from which the meter shows warning (default 0.75). */
  warnAt?: number;
  /** Fraction of `max` from which the meter shows danger (default 0.9). */
  dangerAt?: number;
};

function toneFor(ratio: number, warnAt: number, dangerAt: number): MeterTone {
  if (ratio >= dangerAt) return "danger";
  if (ratio >= warnAt) return "warning";
  return "accent";
}

// The track is a dim step of the fill's own hue, so the state reads across the whole bar.
const TONE: Record<MeterTone, { track: string; fill: string }> = {
  accent: { track: "bg-primary/20", fill: "bg-primary" },
  success: { track: "bg-success/20", fill: "bg-success" },
  warning: { track: "bg-warning/20", fill: "bg-warning" },
  danger: { track: "bg-destructive/20", fill: "bg-destructive" },
};

/** Labelled usage bar for a single value against a limit, such as disk or memory use. */
export function Meter({
  label,
  value,
  max = 100,
  valueText,
  tone,
  warnAt = 0.75,
  dangerAt = 0.9,
  className,
  ...props
}: MeterProps) {
  const ratio = toRatio(value, max);
  const safeMax = Number.isFinite(max) && max > 0 ? max : 1;
  const resolvedTone = tone ?? toneFor(ratio, warnAt, dangerAt);
  const reading = valueText ?? `${Math.round(ratio * 100)}%`;
  // Each elevated tone has its own shape, so it never relies on color alone. A tone that comes from the
  // thresholds is also spoken. A caller that fixes the tone says what it means in `valueText`.
  const Alert = resolvedTone === "warning" ? AlertTriangleIcon : resolvedTone === "danger" ? XCircleIcon : null;
  const word = tone ? null : resolvedTone === "warning" ? "warning" : resolvedTone === "danger" ? "critical" : null;
  const spoken = word ? `${reading}, ${word}` : reading;

  // A meter's children are presentational, so the label and reading are announced once,
  // as the meter's name and value text.
  return (
    <MeterRoot
      // Without a limit there is nothing to be part of: the bar stays empty, as the 0% says.
      value={max > 0 ? Math.min(toNonNegative(value), safeMax) : 0}
      max={safeMax}
      getValueLabel={() => spoken}
      data-tone={resolvedTone}
      className={cx("flex min-w-0 flex-col gap-(--aidex-space-2)", className)}
      {...props}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-x-(--aidex-space-3) text-sm wrap-anywhere">
        <MeterLabel className="min-w-0 font-medium">{label}</MeterLabel>
        <span className="inline-flex items-center gap-(--aidex-space-1) text-(--aidex-color-text-secondary)">
          {Alert ? (
            <Alert size={14} className={resolvedTone === "warning" ? "text-warning" : "text-destructive"} />
          ) : null}
          {reading}
        </span>
      </div>
      <MeterTrack className={cx("h-2 overflow-hidden rounded-full", TONE[resolvedTone].track)}>
        <MeterIndicator className={cx("h-full rounded-full transition-[width]", TONE[resolvedTone].fill)} />
      </MeterTrack>
    </MeterRoot>
  );
}
