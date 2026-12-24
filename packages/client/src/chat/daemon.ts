// How a chat reaches the daemon, and the reads it makes of a saved conversation.
import type { ContentChunk, Message, SessionDetail } from "../dto/sessions";
import { ErrorKind, toAidexError } from "../errors";
import { call, subscribe } from "../rpc";

/** The parts of `../rpc` a chat uses; tests give it a mock host instead. */
export type ChatDaemon = { call: typeof call; subscribe: typeof subscribe };
export const rpcDaemon: ChatDaemon = { call, subscribe };

const isLocked = (error: unknown) => toAidexError(error).is(ErrorKind.vaultLocked);

/**
 * `daemon`, with `onLocked` called for everything it refuses because the vault is locked, whatever
 * becomes of the refusal: the AI SDK drops the error of a message that is not followed any more.
 */
export function watchLock({ call, subscribe }: ChatDaemon, onLocked: () => void): ChatDaemon {
  const watched = <T>(asked: Promise<T>): Promise<T> =>
    asked.catch((error) => {
      if (isLocked(error)) onLocked();
      throw error;
    });
  return {
    call: (method, params) => watched(call(method, params)),
    subscribe: (method, params, handlers) => watched(subscribe(method, params, handlers)),
  };
}

/** Most messages the daemon returns at once. */
const PAGE = 100;
/** Texts read at the same time. */
const READERS = 4;

/** The messages from `from` up to `to`, however many reads that takes. */
export async function readMessages(
  daemon: ChatDaemon,
  session_id: string,
  from: number,
  to: number,
): Promise<Message[]> {
  const messages: Message[] = [];
  while (from + messages.length < to) {
    const offset = from + messages.length;
    const limit = Math.min(PAGE, to - offset);
    const page = await daemon.call("history.list", { session_id, offset, limit });
    if (!page.messages.length) break;
    messages.push(...page.messages);
  }
  return messages;
}

/** Where the page of a read is. The daemon says that a page without messages starts at 0. */
function placeOf({ messages, total_messages }: SessionDetail): { start: number; end: number } {
  const start = messages[0]?.original_index ?? total_messages;
  return { start, end: start + messages.length };
}

/**
 * The conversation with its messages from `from` to the newest. The daemon leaves out the first
 * messages of a page that would be too large to send; those are read on their own.
 */
export async function readFrom(
  daemon: ChatDaemon,
  id: string,
  from: number,
): Promise<SessionDetail> {
  const read = await daemon.call("conversation.get", {
    id,
    message_offset: from,
    message_limit: PAGE,
  });
  const { start, end } = placeOf(read);
  const messages = [
    ...(await readMessages(daemon, id, from, start)),
    ...read.messages,
    ...(await readMessages(daemon, id, end, read.total_messages)),
  ];
  return { ...read, messages, messages_offset: Math.min(from, read.total_messages) };
}

/** One page back from `messages`, and as far as the user message its first answer belongs to. */
async function fromQuestion(
  daemon: ChatDaemon,
  id: string,
  messages: Message[],
  offset: number,
): Promise<{ messages: Message[]; offset: number }> {
  while (offset > 0 && messages[0]?.role !== "user") {
    const from = Math.max(0, offset - PAGE);
    messages = [...(await readMessages(daemon, id, from, offset)), ...messages];
    offset = from;
  }
  return { messages, offset };
}

/** The newest messages, from a question on, and at least those from `since`. */
export async function readNewest(
  daemon: ChatDaemon,
  id: string,
  since = Infinity,
): Promise<SessionDetail> {
  const read = await daemon.call("conversation.get", { id });
  const { start, end } = placeOf(read);
  const missing = Math.min(since, start);
  const held = [
    ...(await readMessages(daemon, id, missing, start)),
    ...read.messages,
    ...(await readMessages(daemon, id, end, read.total_messages)),
  ];
  const { messages, offset } = await fromQuestion(daemon, id, held, missing);
  return { ...read, messages, messages_offset: offset };
}

/** The page of messages before `offset`, from a question on. */
export async function readOlder(
  daemon: ChatDaemon,
  id: string,
  offset: number,
): Promise<{ messages: Message[]; offset: number }> {
  const from = Math.max(0, offset - PAGE);
  return fromQuestion(daemon, id, await readMessages(daemon, id, from, offset), from);
}

/** The whole text of a message whose view holds only its start. */
export async function readText(
  daemon: ChatDaemon,
  session_id: string,
  index: number,
): Promise<string> {
  let text = "";
  let offset: number | null = 0;
  while (offset !== null) {
    const chunk: ContentChunk = await daemon.call("history.read", { session_id, index, offset });
    text += chunk.content;
    offset = chunk.next_offset;
  }
  return text;
}

/**
 * `messages` with the whole text of what was asked and answered. A text that cannot be read stays
 * the excerpt it is, and says so, unless the vault was locked: then nothing of them is to be shown.
 * The results of tools stay excerpts: a screen reads the one it opens.
 */
export async function withTexts(
  daemon: ChatDaemon,
  id: string,
  messages: readonly Message[],
): Promise<Message[]> {
  const whole = [...messages];
  const cut = whole.filter(({ role, content_truncated }) => content_truncated && role !== "tool");
  const read = async () => {
    for (let message = cut.shift(); message; message = cut.shift()) {
      const at = whole.indexOf(message);
      const content = await readText(daemon, id, message.original_index).catch((error) => {
        if (isLocked(error)) throw error;
      });
      if (content !== undefined) whole[at] = { ...message, content, content_truncated: false };
    }
  };
  await Promise.all(Array.from({ length: READERS }, read));
  return whole;
}
