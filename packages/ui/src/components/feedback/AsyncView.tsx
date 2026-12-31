import { useEffect, useRef, useState, type ReactNode } from "react";
import { LockIcon } from "../../icons/objects";
import { WifiIcon } from "../../icons/system";
import { AlertTriangleIcon, RefreshIcon } from "../../icons/interface";
import { Button } from "../../primitives/Button";
import { EmptyState } from "./EmptyState";
import { InlineError } from "./InlineError";
import { Skeleton } from "./Skeleton";

export type AsyncViewProps<Data> = {
  /** What the last successful read returned; `undefined` until one has succeeded. */
  data: Data | undefined;
  /** A read is running. Data already shown stays up while it does. */
  loading?: boolean;
  /** Why the last read failed, in plain words; `null` or `undefined` when it did not. */
  error?: string | null;
  /** The content is locked away, e.g. the drive vault. Nothing read earlier is shown. */
  locked?: boolean;
  /** The source cannot be reached. */
  offline?: boolean;
  /** Whether a successful result has nothing to show (default: `null` or an empty array). */
  isEmpty?: (data: Data) => boolean;
  /** Reads again; adds a retry button to the error and offline states. */
  onRetry?: () => void;
  /** Shown only after a successful read that returned nothing. */
  empty: ReactNode;
  loadingView?: ReactNode;
  errorView?: ReactNode;
  lockedView?: ReactNode;
  offlineView?: ReactNode;
  children: (data: Data) => ReactNode;
};

const nothing = (data: unknown) => data === null || (Array.isArray(data) && data.length === 0);

/**
 * One read and everything it can be: locked, offline, failed, loading, empty, or there. An empty state
 * appears only for a read that succeeded and is still current, so a failed read never looks like
 * "nothing here". In order: locked, then offline, then error, then loading, then empty. Loading shows
 * only while `data` is `undefined`: a result already read, empty or not, stays up during the next read.
 * Content from an earlier read stays up when a later one fails or goes offline, with the problem above it.
 *
 * "Try again" takes itself off the screen when it works. Keyboard focus then moves to the start of what
 * was read, not to the top of the window.
 */
export function AsyncView<Data>({
  data,
  loading = false,
  error,
  locked = false,
  offline = false,
  isEmpty = nothing,
  onRetry,
  empty,
  loadingView,
  errorView,
  lockedView,
  offlineView,
  children,
}: AsyncViewProps<Data>) {
  const failed = error !== null && error !== undefined;
  // `waiting` holds from a press of "Try again" until focus has a place again; `retried` keeps that
  // place rendered afterwards, so that focus is not dropped a second time.
  const waiting = useRef(false);
  const [retried, setRetried] = useState(false);
  const retryButton = useRef<HTMLButtonElement>(null);
  const start = useRef<HTMLSpanElement>(null);
  const readAgain = onRetry
    ? () => {
        waiting.current = true;
        setRetried(true);
        onRetry();
      }
    : undefined;
  useEffect(() => {
    if (!waiting.current || loading) return;
    // Still on the button, or moved on by the user: nothing to do yet, or nothing at all.
    if (document.activeElement && document.activeElement !== document.body) return;
    const target = start.current ?? retryButton.current;
    if (!target) return;
    waiting.current = false;
    target.focus();
  });
  const landing = retried ? (
    <span ref={start} tabIndex={-1} className="sr-only">
      Loaded
    </span>
  ) : null;
  const retry = readAgain ? (
    <Button ref={retryButton} icon={<RefreshIcon />} onClick={readAgain} disabled={loading} focusableWhenDisabled>
      Try again
    </Button>
  ) : undefined;

  if (locked) {
    return (
      lockedView ?? (
        <EmptyState role="status" icon={<LockIcon />} title="Locked" description="Unlock the drive vault to see this." />
      )
    );
  }

  const hasContent = data !== undefined && !isEmpty(data);

  if (!hasContent) {
    if (offline) {
      return (
        offlineView ?? (
          <EmptyState
            role="status"
            icon={<WifiIcon />}
            title="You're offline"
            description="Connect to the network, then try again."
            actions={retry}
          />
        )
      );
    }
    if (failed) {
      return (
        errorView ?? (
          <EmptyState
            role="alert"
            icon={<AlertTriangleIcon />}
            title="Couldn't load this"
            description={error || undefined}
            actions={retry}
          />
        )
      );
    }
    if (data === undefined) {
      return (
        <div role="status" aria-busy="true">
          <span className="sr-only">Loading</span>
          {loadingView ?? <Skeleton />}
        </div>
      );
    }
    return (
      <>
        {landing}
        {empty}
      </>
    );
  }

  return (
    <>
      {landing}
      {offline || failed ? (
        <InlineError onRetry={readAgain} retrying={loading} className="mb-(--aidex-space-3)">
          {offline ? "You're offline. This may be out of date." : `This may be out of date. ${error}`.trim()}
        </InlineError>
      ) : null}
      {children(data)}
    </>
  );
}
