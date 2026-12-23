import { useEffect, useMemo, useRef, useState } from "react";
import type { Approval } from "@aidex/client/dto/sessions";
import { call } from "@aidex/client/rpc";
import { useBridgeQuery } from "../../hooks/useBridgeQuery";
import { loadWholeRequest, needsLoad } from "./wholeRequest";

export type WholeRequest = {
  /**
   * The request to show and decide on: whole while `load` is null, otherwise as the daemon sent it. The
   * same object until the request changes, however often its list is read again.
   */
  approval: Approval;
  /** Why a waiting request is not whole; null when it is, and for a decided one. */
  load:
    | { state: "loading" }
    | { state: "too_large" }
    /** `retrying`: it failed, and is being loaded again. */
    | { state: "failed"; message: string; retrying: boolean }
    | null;
  retry: () => void;
};

/**
 * Loads the rest of a waiting request that arrived cut (`loadWholeRequest`), once per request. The
 * result belongs to exactly this request: a load that ends after the request changed, was decided, or
 * left the screen is dropped, and what was loaded goes with the card, or as soon as the vault locks
 * (`useBridgeQuery`).
 */
export function useWholeRequest(latest: Approval): WholeRequest {
  // The list sends a small, equal copy at every read.
  const key = JSON.stringify(latest);
  const approval = useMemo(() => JSON.parse(key) as Approval, [key]);
  const cut = needsLoad(approval);

  // Set before the query's own effect runs, so its first page already finds the request wanted.
  const wanted = useRef<string | null>(null);
  useEffect(() => {
    if (cut) wanted.current = key;
    return () => {
      wanted.current = null;
    };
  }, [cut, key]);
  const query = useBridgeQuery(() => loadWholeRequest(approval, call, () => wanted.current === key), key, cut);

  // A retry keeps the error it follows on screen, with its button, until the load ends.
  const [retried, setRetried] = useState<{ key: string; message: string } | null>(null);
  const failure = query.error?.message ?? (query.loading && retried?.key === key ? retried.message : null);
  const retry = () => {
    if (failure === null) return;
    setRetried({ key, message: failure });
    query.refetch();
  };

  if (!cut) return { approval, load: null, retry };
  if (query.data?.fits) return { approval: query.data.approval, load: null, retry };
  if (query.data) return { approval, load: { state: "too_large" }, retry };
  if (failure !== null)
    return { approval, load: { state: "failed", message: failure, retrying: query.loading }, retry };
  return { approval, load: { state: "loading" }, retry };
}
