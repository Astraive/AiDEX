import { useEffect, useRef } from "react";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { isBusy } from "../../../lib/threads";
import type { ThreadChat } from "../chats/useThreadChat";
import type { ThreadChanges } from "../thread/useThreadChanges";
import { runView } from "./runView";

/** What a thread is doing now, and what can be done about it. `listed`: the thread as the sidebar has it. */
export function useRunFollowing(
  { session, state, messages, status, isLost }: ThreadChat,
  changes: ThreadChanges,
  listed: SessionSummary | undefined,
) {
  const view = runView({ messages, conversation: state.conversation, status, isLost });

  // A run nobody follows ends without a word here, but the list of threads hears of it. What it came to
  // is shown then. Only that change counts: the list can also be behind with a run that just began.
  const isAway = view.state === "away";
  const isListedBusy = listed !== undefined && isBusy(listed);
  const wasBusy = useRef(false);
  useEffect(() => {
    if (isAway && wasBusy.current && !isListedBusy) void session?.load();
    wasBusy.current = isAway && isListedBusy;
  }, [session, isAway, isListedBusy]);

  return {
    view,
    /** Ends the work, also of a run that is not followed. */
    stop: () => void changes.act(() => session?.stop()),
    /** Leaves the work going, and shows no more of it. */
    leave: () => void session?.chat.stop(),
    /** Shows what the work came to meanwhile, and goes on showing it. */
    follow: () => void session?.reconnect(),
  };
}
