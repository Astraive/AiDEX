import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createChatRegistry, type ChatSession } from "@aidex/client/chat";
import { useAidexStatus } from "../../../hooks/useAidexStatus";
import { useVaultLocks } from "../../../hooks/useVaultLocks";

type Chats = {
  /** The open conversation with this id, which is read the first time. Safe while rendering. */
  open: (id: string) => ChatSession;
  /** The vault is unlocked: the conversations a lock emptied are read again. */
  unlocked: () => void;
};

const ChatsContext = createContext<Chats | null>(null);

/**
 * Keeps the conversations that were opened, outside the screens that show them: one that is left goes on
 * following its run, and shows at once when it is opened again. A lock empties all of them, and another
 * drive or a restarted AiDEX Core lets go of them.
 */
export function ChatsProvider({ children }: { children: ReactNode }) {
  const { connectionKey } = useAidexStatus();
  const locks = useVaultLocks();
  const [registry] = useState(() => createChatRegistry());
  // Counts what makes the sessions given out so far out of date.
  const [version, setVersion] = useState(0);

  const connection = useRef(connectionKey);
  useEffect(() => {
    if (connection.current === connectionKey) return;
    connection.current = connectionKey;
    registry.closeAll();
    setVersion((current) => current + 1);
  }, [connectionKey, registry]);

  const seenLocks = useRef(locks);
  useEffect(() => {
    if (seenLocks.current === locks) return;
    seenLocks.current = locks;
    registry.lock();
  }, [locks, registry]);

  const isShown = useRef(false);
  useEffect(() => {
    isShown.current = true;
    return () => {
      isShown.current = false;
      // Strict Mode takes effects down and puts them right back, which is not the end of the workspace.
      queueMicrotask(() => {
        if (!isShown.current) registry.closeAll();
      });
    };
  }, [registry]);

  const chats = useMemo<Chats>(
    () => ({
      open: registry.open,
      unlocked: () => {
        registry.unlock();
        setVersion((current) => current + 1);
      },
    }),
    // A new object for each version, so that every screen opens its conversation anew.
    [registry, version],
  );
  return <ChatsContext.Provider value={chats}>{children}</ChatsContext.Provider>;
}

export function useChats(): Chats {
  const chats = useContext(ChatsContext);
  if (!chats) throw new Error("useChats must be used inside ChatsProvider");
  return chats;
}
