/**
 * Whether a read succeeded and found nothing. A read that failed, has not finished, or never ran (no
 * AiDEX Core) is not empty: saying "nothing here" then would look like lost data.
 */
export function readEmpty<T>(
  query: { data: T | undefined; error: unknown },
  items: (data: T) => readonly unknown[],
): boolean {
  return !query.error && query.data !== undefined && items(query.data).length === 0;
}
