import { useEffect } from "react";
import { useThreads } from "../../app/providers/threads";
import { useRpc } from "../../hooks/useRpc";

/** How many requests wait for a decision; undefined until it is known. It is read again when a thread changed. */
export function usePendingApprovals(): number | undefined {
  const { data, refetch } = useRpc("approval.list", { status: "pending", limit: 1 });
  const threads = useThreads().threads.items;
  useEffect(refetch, [threads, refetch]);
  return data?.total_approvals;
}
