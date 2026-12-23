/** Rows shown at once when a list opens; the newest ones, so the reader sees the end right away. */
export const FIRST_ROWS = 24;
/** Older rows added per frame after that, few enough to leave time for typing and scrolling. */
export const ROWS_PER_FRAME = 8;
/** Rows drawn as one unit, so that a new word at the end does not go through every row before it. */
const BLOCK_ROWS = 50;

/**
 * Index of the first row to show. `firstKey` is the topmost row shown so far: rows added after it are
 * shown at once, rows loaded above it wait their turn. Without it, or when that row is gone, only the
 * last `FIRST_ROWS` show, or enough of them to include `mustShow`.
 */
export function firstMountedRow(keys: readonly string[], firstKey: string | undefined, mustShow?: string): number {
  if (firstKey !== undefined) {
    const index = keys.indexOf(firstKey);
    if (index >= 0) return index;
  }
  const last = Math.max(0, keys.length - FIRST_ROWS);
  const wanted = mustShow === undefined ? -1 : keys.indexOf(mustShow);
  return wanted < 0 ? last : Math.max(0, Math.min(last, wanted - ROWS_PER_FRAME));
}

/** Where the list starts one frame later. */
export function nextMountedRow(start: number): number {
  return Math.max(0, start - ROWS_PER_FRAME);
}

export type RowBlock = { id: number; from: number; to: number };

/**
 * Splits the rows from `start` to `end` into blocks. The blocks are counted from `origin`, a row that stays
 * in the list, so history added at the top gets blocks of its own and leaves the others as they are.
 */
export function rowBlocks(start: number, end: number, origin: number): RowBlock[] {
  const blocks: RowBlock[] = [];
  for (let from = start; from < end; ) {
    const id = Math.floor((from - origin) / BLOCK_ROWS);
    const to = Math.min(end, origin + (id + 1) * BLOCK_ROWS);
    blocks.push({ id, from, to });
    from = to;
  }
  return blocks;
}
