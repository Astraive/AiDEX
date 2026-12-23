import type { ReactNode } from "react";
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
  const retry = onRetry ? (
    <Button icon={<RefreshIcon />} onClick={onRetry} disabled={loading} focusableWhenDisabled>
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
    return empty;
  }

  return (
    <>
      {offline || failed ? (
        <InlineError onRetry={onRetry} retrying={loading} className="mb-(--aidex-space-3)">
          {offline ? "You're offline. This may be out of date." : `This may be out of date. ${error}`.trim()}
        </InlineError>
      ) : null}
      {children(data)}
    </>
  );
}
