import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Chat, useChat } from "@ai-sdk/react";
import { CHAT_THROTTLE_MS, type AidexMessage, type ChatSession, type ChatSessionState } from "@aidex/client/chat";
import { call } from "@aidex/client/rpc";
import { reconnectDelay } from "../../../hooks/sessionEvents";
import { useAidexStatus } from "../../../hooks/useAidexStatus";
import { usePoll } from "../../../hooks/usePoll";
import { needsConnection, type AnswerStatus } from "./chatConnection";
import { useChats } from "./ChatsProvider";

export type ThreadChat = {
  /** Absent for a thread that has no conversation yet, and until AiDEX Core answers. */
  session: ChatSession | undefined;
  state: ChatSessionState;
  messages: AidexMessage[];
  status: AnswerStatus;
  /** Why the last answer broke off, or could not be started. */
  error: Error | undefined;
  /** The conversation cannot be followed right now, and is asked for again until it can. */
  isLost: boolean;
};

const NOTHING: ChatSessionState = { phase: "loading", older: "none", isFollowing: false };
const never = () => () => {};
/** How often a locked window asks whether the drive was unlocked. */
const LOCKED_RETRY_MS = 3000;

/** The conversation `id`. While AiDEX Core does not answer, the one that was open stays as it was. */
function useSession(id: string | undefined): ChatSession | undefined {
  const { daemonRunning } = useAidexStatus();
  const chats = useChats();
  const opened = useRef<{ chats: typeof chats; session: ChatSession }>(undefined);
  if (!id) return undefined;
  if (daemonRunning) opened.current = { chats, session: chats.open(id) };
  const { current } = opened;
  return current?.chats === chats && current.session.id === id ? current.session : undefined;
}

/** Reads a locked conversation again once the drive is unlocked, wherever that happened. */
function useUnlocked(isLocked: boolean): void {
  const { unlocked } = useChats();
  const isAsking = useRef(false);
  const ask = () => {
    if (isAsking.current) return;
    isAsking.current = true;
    call("vault.status")
      .then(({ state }) => state === "unlocked" && unlocked())
      .catch(() => undefined)
      .finally(() => {
        isAsking.current = false;
      });
  };
  usePoll(ask, LOCKED_RETRY_MS, { enabled: isLocked });
}

/** Connects again to a conversation that is not followed any more, less often the longer it takes. */
function useReconnect(session: ChatSession | undefined, isLost: boolean): void {
  const { daemonRunning } = useAidexStatus();
  const [failures, setFailures] = useState(0);
  useEffect(() => {
    if (!isLost) setFailures(0);
  }, [session, isLost]);
  useEffect(() => {
    if (!session || !isLost || !daemonRunning) return;
    let isCurrent = true;
    const timer = setTimeout(() => {
      void session.reconnect().finally(() => isCurrent && setFailures((count) => count + 1));
    }, reconnectDelay(failures));
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [session, isLost, daemonRunning, failures]);
}

/** The conversation `id` as it is now: what is saved, and what is being written. */
export function useThreadChat(id: string | undefined): ThreadChat {
  const session = useSession(id);
  const [nothing] = useState(() => new Chat<AidexMessage>({}));
  const { messages, status, error } = useChat({ chat: session?.chat ?? nothing, throttle: CHAT_THROTTLE_MS });
  const read = () => session?.state ?? NOTHING;
  const state = useSyncExternalStore(session?.subscribe ?? never, read, read);
  const isLost = session !== undefined && needsConnection({ state, status, error });
  useUnlocked(state.phase === "locked");
  useReconnect(session, isLost);
  return { session, state, messages, status, error, isLost };
}
