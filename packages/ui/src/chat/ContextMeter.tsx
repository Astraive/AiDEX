import { cn } from "cn";
import { formatTokens } from "./format";

export type ContextMeterProps = {
  /** Tokens in the conversation now. */
  used: number | undefined;
  /** Tokens the model can take. */
  limit: number | undefined;
  /** Adds "62%" next to the ring. */
  showPercent?: boolean;
  className?: string;
};

const RADIUS = 7;
const LENGTH = 2 * Math.PI * RADIUS;

/** Whole percent of the context in use, or null when either number is missing. */
export function contextPercent(used: number | undefined, limit: number | undefined): number | null {
  if (used === undefined || limit === undefined || !Number.isFinite(used) || !(limit > 0)) return null;
  return Math.min(100, Math.max(0, Math.round((used / limit) * 100)));
}

/** How full the model's context is, as a small ring. Nothing shows while the numbers are not known. */
export function ContextMeter({ used, limit, showPercent = false, className }: ContextMeterProps) {
  const percent = contextPercent(used, limit);
  if (percent === null) return null;
  const words = `${percent}% of the context used, ${formatTokens(used!)} of ${formatTokens(limit!)} tokens`;
  const tone = percent >= 95 ? "text-destructive" : percent >= 80 ? "text-warning" : "text-muted-foreground";
  return (
    <span
      role="meter"
      aria-label="Context"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      aria-valuetext={words}
      title={words}
      className={cn("inline-flex shrink-0 items-center gap-1.5 text-xs tabular-nums", tone, className)}
    >
      <svg viewBox="0 0 18 18" aria-hidden="true" className="size-4.5 -rotate-90 fill-none stroke-2">
        <circle cx="9" cy="9" r={RADIUS} className="stroke-border" />
        <circle
          cx="9"
          cy="9"
          r={RADIUS}
          className="stroke-current"
          strokeLinecap="round"
          strokeDasharray={`${(percent / 100) * LENGTH} ${LENGTH}`}
        />
      </svg>
      {showPercent ? `${percent}%` : null}
      {/* A color is not enough on its own to say that space is running out. */}
      {percent >= 80 ? <span className="font-medium">{percent >= 95 ? "Almost full" : "Filling up"}</span> : null}
    </span>
  );
}
