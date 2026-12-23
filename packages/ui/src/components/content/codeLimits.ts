/** Longer code stays plain: its many colored parts would slow the page down. */
export const CODE_LIMIT = 60_000;
/** Code is colored a few lines per frame. A line cannot be split, so a very long one would block the page. */
export const LINE_LIMIT = 2000;

/** Whether code can be colored without slowing the page down. */
export function canColor(code: string): boolean {
  if (code.length > CODE_LIMIT) return false;
  let start = 0;
  while (code.length - start > LINE_LIMIT) {
    const end = code.indexOf("\n", start);
    if (end < 0 || end - start > LINE_LIMIT) return false;
    start = end + 1;
  }
  return true;
}
