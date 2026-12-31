import type { PolicyMethods } from "../../methods/policy";
import type { Handlers } from "../handlers";
import type { DesktopState } from "./state";
import { lockVault } from "./vault";

/** The policy of a new drive, and an emergency stop that stays until it is lifted. */
export function policyHandlers(state: DesktopState): Handlers<PolicyMethods> {
  return {
    "policy.show": () => ({
      settings: { profile: "balanced", host_trust: "known" },
      effective_profile: "balanced",
      ...(state.emergencyStop ? { emergency_stop: state.emergencyStop } : {}),
    }),
    "emergency.stop": ({
      lock_vault = false,
      reason = "emergency stop requested by the local user",
    }) => {
      state.emergencyStop = reason;
      if (lock_vault) lockVault(state);
      return {
        stopped_at: new Date().toISOString(),
        reason,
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
      const resumed = state.emergencyStop !== undefined;
      state.emergencyStop = undefined;
      return { resumed };
    },
  };
}
