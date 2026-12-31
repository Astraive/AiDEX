import type { EmergencyReport, PolicyStatus } from "../dto/policy";

/** The drive's policy and the emergency stop (crates/aidexd/src/methods/{policy,emergency}.rs). */
export type PolicyMethods = {
  "policy.show": { params: undefined; result: PolicyStatus };
  "emergency.stop": { params: { lock_vault?: boolean; reason?: string }; result: EmergencyReport };
  "emergency.resume": { params: undefined; result: { resumed: boolean } };
};
