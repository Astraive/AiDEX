import { Message } from "@aidex/ui/chat";
import { Notice } from "@aidex/ui/components";
import { PencilIcon, RotateCcwIcon } from "@aidex/ui/icons";
import { Button, Stack } from "@aidex/ui/primitives";
import type { AidexMessage } from "@aidex/client/chat";
import { toAidexError } from "@aidex/client/errors";
import { SentAttachments } from "../attachments/SentAttachments";
import { isConnectionError } from "../chats/chatConnection";
import { textOf } from "../thread/deliver";

type Props = {
  message: AidexMessage;
  /** Why it did not arrive. */
  error: Error | undefined;
  isBusy: boolean;
  onSendAgain: () => void;
  onEdit: () => void;
};

/** A message that AiDEX Core does not have, or did not say that it has, where it would be in the thread. */
export function UnsentMessage({ message, error, isBusy, onSendAgain, onEdit }: Props) {
  const text = textOf(message);
  const attachments = message.metadata?.sent?.attachments ?? [];
  const reason =
    error === undefined || isConnectionError(error)
      ? "The connection was lost before AiDEX could tell whether it has this message. Sending it again is safe: it is never answered twice."
      : `This message was not sent. ${toAidexError(error).message}`;
  return (
    <Stack gap={3} role="group" aria-label="Message that was not sent">
      {attachments.length ? <SentAttachments attachments={attachments} /> : null}
      {text ? <Message role="user">{text}</Message> : null}
      <Notice tone="danger" role="alert">
        {reason}
      </Notice>
      <Stack direction="row" gap={2} wrap>
        <Button size="sm" variant="outline" icon={<RotateCcwIcon />} disabled={isBusy} onClick={onSendAgain}>
          Send again
        </Button>
        <Button size="sm" variant="ghost" icon={<PencilIcon />} disabled={isBusy} onClick={onEdit}>
          Edit
        </Button>
      </Stack>
    </Stack>
  );
}
