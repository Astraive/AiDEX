import type { ReactNode, Ref } from "react";
import { Text } from "../primitives";
import styles from "./ConversationLayout.module.css";

export type ConversationLayoutProps = {
  /** The page heading (`h1`); a long one ellipsizes. */
  title: ReactNode;
  /** The heading, which takes focus without being a tab stop. */
  titleRef?: Ref<HTMLHeadingElement>;
  /** Header controls beside the title, typically small `IconButton`s; they never shrink. */
  actions?: ReactNode;
  /** Notices, the transcript, approvals. */
  children: ReactNode;
};

/** The conversation lane: a one-line header above its content, for the body of a `DockLayout`. */
export function ConversationLayout({ title, titleRef, actions, children }: ConversationLayoutProps) {
  return (
    <div className={styles.conversation}>
      <header className={styles.header}>
        <h1 ref={titleRef} tabIndex={-1} className={styles.title}>
          {title}
        </h1>
        {actions ? <div className={styles.actions}>{actions}</div> : null}
      </header>
      {children}
    </div>
  );
}

export type ConversationEmptyProps = {
  /** Icon above the title. */
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
};

/** What a new conversation shows in place of messages, centered in the space above the composer. */
export function ConversationEmpty({ icon, title, description }: ConversationEmptyProps) {
  return (
    <div className={styles.empty}>
      {icon}
      <h2 className={styles.emptyTitle}>{title}</h2>
      {description ? <Text tone="muted">{description}</Text> : null}
    </div>
  );
}
