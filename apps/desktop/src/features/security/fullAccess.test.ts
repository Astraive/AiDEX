import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { PolicyStatus } from "@aidex/client/dto/policy";
import { fullAccessHeldBy, fullAccessText } from "./fullAccess";

const policy = (
  effective_profile: PolicyStatus["effective_profile"],
  host_trust: PolicyStatus["settings"]["host_trust"] = "known",
): PolicyStatus => ({ settings: { profile: "balanced", host_trust }, effective_profile });

describe("what Full access means", () => {
  it("is unconfined only on a drive and computer that do not hold it back", () => {
    for (const profile of ["balanced", "autonomous"] as const) {
      assert.equal(fullAccessHeldBy(policy(profile)), null);
      assert.match(fullAccessText(policy(profile)), /without confining them/);
    }
  });

  it("is confined on a safe or offline-secure drive and on a restricted or untrusted computer", () => {
    for (const held of [
      policy("safe"),
      policy("offline_secure"),
      policy("safe", "restricted"),
      policy("offline_secure", "untrusted"),
    ]) {
      const text = fullAccessText(held);
      assert.match(text, /still confined to the project/);
      assert.doesNotMatch(text, /without confining/);
    }
    assert.equal(fullAccessHeldBy(policy("safe", "restricted")), "this computer is marked restricted");
  });

  it("says that AiDEX asks first where the safe rules apply", () => {
    for (const asking of [policy("safe"), policy("offline_secure"), policy("safe", "untrusted")])
      assert.match(fullAccessText(asking), /asks before commands/);
    assert.doesNotMatch(fullAccessText(policy("balanced", "restricted")), /asks before/);
  });

  it("claims nothing before the policy is read", () => {
    assert.doesNotMatch(fullAccessText(undefined), /without confining/);
  });
});
