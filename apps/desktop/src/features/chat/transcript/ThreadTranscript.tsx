import { useCallback, useMemo, useRef, useState, type ReactNode, type Ref } from "react";
import { MessageScroller, type MessageScrollerHandle } from "@aidex/ui/chat";
import type { AidexMessage, ChatSession } from "@aidex/client/chat";
import type { Approval } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import type { TranscriptDividerSpec } from "../continuation/transcriptDividers";
import { TranscriptRow } from "./TranscriptRow";
import { isWorkRow, transcriptItems, type TranscriptItem } from "./transcriptItems";

type Props = {
  session: ChatSession;
  messages: readonly AidexMessage[];
  /** The requests of the thread that wait, also those of agents its run started. */
  approvals: readonly Approval[];
  dividers: readonly TranscriptDividerSpec[];
  older: "none" | "available" | "loading";
  /** After the last row. */
  footer?: ReactNode;
  ref?: Ref<MessageScrollerHandle>;
};

const keyOf = ({ key }: TranscriptItem): string => key;
const isTight = (item: TranscriptItem, previous: TranscriptItem): boolean => isWorkRow(item) && isWorkRow(previous);

/** The rows of a thread, newest in view. Only rows that changed are drawn again while an answer comes in. */
export function ThreadTranscript({ session, messages, approvals, dividers, older, footer, ref }: Props) {
  const [olderError, setOlderError] = useState<string>();
  const shown = useRef<readonly TranscriptItem[]>([]);
  const items = useMemo(() => {
    shown.current = transcriptItems({ messages, approvals, dividers }, shown.current);
    return shown.current;
  }, [messages, approvals, dividers]);
  const renderItem = useCallback((item: TranscriptItem) => <TranscriptRow item={item} />, []);
  const loadOlder = () => {
    setOlderError(undefined);
    session.loadOlder().catch((caught) => setOlderError(toAidexError(caught).message));
  };
  return (
    <MessageScroller
      ref={ref}
      label="Conversation"
      items={items}
      getKey={keyOf}
      renderItem={renderItem}
      isTight={isTight}
      older={{ hasMore: older !== "none", loading: older === "loading", error: olderError, onLoad: loadOlder }}
      footer={footer}
    />
  );
}
