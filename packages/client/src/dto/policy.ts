/** Mirrors `policy.show` (aidex-broker `PolicyStatus`); only the fields the apps read. */
export type PolicyProfile = "autonomous" | "balanced" | "safe" | "offline_secure";
export type HostTrust = "trusted" | "known" | "new" | "restricted" | "untrusted";

export type PolicyStatus = {
  settings: { profile: PolicyProfile; host_trust: HostTrust };
  /** The profile after the computer's trust level tightened it. */
  effective_profile: PolicyProfile;
  /** The reason of an emergency stop in effect; missing when there is none. */
  emergency_stop?: string;
};

/** Result of `emergency.stop` (aidex-broker `EmergencyReport`). */
export type EmergencyReport = {
  stopped_at: string;
  reason: string;
  cancelled_approvals: string[];
  revoked_approvals: string[];
  cancelled_calls: number;
  terminated_processes: number;
  /** Process trees that could not be confirmed ended. */
  failed_terminations: number;
  revoked_handles: number;
  vault_locked: boolean;
};
