// What the broker does with a command in Full access (crates/harness/src/broker.rs): the drive's
// profile and the computer's trust level can hold it back, and so can offline mode.
import type { PolicyStatus } from "@aidex/client/dto/policy";

const PROFILE_NAMES = { safe: "safe", offline_secure: "offline-secure" } as const;

/** Why this drive or computer holds Full access back; `null` when neither does. */
export function fullAccessHeldBy(policy: PolicyStatus): string | null {
  const trust = policy.settings.host_trust;
  if (trust === "restricted" || trust === "untrusted") return `this computer is marked ${trust}`;
  const profile = policy.effective_profile;
  if (profile === "safe" || profile === "offline_secure") return `the drive uses the ${PROFILE_NAMES[profile]} profile`;
  return null;
}

/** What Full access means on this drive. Without a policy read it names the exceptions instead. */
export function fullAccessText(policy: PolicyStatus | undefined): string {
  const offline = "With offline mode on, commands are also confined with no network where this computer can do that.";
  if (!policy)
    return "Full access runs commands as your user account. The drive's profile, this computer's trust level and offline mode can still confine them.";
  const reason = fullAccessHeldBy(policy);
  const profile = policy.effective_profile;
  if (profile === "safe" || profile === "offline_secure")
    return `Here, commands in Full access are still confined to the project, because ${reason}. A computer that cannot confine them refuses them. AiDEX also asks before commands it does not rate low risk.`;
  // A restricted computer on other profiles: the balanced rules, which leave most low-risk commands alone.
  if (reason)
    return `Here, Full access holds some commands back, because ${reason}. Most low-risk commands run as your user account without confinement. Other commands are confined to the project, and refused on a computer that cannot do that. AiDEX asks before high-risk ones. ${offline}`;
  return `Full access runs commands as your user account, without confining them to the project or keeping them off the network. High-risk commands are confined, and refused on a computer that cannot do that. ${offline}`;
}

/** What the offline switch does. */
export const OFFLINE_DESCRIPTION =
  "While on, AiDEX refuses its own requests to providers, web search and extensions, stops remote Git transfers and external runtimes such as Oh My Pi and Codex, and starts no new ones. Where this computer can confine commands, they also run without a network, even in Full access. Where it cannot, such as on Windows, a command can still use the network.";
