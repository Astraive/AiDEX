/** "840 ms", "12s", "3m 05s", "1h 02m"; empty for a value that is not a time. */
export function formatDuration(milliseconds: number): string {
  if (!Number.isFinite(milliseconds) || milliseconds < 0) return "";
  if (milliseconds < 1000) return `${Math.round(milliseconds)} ms`;
  const seconds = Math.floor(milliseconds / 1000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${pad(seconds % 60)}s`;
  return `${Math.floor(minutes / 60)}h ${pad(minutes % 60)}m`;
}

/** Time left on a clock, "4:05" or "1:02:09"; never below "0:00". */
export function formatCountdown(milliseconds: number): string {
  const seconds = Math.max(0, Math.ceil(milliseconds / 1000));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(seconds % 60)}` : `${minutes}:${pad(seconds % 60)}`;
}

/** "950", "12.4k", "1.2M". */
export function formatTokens(count: number): string {
  if (!Number.isFinite(count) || count < 0) return "";
  if (count < 1000) return String(Math.round(count));
  // Rounded first, so 999,960 reads "1M" and not "1000k".
  const thousands = Math.round(count / 100) / 10;
  if (thousands < 1000) return `${thousands}k`;
  return `${Math.round(count / 100_000) / 10}M`;
}

/** Cost from millionths of a dollar: "$0.42", and "<$0.01" for less than a cent. */
export function formatCost(microUsd: number): string {
  if (!Number.isFinite(microUsd) || microUsd < 0) return "";
  if (microUsd === 0) return "$0.00";
  if (microUsd < 10_000) return "<$0.01";
  return `$${(microUsd / 1_000_000).toFixed(2)}`;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}
