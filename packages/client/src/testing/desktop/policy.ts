import type { PolicyMethods } from "../../methods/policy";
import type { Handlers } from "../handlers";
import type { DesktopState } from "./state";
import { lockVault } from "./vault";

/** The policy of a new drive, and an emergency stop that stays until it is lifted. */
export function policyHandlers(state: DesktopState): Handlers<PolicyMethods> {
  let stopped: string | undefined;
  return {
    "policy.show": () => ({
      settings: { profile: "balanced", host_trust: "known" },
      effective_profile: "balanced",
      ...(stopped ? { emergency_stop: stopped } : {}),
    }),
    "emergency.stop": ({ lock_vault = false, reason }) => {
      stopped = reason ?? "emergency stop requested by the local user";
      if (lock_vault) lockVault(state);
      return {
        stopped_at: new Date().toISOString(),
        reason: stopped,
        cancelled_approvals: [],
        revoked_approvals: [],
        cancelled_calls: 0,
        terminated_processes: 2,
        failed_terminations: 0,
        revoked_handles: 0,
        vault_locked: lock_vault,
      };
    },
    "emergency.resume": () => {
      const resumed = stopped !== undefined;
      stopped = undefined;
      return { resumed };
    },
  };
}
