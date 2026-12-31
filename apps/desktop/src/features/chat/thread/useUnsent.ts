import { useEffect, useState } from "react";
import type { AidexMessage, ChatSession } from "@aidex/client/chat";
import { toAidexError } from "@aidex/client/errors";
import { errorText } from "../../../lib/errorText";
import { reasonOf } from "../attachments/attachmentFiles";
import type { useConversationAttachments } from "../attachments/useConversationAttachments";
import { arrivedAttachments, textOf } from "./deliver";

type Options = {
  session: ChatSession | undefined;
  messages: readonly AidexMessage[];
  /** Why it did not. */
  error: Error | undefined;
  attachments: ReturnType<typeof useConversationAttachments>;
  /** Puts its text back into the composer. */
  onEdit: (text: string) => void;
  onError: (message: string) => void;
};

/**
 * What can be done about a message that did not arrive. Its attachments stay in the composer, locked, until
 * AiDEX Core has the message, which can also turn out later or while another screen is open, or until it is
 * edited.
 */
export function useUnsent({ session, messages, error, attachments: { draft, items }, onEdit, onError }: Options) {
  const [isSending, setIsSending] = useState(false);

  useEffect(() => {
    if (!items.length) return;
    const arrived = arrivedAttachments(messages);
    const sent = items.flatMap(({ attachmentId: id }) => (id !== undefined && arrived.has(id) ? [id] : []));
    if (sent.length) draft.markSent(sent);
  }, [draft, items, messages]);

  const sendAgain = async () => {
    if (!session || isSending) return;
    setIsSending(true);
    try {
      await session.resend();
    } catch (caught) {
      onError(errorText(caught));
    } finally {
      setIsSending(false);
    }
  };

  const edit = async () => {
    const reason = reasonOf(toAidexError(error).data);
    const message = session?.takeBack();
    if (!message) return;
    draft.release();
    onEdit(textOf(message));
    // Staged copies are deleted after a day: those are uploaded again.
    if (reason === "attachment_unavailable" && (await draft.revalidate()))
      onError("Some attachments had expired and are uploading again. Send again once they are ready.");
  };

  return { sendAgain, edit, isSending };
}
