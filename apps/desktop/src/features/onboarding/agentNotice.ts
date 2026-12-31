import type { RuntimeHealth } from "@aidex/client/dto/runtime";
import type { ProviderSummary } from "../model-manager/providers/providerItems";
import { runtimeHealthKind } from "../model-manager/catalog/runtimes";

/** What the Oh My Pi step says about the check: whole sentences, with the reason the step is not done. */
export function agentNotice(summary: ProviderSummary, report: RuntimeHealth | null, offline: boolean): string {
  // Installed and intact, but silent: the step waits for an answer, not for a sign-in.
  if (report?.installed && !report.protocol_ready && runtimeHealthKind(report.status) !== "damaged")
    return offline
      ? "AiDEX is offline, so Oh My Pi could not be checked."
      : "Oh My Pi did not answer the check.";
  const sentence = (text: string) => {
    const capital = text.charAt(0).toUpperCase() + text.slice(1);
    return /[.!?…]$/.test(capital) ? capital : `${capital}.`;
  };
  return [summary.headline, ...(summary.detail ? [summary.detail] : [])].map(sentence).join(" ");
}
