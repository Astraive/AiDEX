import { useMemo } from "react";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { moveThread } from "../../features/spaces/moveThread";
import { threadTitle } from "../../lib/threads";

export type ThreadActions = {
  /** These two resolve with why they failed, if they did, for the dialog that asked. */
  rename: (thread: SessionSummary, title: string) => Promise<string | undefined>;
  remove: (thread: SessionSummary) => Promise<string | undefined>;
  pin: (thread: SessionSummary, pinned: boolean) => void;
  markUnread: (thread: SessionSummary, unread: boolean) => void;
  /** These put the thread out of the sidebar and offer to undo it for as long as the toast shows. */
  archive: (thread: SessionSummary) => void;
  settle: (thread: SessionSummary) => void;
  snooze: (thread: SessionSummary, until: number) => void;
  /** Into this space, or out of the one it is in; that can be undone too. */
  move: (thread: SessionSummary, space: SpaceSummary | undefined) => void;
};

/** `id` of the thread and an id of the command, so one sent twice changes nothing the second time. */
const command = ({ id }: SessionSummary) => ({ id, command_id: crypto.randomUUID() });

/** What the menu of a thread does. `onRemoved` hears of a thread that is about to leave the sidebar. */
export function useThreadActions(onRemoved: (id: string) => void): ThreadActions {
  const { refresh, keepUnread } = useThreads();
  const notify = useToast();
  return useMemo(() => {
    const attempt = async (job: () => Promise<unknown>): Promise<string | undefined> => {
      try {
        await job();
        return undefined;
      } catch (caught) {
        return toAidexError(caught).message;
      } finally {
        refresh();
      }
    };
    const quietly = async (job: () => Promise<unknown>) => {
      const failure = await attempt(job);
      if (failure) notify(failure, "danger");
      return !failure;
    };
    const putAside = async (thread: SessionSummary, done: string, job: () => Promise<unknown>, undo: () => Promise<unknown>) => {
      onRemoved(thread.id);
      if (!(await quietly(job))) return;
      notify(`${done}: ${threadTitle(thread)}`, "info", { label: "Undo", onAction: () => void quietly(undo) });
    };
    return {
      rename: (thread, title) => attempt(() => call("conversation.rename", { ...command(thread), title })),
      remove: (thread) =>
        attempt(async () => {
          await call("conversation.delete", { id: thread.id });
          onRemoved(thread.id);
        }),
      pin: (thread, pinned) =>
        void quietly(() => call("conversation.pin", { ...command(thread), pinned })),
      markUnread: (thread, unread) => {
        if (unread) keepUnread(thread.id);
        void quietly(() => call("conversation.mark_read", { ...command(thread), unread }));
      },
      archive: (thread) =>
        void putAside(
          thread,
          "Archived",
          () => call("conversation.archive", command(thread)),
          () => call("conversation.unarchive", command(thread)),
        ),
      settle: (thread) =>
        void putAside(
          thread,
          "Marked as done",
          () => call("conversation.settle", command(thread)),
          async () => {
            await call("conversation.settle", { ...command(thread), settled: false });
            // Marking it as done also marked it read.
            if (thread.unread) await call("conversation.mark_read", { ...command(thread), unread: true });
          },
        ),
      snooze: (thread, until) =>
        void putAside(
          thread,
          "Snoozed",
          () => call("conversation.snooze", { ...command(thread), until }),
          () => call("conversation.snooze", { ...command(thread), until: null }),
        ),
      move: (thread, space) =>
        void putAside(
          thread,
          space ? `Moved to ${space.name}` : "Removed from its space",
          () => moveThread(thread, space?.id),
          () => moveThread({ ...thread, space_id: space?.id }, thread.space_id),
        ),
    };
  }, [refresh, keepUnread, notify, onRemoved]);
}
