// The Security pages' live status: one set of queries and one poll for each of them.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { ErrorKind, type AidexError } from "@aidex/client/errors";
import type { ExecutionStatus } from "@aidex/client/dto/execution";
import type { NetworkStatus } from "@aidex/client/dto/models";
import type { EmergencyReport, PolicyStatus } from "@aidex/client/dto/policy";
import type { ApprovalList } from "@aidex/client/dto/sessions";
import type { VaultStatus } from "@aidex/client/dto/vault";
import { call } from "@aidex/client/rpc";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useBridgeQuery, type BridgeQuery } from "../../hooks/useBridgeQuery";
import { usePoll } from "../../hooks/usePoll";
import { useRpc } from "../../hooks/useRpc";

/** How often the Security page re-reads its status while it is open and the user is present. */
export const SECURITY_POLL_MS = 5000;

const ACTIVE_RUN_STATUSES = new Set(["pending", "running", "waiting_approval"]);

/** Whether a run summary is still active (it can be cancelled or is waiting for a decision). */
export const activeRun = (run: { status: string }): boolean => ACTIVE_RUN_STATUSES.has(run.status);

/** Whether a read failed only because the vault is locked: an expected state the vault tile already shows. */
export const lockedByVault = (error: Pick<AidexError, "kind"> | null | undefined): boolean =>
  error?.kind === ErrorKind.vaultLocked;

/** A `policy.show` answer and when it was asked for (`performance.now()`). */
export type PolicyRead = PolicyStatus & { began: number };

/** The latest thing learned about the stop, from a call made here or a read begun after it. */
export type KnownStop = { reason?: string; report?: EmergencyReport; at: number };

/**
 * Kept for each drive and daemon (`connectionKey`) outside the page: `policy.show` shares its
 * connection with other calls and may take long to answer, or fail, so a stop or resume answered here
 * has to outlive the page that made it.
 */
const knownStops = new Map<string, KnownStop>();
const stopListeners = new Set<() => void>();
const subscribeStops = (changed: () => void) => {
  stopListeners.add(changed);
  return () => void stopListeners.delete(changed);
};

/** What the emergency stop is believed to be, and how to record what a call just answered. */
export function useKnownStop(key: string, read: PolicyRead | undefined) {
  const known = useSyncExternalStore(subscribeStops, () => knownStops.get(key), () => undefined);
  const record = useCallback(
    (next: KnownStop) => {
      knownStops.set(key, next);
      for (const changed of stopListeners) changed();
    },
    [key],
  );
  const current = read ? latestStop(known, read) : known;
  useEffect(() => {
    if (current && current !== known) record(current);
  }, [current, known, record]);
  return { stop: current, record };
}

/** A read begun after what is known replaces it; an older one does not. A report goes with its stop. */
export function latestStop(known: KnownStop | undefined, read: Pick<PolicyRead, "emergency_stop" | "began">): KnownStop {
  if (known && read.began <= known.at) return known;
  const reason = read.emergency_stop;
  return { reason, report: reason ? known?.report : undefined, at: read.began };
}

async function readPolicy(): Promise<PolicyRead> {
  const began = performance.now();
  return { ...(await call("policy.show")), began };
}

export type SecurityStatus = {
  vault: BridgeQuery<VaultStatus>;
  /** `approval.list` filtered to pending with one item: only `total_approvals` is used. */
  pending: BridgeQuery<ApprovalList>;
  network: BridgeQuery<NetworkStatus>;
  /** The drive's profile, the computer's trust level and whether an emergency stop is in effect. */
  policy: BridgeQuery<PolicyRead>;
  execution: BridgeQuery<ExecutionStatus>;
  /** Changes on every poll and refresh; panels re-read their own queries when it does. */
  version: number;
  /** Re-reads every shared query now, e.g. after a decision, a vault change, or a cancelled run. */
  refresh: () => void;
};

/**
 * Owns the Security page's shared queries and polls them every `SECURITY_POLL_MS` while the user is
 * present (`usePoll`), catching up when they come back. `execution.status` (up to 1000 run summaries)
 * is read only while `withExecution` is set.
 */
export function useSecurityStatus(withExecution: boolean): SecurityStatus {
  const vault = useRpc("vault.status");
  const pending = useRpc("approval.list", { status: "pending", limit: 1 });
  const network = useRpc("network.status");
  const { connectionKey, daemonRunning } = useAidexStatus();
  const policy = useBridgeQuery(readPolicy, `${connectionKey}|policy.show`, daemonRunning);
  const execution = useRpc("execution.status", undefined, { enabled: withExecution });
  const [version, setVersion] = useState(0);

  const refetchers = useRef([vault.refetch, pending.refetch, network.refetch, execution.refetch, policy.refetch]);
  refetchers.current = [vault.refetch, pending.refetch, network.refetch, execution.refetch, policy.refetch];
  const refresh = useCallback(() => {
    for (const refetch of refetchers.current) refetch();
    setVersion((value) => value + 1);
  }, []);

  // `approval.list`, `execution.status`, and the panels' reads go through the vault: only while the
  // user is present, so an unattended Security page neither keeps decrypting records nor holds off the
  // idle auto-lock through a read AiDEX Core counts as use.
  usePoll(refresh, SECURITY_POLL_MS);

  return { vault, pending, network, execution, policy, version, refresh };
}
