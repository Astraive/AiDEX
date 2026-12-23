import { cn } from "cn";
import { formatCost, formatDuration, formatTokens } from "./format";

export type UsageLineProps = {
  /** Leave a number out when it is not known; it is then left out here too, never shown as zero. */
  inputTokens?: number;
  outputTokens?: number;
  cachedTokens?: number;
  /** Millionths of a dollar. */
  costMicroUsd?: number;
  durationMs?: number;
  model?: string;
  className?: string;
};

/** What a reply used, e.g. "12.4k in · 1.2k out · 8k cached · $0.03 · 14s". */
export function UsageLine({ inputTokens, outputTokens, cachedTokens, costMicroUsd, durationMs, model, className }: UsageLineProps) {
  const parts = [
    model,
    inputTokens === undefined ? undefined : `${formatTokens(inputTokens)} in`,
    outputTokens === undefined ? undefined : `${formatTokens(outputTokens)} out`,
    cachedTokens === undefined ? undefined : `${formatTokens(cachedTokens)} cached`,
    costMicroUsd === undefined ? undefined : formatCost(costMicroUsd),
    durationMs === undefined ? undefined : formatDuration(durationMs),
  ].filter(Boolean);
  if (parts.length === 0) return null;
  return <p className={cn("min-w-0 text-xs text-muted-foreground tabular-nums", className)}>{parts.join(" · ")}</p>;
}
