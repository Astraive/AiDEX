"use client";

import { useId, type ReactNode } from "react";
import { Button } from "#components/ui/button";
import { ArrowUpIcon, PencilIcon, XIcon } from "../icons";

export type QueuedMessage = {
  id: string;
  text: string;
  /** `steer` reaches the agent during its work, `queue` waits until it is done. */
  kind: "steer" | "queue";
};

export type QueueListProps = {
  messages: readonly QueuedMessage[];
  /** Sends a waiting message during the agent's work instead of after it. */
  onSendNow?: (id: string) => void;
  /** Takes the message back into the composer. */
  onEdit?: (id: string) => void;
  onRemove?: (id: string) => void;
  disabled?: boolean;
};

const KIND: Record<QueuedMessage["kind"], string> = { steer: "Sending", queue: "Next" };

function Action({ label, icon, disabled, onClick }: { label: string; icon: ReactNode; disabled?: boolean; onClick: () => void }) {
  return (
    <Button variant="ghost" size="icon-xs" aria-label={label} title={label} disabled={disabled} onClick={onClick}>
      {icon}
    </Button>
  );
}

/** Messages written while the agent works. Sits on top of the composer. */
export function QueueList({ messages, onSendNow, onEdit, onRemove, disabled }: QueueListProps) {
  const labelId = useId();
  if (messages.length === 0) return null;
  return (
    <div role="group" aria-labelledby={labelId} className="min-w-0 rounded-xl border bg-card px-3 py-2 text-sm">
      <p id={labelId} className="mb-1 text-xs font-medium text-muted-foreground">
        {messages.length === 1 ? "1 message waiting" : `${messages.length} messages waiting`}
      </p>
      <ul className="flex max-h-40 min-w-0 flex-col overflow-y-auto">
        {messages.map((message) => (
          <li key={message.id} className="flex min-h-(--aidex-row-sm) min-w-0 items-center gap-2">
            <span className="w-14 shrink-0 text-xs text-muted-foreground">{KIND[message.kind]}</span>
            <span className="min-w-0 flex-1 truncate" title={message.text}>
              {message.text}
            </span>
            <span className="flex shrink-0 items-center">
              {onSendNow && message.kind === "queue" ? (
                <Action label={`Send now: ${message.text}`} icon={<ArrowUpIcon />} disabled={disabled} onClick={() => onSendNow(message.id)} />
              ) : null}
              {onEdit ? (
                <Action label={`Edit: ${message.text}`} icon={<PencilIcon />} disabled={disabled} onClick={() => onEdit(message.id)} />
              ) : null}
              {onRemove ? (
                <Action label={`Remove: ${message.text}`} icon={<XIcon />} disabled={disabled} onClick={() => onRemove(message.id)} />
              ) : null}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}
