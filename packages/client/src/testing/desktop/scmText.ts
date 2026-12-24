// Line diffs of the mock repository's small texts, in the form the daemon gives them.
import type { ScmHunk } from "../../dto/scm";

const CONTEXT = 3;
/** `hunk` is the place of a changed line's hunk in the patch; unchanged lines have none. */
type Line = { mark: " " | "-" | "+"; text: string; hunk?: number };

const linesOf = (text: string | null): string[] => text?.match(/[^\n]*\n|[^\n]+$/g) ?? [];

/** The lines of both texts, the unchanged ones once. */
function compare(before: string | null, after: string | null): Line[] {
  const [old, next] = [linesOf(before), linesOf(after)];
  // Longest common tails, from the end: `common[i][j]` of the lines after `i` and `j`.
  const common = Array.from({ length: old.length + 1 }, () => Array<number>(next.length + 1).fill(0));
  for (let i = old.length - 1; i >= 0; i--)
    for (let j = next.length - 1; j >= 0; j--)
      common[i][j] =
        old[i] === next[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
  const lines: Line[] = [];
  for (let i = 0, j = 0; i < old.length || j < next.length; ) {
    if (i < old.length && j < next.length && old[i] === next[j]) {
      lines.push({ mark: " ", text: old[i++] });
      j++;
    } else if (j >= next.length || (i < old.length && common[i + 1][j] >= common[i][j + 1]))
      lines.push({ mark: "-", text: old[i++] });
    else lines.push({ mark: "+", text: next[j++] });
  }
  let [hunk, last] = [-1, Number.NEGATIVE_INFINITY];
  lines.forEach((line, index) => {
    if (line.mark === " ") return;
    if (index - last > 2 * CONTEXT + 1) hunk++;
    [line.hunk, last] = [hunk, index];
  });
  return lines;
}

const count = (lines: readonly Line[], mark: Line["mark"]) =>
  lines.filter((line) => line.mark === mark).length;

export type TextDiff = { text: string; additions: number; deletions: number; hunks: ScmHunk[] };

/** The patch of one file; `null` is no such file. */
export function diffTexts(path: string, before: string | null, after: string | null): TextDiff {
  const lines = compare(before, after);
  const hunks: ScmHunk[] = [];
  let text = `diff --git a/${path} b/${path}\n`;
  if (before === null) text += "new file mode 100644\n";
  if (after === null) text += "deleted file mode 100644\n";
  text += `--- ${before === null ? "/dev/null" : `a/${path}`}\n`;
  text += `+++ ${after === null ? "/dev/null" : `b/${path}`}\n`;
  for (let index = 0; lines.some((line) => line.hunk === index); index++) {
    const first = lines.findIndex((line) => line.hunk === index);
    const last = lines.findLastIndex((line) => line.hunk === index);
    const start = Math.max(0, first - CONTEXT);
    const shown = lines.slice(start, last + CONTEXT + 1);
    const above = lines.slice(0, start);
    const place = (other: "-" | "+") => {
      const size = shown.filter(({ mark }) => mark !== other).length;
      const skipped = above.filter(({ mark }) => mark !== other).length;
      return { start: skipped + Number(size > 0), size };
    };
    const [old, next] = [place("+"), place("-")];
    hunks.push({
      index,
      old_start: old.start,
      old_lines: old.size,
      new_start: next.start,
      new_lines: next.size,
    });
    text += `@@ -${old.start},${old.size} +${next.start},${next.size} @@\n`;
    for (const { mark, text: line } of shown) text += mark + line;
  }
  return { text, additions: count(lines, "+"), deletions: count(lines, "-"), hunks };
}

/** `before` with the hunks that `take` accepts applied. */
export const applyHunks = (
  before: string | null,
  after: string | null,
  take: (hunk: number) => boolean,
): string =>
  compare(before, after)
    .filter(({ mark, hunk }) => hunk === undefined || mark === (take(hunk) ? "+" : "-"))
    .map(({ text }) => text)
    .join("");
