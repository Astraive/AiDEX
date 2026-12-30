/** How far an approval reaches. */
export type ApprovalScope = "once" | "session" | "workspace" | "always";
export type ApprovalStatus = "pending" | "approved" | "denied" | "expired";

export const SCOPE: Record<ApprovalScope, { approve: string; approved: string; reach: string }> = {
  once: { approve: "Approve once", approved: "Approved once", reach: "Only this request" },
  session: { approve: "Approve for this chat", approved: "Approved for this chat", reach: "Every request like this in this chat" },
  workspace: {
    approve: "Approve for this project",
    approved: "Approved for this project",
    reach: "Every request like this in this project",
  },
  always: { approve: "Always approve", approved: "Always approved", reach: "Every request like this from now on, in every project" },
};

/** Presses on a card that just appeared are not meant for it: they were aimed at what was there before. */
export const SETTLE_MS = 300;

/**
 * Whether a press may act. `startedAt` is when the button or the key went down, not when it came up again.
 * `readyAt` is when what the card says now could first be seen, or when the card was last pressed; undefined
 * means that it has not been drawn yet.
 */
export function pressCounts(startedAt: number, readyAt: number | undefined): boolean {
  return readyAt !== undefined && startedAt - readyAt >= SETTLE_MS;
}

/**
 * When a press was made: the time its event carries, because a busy page gets the event late. An event from
 * a clock that does not agree with the page's counts from now.
 */
export function pressStart(eventTime: number, now: number): number {
  const late = now - eventTime;
  return late > 0 && late < 10_000 ? eventTime : now;
}

/** Whether two values made of texts, numbers, lists and plain objects say the same. */
export function sameContent(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null || Array.isArray(a) !== Array.isArray(b)) return false;
  const before = new Map(Object.entries(a));
  const after = Object.entries(b);
  return before.size === after.length && after.every(([key, value]) => before.has(key) && sameContent(before.get(key), value));
}

/** Why the request cannot be approved right now, in the order the reader should fix it. Null when it can. */
export function approvalBlock(state: {
  expired: boolean;
  complete: boolean;
  missing: boolean;
  changesShown: boolean;
}): "expired" | "incomplete" | "missing" | "loading" | null {
  if (state.expired) return "expired";
  if (!state.complete) return "incomplete";
  if (state.missing) return "missing";
  if (!state.changesShown) return "loading";
  return null;
}

export type DrawableChange = {
  kind: "changed" | "created" | "deleted";
  additions: number;
  deletions: number;
  /** How many lines the diff view draws for it. */
  lines: number;
};

const HUNK = /^@@ -\d+(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(.*)$/;

/**
 * What a patch does to `path`, when a diff view shows all of it. A diff view draws the changed lines and
 * nothing else, so a patch that names another file, moves the file, changes whether it can be run, or holds
 * any line that is not part of a change gets null: it is then shown as text, exactly as it is.
 */
export function drawableChange(patch: string, path: string): DrawableChange | null {
  const lines = patch.split("\n");
  if (lines.at(-1) === "") lines.pop();
  const target = path.replaceAll("\\", "/");
  const isTarget = (name: string) => name !== "" && (target === name || target.endsWith(`/${name}`));
  let at = 0;
  const take = (pattern: RegExp): RegExpMatchArray | null => {
    const match = lines[at]?.match(pattern) ?? null;
    if (match) at += 1;
    return match;
  };

  const header = take(/^diff --git a\/(.+) b\/\1$/);
  if (header && !isTarget(header[1])) return null;
  const made = header && take(/^new file mode 100644$/);
  const removed = header && take(/^deleted file mode \d{6}$/);
  if (header) take(/^index [0-9a-f]+\.\.[0-9a-f]+(?: \d{6})?$/);

  const before = take(/^--- (.+)$/)?.[1];
  const after = take(/^\+\+\+ (.+)$/)?.[1];
  if (before === undefined || after === undefined) return null;
  const created = before === "/dev/null";
  const deleted = after === "/dev/null";
  if ((created && deleted) || (made && !created) || (removed && !deleted)) return null;
  if (!created && !isTarget(before) && !(before.startsWith("a/") && isTarget(before.slice(2)))) return null;
  if (!deleted && !isTarget(after) && !(after.startsWith("b/") && isTarget(after.slice(2)))) return null;

  let additions = 0;
  let deletions = 0;
  let context = 0;
  let end = 0;
  while (at < lines.length) {
    const hunk = take(HUNK);
    if (!hunk) return null;
    let oldLines = Number(hunk[1] ?? 1);
    let newLines = Number(hunk[3] ?? 1);
    // The line of a hunk is drawn where it stands for lines that were left out, and nowhere else.
    const before = Number(hunk[2]) - (newLines === 0 ? 0 : 1);
    if (hunk[4].trim() !== "" && before <= end) return null;
    end = before + newLines;
    while (oldLines > 0 || newLines > 0) {
      const sign = lines[at]?.[0];
      if (sign === "+") additions += 1;
      else if (sign === "-") deletions += 1;
      else if (sign === " ") context += 1;
      else return null;
      if (sign !== "+") oldLines -= 1;
      if (sign !== "-") newLines -= 1;
      if (oldLines < 0 || newLines < 0) return null;
      at += 1;
      take(/^\\ No newline at end of file$/);
    }
  }
  if (additions + deletions === 0) return null;
  return {
    kind: created ? "created" : deleted ? "deleted" : "changed",
    additions,
    deletions,
    lines: additions + deletions + context,
  };
}
