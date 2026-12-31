import type { ReactNode } from "react";
import { AsyncView } from "@aidex/ui/components";
import { ErrorKind } from "@aidex/client/errors";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import type { BridgeQuery } from "../../hooks/useBridgeQuery";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LockedNotice } from "../system/LockedNotice";

type Props<T> = {
  query: Pick<BridgeQuery<T>, "data" | "error" | "loading" | "refetch">;
  /** What is being read, for the locked state, e.g. "approval requests". */
  what: string;
  /** Said instead of the content when the read found nothing. */
  empty?: ReactNode;
  isEmpty?: (data: T) => boolean;
  /** Read from this computer itself, so AiDEX Core need not be running. */
  local?: boolean;
  children: (data: T) => ReactNode;
};

/**
 * One read of AiDEX Core, with each way it can be missing said for what it is: the vault is locked,
 * AiDEX Core is not running, the read failed, or it is still running.
 */
export function Read<T>({ query, what, empty = null, isEmpty, local = false, children }: Props<T>) {
  const { daemonRunning, loading: checking } = useAidexStatus();
  const locked = query.error?.kind === ErrorKind.vaultLocked;
  return (
    <AsyncView
      data={query.data}
      loading={query.loading}
      error={query.error && !locked ? query.error.message : null}
      locked={locked}
      offline={!local && !daemonRunning && !checking}
      onRetry={query.refetch}
      isEmpty={isEmpty}
      empty={empty}
      lockedView={<LockedNotice>{`The drive is locked, so ${what} cannot be read.`}</LockedNotice>}
      offlineView={<CoreStatusNotice requires="daemon" />}
    >
      {children}
    </AsyncView>
  );
}
