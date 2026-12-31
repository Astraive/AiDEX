import { useEffect, useRef } from "react";
import type { Space } from "@aidex/client/dto/spaces";
import { ErrorKind, type AidexError } from "@aidex/client/errors";
import { useThreads } from "../../app/providers/threads";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useRpc } from "../../hooks/useRpc";
import { useVaultLocks } from "../../hooks/useVaultLocks";
import { refusalOf } from "./spaceText";

/** Whether the space must leave the screen: the drive is locked, or there is nothing to show any more. */
const endsPage = (error: AidexError) =>
  error.is(ErrorKind.vaultLocked) || error.is("not_found") || refusalOf(error) === "unreadable";

/** `session`: the connection to AiDEX Core and the unlock of the drive that it was read in. */
type Read = { session: string; space?: Space; error: AidexError | null };

/**
 * A space, read again with the lists: it may have changed, here or in another window. When only that read
 * fails, the space stays as it was read last and `error` says why, because a page that goes away
 * takes along what the user is doing on it. The error stays until a read succeeds. Once the drive was
 * locked, nothing read before stays.
 */
export function useSpace(id: string) {
  const { connectionKey, daemonRunning } = useAidexStatus();
  const { allSpaces, threads } = useThreads();
  const { data, error, loading, refetch } = useRpc("space.get", { id });
  useEffect(refetch, [allSpaces, threads.items, refetch]);

  const session = `${connectionKey}|${useVaultLocks()}`;
  const last = useRef<Read>({ session, error: null });
  if (data) {
    // The same answer is still there while it is read again, also after a lock: it is as old as before.
    if (data !== last.current.space) last.current = { session, space: data, error: null };
  } else {
    if (!daemonRunning || last.current.session !== session) last.current = { session, error: null };
    if (error) last.current = { ...last.current, error, ...(endsPage(error) && { space: undefined }) };
  }
  return { space: last.current.space, error: last.current.error, loading, refetch };
}
