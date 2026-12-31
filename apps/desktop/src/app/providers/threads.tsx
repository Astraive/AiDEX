import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { ConversationList, SessionSummary } from "@aidex/client/dto/sessions";
import type { SpaceList, SpaceSummary } from "@aidex/client/dto/spaces";
import type { Workspace } from "@aidex/client/dto/workspace";
import type { AidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { windowPresence } from "../../hooks/presence";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useBridgeQuery } from "../../hooks/useBridgeQuery";
import { useNow } from "../../hooks/useNow";
import { usePoll } from "../../hooks/usePoll";
import { useRpc } from "../../hooks/useRpc";
import { groupThreads, type ThreadGroups } from "../../lib/threads";
import { useNavigation } from "./navigation";
import { useRunStarts } from "./runStarts";
import { useThreadUpdates } from "./threadUpdates";

/** One thing the sidebar lists: `items` is undefined until it was read, and after a failed read. */
export type Listed<T> = { items: readonly T[] | undefined; error: AidexError | null };

type Threads = {
  threads: Listed<SessionSummary>;
  projects: Listed<Workspace>;
  /** Without the archived ones. */
  spaces: Listed<SpaceSummary>;
  /** Every space of the drive, also those that are archived or cannot be read. */
  allSpaces: SpaceList | undefined;
  groups: ThreadGroups;
  /** The drive has older threads than those read here; "All threads" has them. */
  truncated: boolean;
  /** When the run of a working thread began, by thread id. */
  runStarts: ReadonlyMap<string, number>;
  /** Read again now, after a change made here. */
  refresh: () => void;
  /** The user marked the open thread unread, so having it on screen no longer reads it. */
  keepUnread: (id: string) => void;
  /** Which projects and spaces the user folded or unfolded, by id. */
  folds: ReadonlyMap<string, boolean>;
  setFold: (id: string, open: boolean) => void;
};

/** `conversation.list` gives at most 100 at a time; a drive with more than 500 threads shows the newest. */
const PAGE_SIZE = 100;
const MAX_PAGES = 5;
/** While the event stream is down. */
const POLL_MS = 5000;
/** Ages in the rows and the end of a snooze are at most this late. */
const TICK_MS = 30_000;

/** The newest threads that are not archived, all of them with `Infinity`. */
export async function readThreads(maxPages = MAX_PAGES) {
  const threads = new Map<string, SessionSummary>();
  let offset: number | null = 0;
  for (let page = 0; page < maxPages && offset !== null; page += 1) {
    const read: ConversationList = await call("conversation.list", { archived: false, offset, limit: PAGE_SIZE });
    for (const thread of read.sessions) threads.set(thread.id, thread);
    offset = read.next_offset;
  }
  return { threads: [...threads.values()], truncated: offset !== null };
}

const ThreadsContext = createContext<Threads | null>(null);

/**
 * The threads, projects and spaces of the drive, for the sidebar and the header. They are read again
 * when an event says that one changed, wherever that happened. The reads do not count as use of the
 * vault, so an open window still lets it lock.
 */
export function ThreadsProvider({ children }: { children: ReactNode }) {
  const { connectionKey, daemonRunning } = useAidexStatus();
  const threads = useBridgeQuery(() => readThreads(), `${connectionKey}|threads`, daemonRunning);
  const projects = useRpc("workspace.list");
  const spaces = useRpc("space.list");
  const [runs, setRuns] = useState(0);
  const now = useNow(TICK_MS);

  const refetchThreads = threads.refetch;
  const refetchProjects = projects.refetch;
  const refetchSpaces = spaces.refetch;
  const refresh = useCallback(() => {
    refetchThreads();
    refetchProjects();
    refetchSpaces();
  }, [refetchThreads, refetchProjects, refetchSpaces]);
  const live = useThreadUpdates((types) => {
    if (types.has("task.started")) setRuns((count) => count + 1);
    refresh();
  });
  usePoll(refresh, POLL_MS, { enabled: daemonRunning && (!live || !!threads.error || !!projects.error) });

  const listed = threads.data?.threads;
  const runStarts = useRunStarts(listed, runs);
  const keepUnread = useReadOnView(listed, refetchThreads);
  const [folds, setFolds] = useState<ReadonlyMap<string, boolean>>(new Map());
  const setFold = useCallback((id: string, open: boolean) => setFolds((before) => new Map(before).set(id, open)), []);
  // Another drive has other projects.
  useEffect(() => setFolds(new Map()), [connectionKey]);

  const value = useMemo<Threads>(() => {
    const current = spaces.data?.spaces.filter(({ archived_at }) => archived_at === undefined);
    return {
      threads: { items: listed, error: threads.error },
      projects: { items: projects.data?.workspaces, error: projects.error },
      spaces: { items: current, error: spaces.error },
      allSpaces: spaces.data,
      groups: groupThreads(listed ?? [], { spaces: current ?? [], projects: projects.data?.workspaces ?? [] }, now),
      truncated: threads.data?.truncated ?? false,
      runStarts,
      refresh,
      keepUnread,
      folds,
      setFold,
    };
  }, [
    listed,
    threads.data,
    threads.error,
    projects.data,
    projects.error,
    spaces.data,
    spaces.error,
    now,
    runStarts,
    refresh,
    keepUnread,
    folds,
    setFold,
  ]);
  return <ThreadsContext.Provider value={value}>{children}</ThreadsContext.Provider>;
}

/**
 * Marks the open thread read once it has news and the user is there to see it. Returns how to keep it
 * unread, until another thread was open.
 */
function useReadOnView(threads: readonly SessionSummary[] | undefined, refetch: () => void): (id: string) => void {
  const openId = useNavigation().route.id;
  const kept = useRef<string>(undefined);
  const news = threads?.some(({ id, unread }) => id === openId && unread) ?? false;
  useEffect(() => {
    kept.current = undefined;
  }, [openId]);
  useEffect(() => {
    if (!openId || !news) return;
    const read = () => {
      if (kept.current === openId) return;
      call("conversation.mark_read", { id: openId, command_id: crypto.randomUUID() }).then(refetch, () => undefined);
    };
    const presence = windowPresence();
    if (presence.present()) read();
    return presence.onReturn(read);
  }, [openId, news, refetch]);
  return useCallback((id: string) => {
    kept.current = id;
  }, []);
}

export function useThreads(): Threads {
  const threads = useContext(ThreadsContext);
  if (!threads) throw new Error("useThreads must be used inside ThreadsProvider");
  return threads;
}
