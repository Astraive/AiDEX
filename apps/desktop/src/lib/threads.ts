// How the sidebar sorts, groups and words threads, as pure functions of `conversation.list`.
import type { SessionSummary } from "@aidex/client/dto/sessions";
import type { Route } from "./routes";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export const threadTitle = (thread: SessionSummary): string => thread.title || "Untitled thread";

export const threadRoute = ({ id, mode }: SessionSummary): Route => ({ page: mode === "agent" ? "agent" : "chat", id });

const isSnoozed = ({ snoozed_until }: SessionSummary, now: number) => (snoozed_until ?? 0) > now;

/** Whether the sidebar lists it: not put aside, and readable. "All threads" has the others. */
const isListed = (thread: SessionSummary, now: number) =>
  !thread.locked && thread.archived_at === undefined && thread.settled_at === undefined && !isSnoozed(thread, now);

/** Pinned first, then by last activity. */
const byActivity = (a: SessionSummary, b: SessionSummary) =>
  Number(b.pinned ?? false) - Number(a.pinned ?? false) || lastActivity(b) - lastActivity(a);

export const lastActivity = ({ updated_at, created_at }: SessionSummary): number => updated_at ?? created_at ?? 0;

export type ThreadGroups = {
  /** By space id. */
  spaces: ReadonlyMap<string, readonly SessionSummary[]>;
  /** By project id. */
  projects: ReadonlyMap<string, readonly SessionSummary[]>;
  /** In no space or project that is listed, so a thread never disappears with its project. */
  chats: readonly SessionSummary[];
};

/** Each thread once: in its space, else in its project, else among the chats. */
export function groupThreads(
  threads: readonly SessionSummary[],
  known: { spaces: readonly { id: string }[]; projects: readonly { id: string }[] },
  now: number,
): ThreadGroups {
  const spaces = new Map<string, SessionSummary[]>(known.spaces.map(({ id }) => [id, []]));
  const projects = new Map<string, SessionSummary[]>(known.projects.map(({ id }) => [id, []]));
  const chats: SessionSummary[] = [];
  for (const thread of threads.filter((one) => isListed(one, now)).sort(byActivity)) {
    const home = spaces.get(thread.space_id ?? "") ?? projects.get(thread.workspace_id ?? "") ?? chats;
    home.push(thread);
  }
  return { spaces, projects, chats };
}

/** The words of `ThreadStatus` in `@aidex/ui/shell`. */
export type ThreadState = { tone: "attention" | "working" | "paused" | "failed" | "finished"; label: string };

/** The `status` of a thread or of one of its runs. */
type HasStatus = { status: string };

export const isWorking = ({ status }: HasStatus): boolean => status === "running" || status === "pending";
export const needsApproval = ({ status }: HasStatus): boolean => status === "waiting_approval";
/** Its run is under way: it works, or goes on once it is answered. */
export const isBusy = (thread: HasStatus): boolean => isWorking(thread) || needsApproval(thread);

/**
 * Why a thread cannot be moved, put aside or deleted now. AiDEX Core refuses that while its run is under
 * way, and put aside it would leave the sidebar, and with it the only sign of what the run does or needs.
 */
export function heldBecause(thread: HasStatus): string | undefined {
  if (isWorking(thread)) return "Possible once it has stopped working.";
  return needsApproval(thread) ? "Possible once you have answered its request." : undefined;
}

/** Why the sidebar does not list it, for the lists that do. */
export function asideLabel(thread: SessionSummary, now: number): string | undefined {
  if (thread.archived_at !== undefined) return "Archived";
  if (isSnoozed(thread, now)) return "Snoozed";
  return thread.settled_at === undefined ? undefined : "Done";
}

const NEEDS_APPROVAL = "Needs approval";

/**
 * What a thread is doing, in words. One that only waits for the next message says nothing, so what
 * needs a look stands out. `since` is when the run began, once that is known.
 */
export function threadState(thread: SessionSummary, now: number, since?: number): ThreadState | undefined {
  if (isWorking(thread)) {
    return { tone: "working", label: since === undefined ? "Working" : `Working for ${duration(now - since)}` };
  }
  switch (thread.status) {
    case "waiting_approval":
      return { tone: "attention", label: NEEDS_APPROVAL };
    case "interrupted":
      return { tone: "paused", label: "Paused" };
    case "failed":
      return { tone: "failed", label: "Failed" };
    case "completed":
      return thread.unread ? { tone: "finished", label: "Finished" } : undefined;
    default:
      return undefined;
  }
}

/** What a folded project or space says for the threads in it: that one needs the user, or that one has news. */
export function foldedState(threads: readonly SessionSummary[]): { attention?: string; note?: string } {
  if (threads.some(needsApproval)) return { attention: NEEDS_APPROVAL };
  return threads.some(({ unread }) => unread) ? { note: "Unread" } : {};
}

/** "42s", "3m", "1h 20m". */
export function duration(milliseconds: number): string {
  const seconds = Math.max(0, Math.floor(milliseconds / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  return minutes % 60 ? `${Math.floor(minutes / 60)}h ${minutes % 60}m` : `${minutes / 60}h`;
}

/** How long ago, for the narrow end of a row: "now", "5m", "2h", "3d", then the date. */
export function shortAge(time: number, now: number): string {
  const age = now - time;
  if (age < MINUTE) return "now";
  if (age < HOUR) return `${Math.floor(age / MINUTE)}m`;
  if (age < DAY) return `${Math.floor(age / HOUR)}h`;
  if (age < 7 * DAY) return `${Math.floor(age / DAY)}d`;
  const sameYear = new Date(time).getFullYear() === new Date(now).getFullYear();
  return new Intl.DateTimeFormat(undefined, {
    day: "numeric",
    month: "short",
    ...(sameYear ? {} : { year: "2-digit" }),
  }).format(time);
}

export type SnoozeChoice = { label: string; until: number };

/** Until later today, tomorrow morning, or the start of next week, in the user's own time zone. */
export function snoozeChoices(now: number): SnoozeChoice[] {
  const morning = (days: number) => {
    const day = new Date(now);
    day.setDate(day.getDate() + days);
    return day.setHours(9, 0, 0, 0);
  };
  // Monday is 1; on a Monday the next one is meant.
  const untilMonday = (8 - new Date(now).getDay()) % 7 || 7;
  const choices = [
    { label: "For 3 hours", until: now + 3 * HOUR },
    { label: "Until tomorrow", until: morning(1) },
    { label: "Until Monday", until: morning(untilMonday) },
  ];
  // On a Sunday, tomorrow is Monday.
  return untilMonday === 1 ? choices.slice(0, 2) : choices;
}

/** The first `limit` threads, and further ones that need a look: the open one, and any with a state or news. */
export function shownThreads(
  threads: readonly SessionSummary[],
  limit: number,
  openId: string | undefined,
): readonly SessionSummary[] {
  return threads.filter(
    (thread, index) =>
      index < limit || thread.id === openId || thread.unread || isBusy(thread),
  );
}
