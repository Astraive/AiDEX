import { useEffect, useState, type ReactNode, type Ref } from "react";
import { Skeleton } from "../components/feedback/Skeleton";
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

/** What a new thread shows above its composer. It is read from the top, and scrolls by itself. */
export function ThreadStart({ children }: { children: ReactNode }) {
  return (
    <div className={styles.start}>
      <div className={styles.startLane}>{children}</div>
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

/** Most threads are there before this, and then nothing flashes by. */
const LOADING_AFTER_MS = 400;

/** What a thread shows while its messages are read, once that takes a moment. */
export function ThreadLoading() {
  const [isSlow, setIsSlow] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setIsSlow(true), LOADING_AFTER_MS);
    return () => window.clearTimeout(timer);
  }, []);
  // The region is there from the start, so that screen readers hear what comes into it.
  return (
    <div role="status" className={styles.loading}>
      {isSlow ? (
        <>
          <span className="sr-only">Loading the thread</span>
          <Skeleton lines={4} />
        </>
      ) : null}
    </div>
  );
}

/** What a thread shows in place of messages: that it has none, or why it cannot be shown. */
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
