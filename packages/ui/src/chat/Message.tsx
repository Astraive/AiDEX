import { cn } from "cn";
import type { ComponentPropsWithRef, ReactNode } from "react";
import { Bubble, BubbleContent } from "#components/ui/bubble";

export type MessageRole = "user" | "assistant";

export type MessageProps = Omit<ComponentPropsWithRef<"article">, "role"> & {
  /** Who sent the message; this is not the ARIA `role` attribute. */
  role: MessageRole;
  /** Supporting details such as the model name or time. */
  meta?: ReactNode;
  /** Message controls such as copy or retry buttons. They step back until the message is pointed at or focused. */
  actions?: ReactNode;
};

const LABEL: Record<MessageRole, string> = { user: "You said", assistant: "AiDEX replied" };

/** One turn: the user's message is a bubble on the right, a reply is plain readable text. */
export function Message({ role, meta, actions, className, children, ...props }: MessageProps) {
  const user = role === "user";
  return (
    <article
      aria-label={LABEL[role]}
      data-slot="message"
      data-role={role}
      className={cn("group/message flex w-full min-w-0 flex-col gap-1", user && "items-end", className)}
      {...props}
    >
      {user ? (
        <Bubble variant="secondary" align="end">
          <BubbleContent className="rounded-2xl rounded-br-xs px-3.5 py-2.5 text-(length:--aidex-text-chat) leading-normal wrap-anywhere whitespace-pre-wrap">
            {children}
          </BubbleContent>
        </Bubble>
      ) : (
        <div className="flex w-full min-w-0 flex-col gap-(--aidex-prose-block-gap) text-(length:--aidex-text-chat) leading-(--aidex-prose-line-height) wrap-break-word">
          {children}
        </div>
      )}
      {meta || actions ? (
        <footer
          className={cn(
            "flex min-h-(--aidex-row-sm) max-w-full min-w-0 items-center gap-2 text-xs text-muted-foreground",
            // The details stay at the message's edge, also while the controls are hidden.
            user && "flex-row-reverse",
          )}
        >
          {meta ? <span className="min-w-0 truncate tabular-nums">{meta}</span> : null}
          {actions ? (
            <div className="flex shrink-0 items-center gap-0.5 transition-opacity group-focus-within/message:opacity-100 group-hover/message:opacity-100 pointer-fine:opacity-0">
              {actions}
            </div>
          ) : null}
        </footer>
      ) : null}
    </article>
  );
}
