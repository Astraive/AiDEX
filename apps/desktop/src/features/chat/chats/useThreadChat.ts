import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Chat, useChat } from "@ai-sdk/react";
import { CHAT_THROTTLE_MS, type AidexMessage, type ChatSession, type ChatSessionState } from "@aidex/client/chat";
import { reconnectDelay } from "../../../hooks/sessionEvents";
import { useAidexStatus } from "../../../hooks/useAidexStatus";
import { useOnceUnlocked } from "../../../hooks/useOnceUnlocked";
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
  const { unlocked } = useChats();
  const [nothing] = useState(() => new Chat<AidexMessage>({}));
  const { messages, status, error } = useChat({ chat: session?.chat ?? nothing, throttle: CHAT_THROTTLE_MS });
  const read = () => session?.state ?? NOTHING;
  const state = useSyncExternalStore(session?.subscribe ?? never, read, read);
  const isLost = session !== undefined && needsConnection({ state, status, error });
  useOnceUnlocked(state.phase === "locked", unlocked);
  useReconnect(session, isLost);
  return { session, state, messages, status, error, isLost };
}
