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

  it("is confined, and asked about, on the safe and offline-secure rules", () => {
    // An untrusted computer always has at least the safe profile in effect.
    for (const held of [
      policy("safe"),
      policy("offline_secure"),
      policy("safe", "restricted"),
      policy("offline_secure", "untrusted"),
      policy("safe", "untrusted"),
    ]) {
      const text = fullAccessText(held);
      assert.match(text, /still confined to the project/);
      assert.match(text, /asks before commands it does not rate low risk/);
      assert.doesNotMatch(text, /without confin/);
    }
    assert.equal(fullAccessHeldBy(policy("safe", "restricted")), "this computer is marked restricted");
  });

  it("leaves low-risk commands unconfined on a restricted computer with balanced rules", () => {
    const text = fullAccessText(policy("balanced", "restricted"));
    assert.match(text, /because this computer is marked restricted/);
    assert.match(text, /low-risk commands run as your user account without confinement/);
    assert.match(text, /Other commands are confined to the project/);
    assert.match(text, /asks before high-risk ones/);
    assert.doesNotMatch(text, /still confined/);
  });

  it("claims nothing before the policy is read", () => {
    assert.doesNotMatch(fullAccessText(undefined), /without confining/);
  });
});
