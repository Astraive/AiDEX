import type { ReactNode } from "react";
import { ThreadLoading, ThreadMessage } from "@aidex/ui/desktop";
import { AlertTriangleIcon, ChatIcon, LockIcon, LockOpenIcon, RefreshIcon } from "@aidex/ui/icons";
import { Button } from "@aidex/ui/primitives";
import type { ChatSessionState } from "@aidex/client/chat";
import { errorText } from "../../../lib/errorText";
import { openUnlockScreen } from "../../../lib/unlockScreen";

type Props = {
  isNew: boolean;
  isLocked: boolean;
  /** AiDEX Core answers, or did. Without it nothing is read, and what to do about that is said below. */
  isOpen: boolean;
  state: ChatSessionState;
  /** There is something to show, also while it is read again. */
  hasRows: boolean;
  onRetry: () => void;
  /** The transcript. */
  children: ReactNode;
};

/** The transcript of a thread, or what it shows in place of one. */
export function ThreadBody({ isNew, isLocked, isOpen, state, hasRows, onRetry, children }: Props) {
  if (isLocked)
    return (
      <ThreadMessage
        icon={<LockIcon size={28} />}
        title="The drive is locked"
        description={`Unlock it to ${isNew ? "start a thread" : "read this thread"}.`}
        action={
          <Button variant="outline" icon={<LockOpenIcon />} onClick={openUnlockScreen}>
            Go to unlock
          </Button>
        }
      />
    );
  if (hasRows) return children;
  if (state.phase === "failed")
    return (
      <ThreadMessage
        icon={<AlertTriangleIcon size={28} />}
        title="This thread could not be opened"
        description={state.error && errorText(state.error)}
        action={
          <Button variant="outline" icon={<RefreshIcon />} onClick={onRetry}>
            Try again
          </Button>
        }
      />
    );
  if (!isNew && state.phase !== "ready") return isOpen ? <ThreadLoading /> : null;
  return (
    <ThreadMessage
      icon={<ChatIcon size={28} />}
      title="What would you like to talk about?"
      description="Chat about anything. Add a project only when you need its context."
    />
  );
}
