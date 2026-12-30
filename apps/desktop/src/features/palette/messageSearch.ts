// Reading `conversation.search` page by page. The daemon opens one history after another, so a page
// can take seconds on a USB drive: only one is ever asked for at a time, and what is no longer wanted
// is dropped as soon as the page under way has arrived.
import type { RpcResult } from "@aidex/client/rpc";

export type ConversationSearchPage = RpcResult<"conversation.search">;

export type MessageMatch = ConversationSearchPage["matches"][number];

/** `locked`: the drive is locked, so nothing was searched and nothing found earlier is kept. */
export type Progress = { matches: readonly MessageMatch[]; searching: boolean; locked: boolean };

export type SearchRun = {
  /** The page after `cursor`, or the first. */
  read: (cursor: string | undefined) => Promise<ConversationSearchPage>;
  /** Stop once this many were found. */
  wanted: number;
  /** False once the user typed something else, stopped, or closed the palette. */
  isCurrent: () => boolean;
  onProgress: (progress: Progress) => void;
};

export async function readMatches({ read, wanted, isCurrent, onProgress }: SearchRun): Promise<void> {
  let cursor: string | undefined;
  const matches: MessageMatch[] = [];
  do {
    if (!isCurrent()) return;
    const page = await read(cursor);
    if (!isCurrent()) return;
    if (page.locked) return onProgress({ matches: [], searching: false, locked: true });
    matches.push(...page.matches);
    cursor = page.next_cursor;
    onProgress({ matches: [...matches], searching: Boolean(cursor) && matches.length < wanted, locked: false });
  } while (cursor && matches.length < wanted);
}

/** Runs one job after another, so that a new search waits for the page of the one before. */
export function oneAtATime(): (job: () => Promise<void>) => Promise<void> {
  let last: Promise<unknown> = Promise.resolve();
  return (job) => {
    const next = last.catch(() => undefined).then(job);
    last = next;
    return next;
  };
}
