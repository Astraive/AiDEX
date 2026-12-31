import { savedText, type AidexMessage, type ChatSession, type SentWith } from "@aidex/client/chat";
import type { Run } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";

/** Nothing runs during an emergency stop, whatever the message is. */
const isStopped = (error: Error | undefined): error is Error =>
  error !== undefined && (toAidexError(error).data as { reason?: unknown } | null | undefined)?.reason === "emergency_stop";

/**
 * Sends a message, and says as soon as it is known whether AiDEX Core has it (`accepted`), or whether the
 * thread keeps it as not sent (`unsent`). Throws when it did not even get into the thread, and also when it is
 * refused because of an emergency stop: then it is left out of the thread, to be sent once that is lifted.
 */
export function deliver(session: ChatSession, text: string, sent: SentWith = {}): Promise<"accepted" | "unsent"> {
  return new Promise((resolve, reject) => {
    session
      .send(text, sent, () => resolve("accepted"))
      .then(() => {
        const { error } = session.chat;
        if (!session.state.unsent) return resolve("accepted");
        if (!isStopped(error)) return resolve("unsent");
        session.takeBack();
        reject(error);
      }, reject);
  });
}

export const textOf = (message: AidexMessage | undefined): string =>
  message?.parts.map((part) => (part.type === "text" ? part.text : "")).join("") ?? "";

/** The attachments of messages a run already answers: AiDEX Core has those, whatever became of sending them. */
export const arrivedAttachments = (messages: readonly AidexMessage[]): ReadonlySet<string> =>
  new Set(
    messages.flatMap(({ metadata }, index) =>
      messages[index + 1]?.metadata?.run ? (metadata?.sent?.attachments ?? []).map(({ id }) => id) : [],
    ),
  );

/**
 * The message `run` answered, to send it once more. Undefined when not all of it is known here, or when it
 * had attachments, which belong to the message they were sent with.
 */
export function messageToRepeat(
  messages: readonly AidexMessage[],
  run: Pick<Run, "id">,
): { text: string; sent: SentWith } | undefined {
  const answer = messages.findIndex(({ metadata }) => metadata?.run?.id === run.id);
  const question = messages[answer - 1];
  if (question?.role !== "user") return undefined;
  const { sent = {} } = question.metadata ?? {};
  const isCut = question.parts.some((part) => part.type === "text" && savedText(part)?.truncated);
  if (isCut || sent.attachments?.length) return undefined;
  return { text: textOf(question), sent };
}
