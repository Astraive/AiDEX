import { useEffect, useRef, useState } from "react";
import type { AidexMessage, ChatSession } from "@aidex/client/chat";
import { toAidexError } from "@aidex/client/errors";
import { reasonOf } from "../attachments/attachmentFiles";
import type { useConversationAttachments } from "../attachments/useConversationAttachments";
import { textOf } from "./deliver";

type Options = {
  session: ChatSession | undefined;
  /** The message that did not arrive, if there is one. */
  unsent: AidexMessage | undefined;
  /** Why it did not. */
  error: Error | undefined;
  attachments: ReturnType<typeof useConversationAttachments>;
  /** Puts its text back into the composer. */
  onEdit: (text: string) => void;
  onError: (message: string) => void;
};

const attachmentIds = (message: AidexMessage): string[] => (message.metadata?.sent?.attachments ?? []).map(({ id }) => id);

/**
 * What can be done about a message that did not arrive. Its attachments stay in the composer, locked, until
 * AiDEX Core has the message, which can also turn out later, or until it is edited.
 */
export function useUnsent({ session, unsent, error, attachments: { draft }, onEdit, onError }: Options) {
  const held = useRef<AidexMessage>(undefined);
  const [isSending, setIsSending] = useState(false);

  const arrived = () => {
    if (held.current) draft.markSent(attachmentIds(held.current));
    held.current = undefined;
  };
  useEffect(() => {
    if (unsent) held.current = unsent;
    else if (!isSending) arrived();
  }, [unsent, isSending]);

  const sendAgain = async () => {
    if (!session || isSending) return;
    setIsSending(true);
    try {
      await session.resend(arrived);
    } catch (caught) {
      onError(toAidexError(caught).message);
    } finally {
      setIsSending(false);
    }
  };

  const edit = async () => {
    const reason = reasonOf(toAidexError(error).data);
    held.current = undefined;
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
