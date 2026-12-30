import type { ReactNode, Ref } from "react";
import { Text } from "../primitives";
import styles from "./ThreadLayout.module.css";

export type ThreadLayoutProps = {
  /** The page heading (`h1`); a long one ellipsizes. */
  title: ReactNode;
  /** The heading, which takes focus without being a tab stop. */
  titleRef?: Ref<HTMLHeadingElement>;
  /** Header controls beside the title, typically small `IconButton`s; they never shrink. */
  actions?: ReactNode;
  /** The transcript, usually a `MessageScroller`. It gets the height that is left and scrolls by itself. */
  children: ReactNode;
  /** Below the transcript and always in view: what the thread is doing, notices, and the `Composer`. */
  dock: ReactNode;
};

/** A thread: a one-line header, the transcript, and the composer under it. */
export function ThreadLayout({ title, titleRef, actions, children, dock }: ThreadLayoutProps) {
  return (
    <div className={styles.thread}>
      <header className={styles.header}>
        <h1 ref={titleRef} tabIndex={-1} className={styles.title}>
          {title}
        </h1>
        {actions ? <div className={styles.actions}>{actions}</div> : null}
      </header>
      <div className={styles.body}>{children}</div>
      <div className={styles.dock}>
        <div className={styles.lane}>{dock}</div>
      </div>
    </div>
  );
}

export type ThreadMessageProps = {
  /** Icon above the title. */
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  /** What can be done about it. */
  action?: ReactNode;
};

/** What a thread shows in place of messages: that it is new, still loading, or why it cannot be shown. */
export function ThreadMessage({ icon, title, description, action }: ThreadMessageProps) {
  return (
    <div className={styles.message}>
      {icon}
      <h2 className={styles.messageTitle}>{title}</h2>
      {description ? <Text tone="muted">{description}</Text> : null}
      {action}
    </div>
  );
}
