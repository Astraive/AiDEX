// What the user writes on the page of a space. The page keeps it, so that neither a look at the settings nor a
// read that fails loses it, and a message on its way is sent once.
import type { ConversationMode, SessionConfig, SessionSummary } from "@aidex/client/dto/sessions";
import { findThread } from "./findThread";

export type PendingThread = {
  text: string;
  /** What the user picked instead of what the space starts from. */
  picked: { mode?: ConversationMode; modelKey?: string; projectId?: string };
  /** The message is on its way. */
  busy: boolean;
  /** Why the last one was not sent. */
  error?: string;
  /** The thread of a message that was not sent. */
  tried?: TriedThread;
};

type TriedThread = {
  id: string;
  config: SessionConfig;
  text: string;
  /** Sent again under the same id, a message that did arrive is not sent twice. */
  command_id: string;
};

export const NOTHING_WRITTEN: PendingThread = { text: "", picked: {}, busy: false };

/**
 * The thread the message was tried in before, if it still belongs there: trying again must not leave an
 * empty thread behind each time. The user may have deleted or moved that thread since.
 */
export async function threadToRetry(
  { tried }: PendingThread,
  text: string,
  space_id: string,
  threads: readonly SessionSummary[] | undefined,
): Promise<TriedThread | undefined> {
  if (!tried) return undefined;
  const found = await findThread(tried.id);
  if (!found) return undefined;
  // It did arrive after all: the same message goes there again and counts once, another one starts a thread.
  if (found.total_messages > 0) return tried.text === text ? tried : undefined;
  const movedAway = threads?.some((thread) => thread.id === tried.id && thread.space_id !== space_id);
  return movedAway ? undefined : tried;
}
