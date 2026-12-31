import { useEffect, useRef, useState } from "react";
import { call, type RpcResult } from "@aidex/client/rpc";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useBridgeQuery } from "../../hooks/useBridgeQuery";

/** Matches asked for per "Show more". */
const PAGE = 20;
/** A search looks through this many pages of the drive at most before it asks whether to go on. */
const MAX_CALLS = 10;
/** Typing is not searched letter by letter. */
const DEBOUNCE_MS = 200;

export type ThreadMatch = RpcResult<"conversation.search">["matches"][number];

export type ThreadSearch = {
  matches: ThreadMatch[];
  /** Older threads remain to look at. */
  more: boolean;
  /** Nothing is searched while the vault is locked. */
  locked: boolean;
};

/**
 * `conversation.search` for what is typed, over every thread of the drive. It follows the cursor
 * until `wanted` threads pass `keep`, since a page may hold none, and reads on for "Show more".
 */
export function useThreadSearch(
  typed: string,
  /** Names what `archived` and `keep` select, so each choice has results of its own. */
  choice: string,
  archived: boolean | undefined,
  keep: (match: ThreadMatch) => boolean,
) {
  const { connectionKey, daemonRunning } = useAidexStatus();
  const [query, setQuery] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setQuery(typed.trim()), typed.trim() ? DEBOUNCE_MS : 0);
    return () => clearTimeout(timer);
  }, [typed]);
  const [wanted, setWanted] = useState(PAGE);
  useEffect(() => setWanted(PAGE), [query, choice]);
  const keepRef = useRef(keep);
  keepRef.current = keep;
  const search = useBridgeQuery(
    async (): Promise<ThreadSearch> => {
      const matches: ThreadMatch[] = [];
      let cursor: string | undefined;
      for (let calls = 0; calls < MAX_CALLS && matches.length < wanted; calls += 1) {
        const page = await call("conversation.search", {
          query,
          cursor,
          limit: PAGE,
          ...(archived === undefined ? {} : { archived }),
        });
        if (page.locked) return { matches: [], more: false, locked: true };
        matches.push(...page.matches.filter(keepRef.current));
        cursor = page.next_cursor;
        if (!cursor) break;
      }
      return { matches, more: cursor !== undefined, locked: false };
    },
    `thread-search|${connectionKey}|${choice}|${query}`,
    daemonRunning && query !== "",
  );
  const { refetch } = search;
  const read = useRef(wanted);
  useEffect(() => {
    if (wanted > read.current) refetch();
    read.current = wanted;
  }, [wanted, refetch]);
  return { ...search, query, showMore: () => setWanted((count) => count + PAGE) };
}
