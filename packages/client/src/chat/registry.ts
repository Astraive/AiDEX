// The open conversations of the app.
import { rpcDaemon, watchLock, type ChatDaemon } from "./daemon";
import { ChatSession } from "./session";
import { AidexChatTransport } from "./transport";

export type ChatRegistry = {
  /** The conversation with this id: the same chat each time, which is read the first time. */
  open: (id: string) => ChatSession;
  /** Let go of a conversation, for example when it was deleted. Its run goes on. */
  close: (id: string) => void;
  /** Let go of every conversation: the app uses another drive. */
  closeAll: () => void;
  /** Forget every decrypted message: the vault was locked. */
  lock: () => void;
  /** Let go of the chats a locked vault emptied: it is unlocked, so `open` reads them anew. */
  unlock: () => void;
};

/**
 * Keeps chats outside React. Every chat shares one subscription, however many are open. As soon as
 * one of them hears that the vault is locked, or is refused something because it is, all of them
 * forget their messages. Call `lock` as well where the app learns of it by itself: while the
 * connection is lost and nothing is asked, no chat does. A locked chat stays the one `open` returns
 * until `unlock`, so a screen that opens it each time it is drawn does not ask again and again.
 */
export function createChatRegistry(daemon: ChatDaemon = rpcDaemon): ChatRegistry {
  const sessions = new Map<string, ChatSession>();
  const start = (): AidexChatTransport => {
    const started = new AidexChatTransport({
      daemon: watchLock(daemon, () => {
        // A refusal that comes late says nothing about the chats that were opened since.
        if (transport === started) lock();
      }),
      onRead: (session) => sessions.get(session.id)?.update(session),
    });
    return started;
  };
  let transport = start();
  const lock = () => {
    // Starts over, with a transport that knows nothing of what was read.
    transport = start();
    for (const session of [...sessions.values()]) session.lock();
  };

  return {
    open(id) {
      const known = sessions.get(id);
      if (known) return known;
      const given = transport;
      const session = new ChatSession(id, given);
      sessions.set(id, session);
      // An event told this one that the vault is locked. The others may not follow anything.
      session.subscribe(() => {
        if (session.state.phase === "locked" && transport === given) lock();
      });
      void session.load();
      return session;
    },
    close(id) {
      const session = sessions.get(id);
      sessions.delete(id);
      session?.close();
    },
    closeAll() {
      const open = [...sessions.values()];
      sessions.clear();
      transport = start();
      for (const session of open) session.close();
    },
    lock,
    unlock() {
      for (const [id, { state }] of sessions) if (state.phase === "locked") sessions.delete(id);
    },
  };
}
