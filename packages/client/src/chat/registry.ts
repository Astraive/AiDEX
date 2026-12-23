// The open conversations of the app.
import { rpcDaemon, type ChatDaemon } from "./daemon";
import { ChatSession } from "./session";
import { AidexChatTransport } from "./transport";

export type ChatRegistry = {
  /** The conversation with this id, which is read when it is opened for the first time. */
  open: (id: string) => ChatSession;
  /** Let go of a conversation, for example when it was deleted. Its run goes on. */
  close: (id: string) => void;
  /** Let go of every conversation: the app uses another drive. */
  closeAll: () => void;
  /** Forget every decrypted message: the vault was locked. */
  lock: () => void;
};

/**
 * Keeps chats outside React. Every chat shares one subscription, however many are open. A chat
 * forgets its messages when it hears that the vault was locked; call `lock` as well where the app
 * learns of it by itself, because nothing is heard while the connection is lost.
 */
export function createChatRegistry(daemon: ChatDaemon = rpcDaemon): ChatRegistry {
  const sessions = new Map<string, ChatSession>();
  const start = () =>
    new AidexChatTransport({
      daemon,
      onRead: (session) => sessions.get(session.id)?.update(session),
    });
  let transport = start();
  /** Starts over, with a transport that knows nothing of these conversations. */
  const clear = (leave: (session: ChatSession) => void) => {
    const open = [...sessions.values()];
    sessions.clear();
    transport = start();
    open.forEach(leave);
  };

  return {
    open(id) {
      const known = sessions.get(id);
      if (known && known.state.phase !== "locked") return known;
      const session = new ChatSession(id, daemon, transport);
      sessions.set(id, session);
      void session.load();
      return session;
    },
    close(id) {
      const session = sessions.get(id);
      sessions.delete(id);
      session?.close();
    },
    closeAll: () => clear((session) => session.close()),
    lock: () => clear((session) => session.lock()),
  };
}
