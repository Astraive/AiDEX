// Accessible names of an approval request's decision buttons. Lists show many requests at once, so
// each button names what it decides: the action and, where requests of several runs mix, the run.
import type { Approval } from "@aidex/client/dto/sessions";

export type DecisionLabels = { deny: string; approve: string };

/** The request a decision applies to, as screen readers announce it: its plain action, else the tool. */
export function approvalTarget(
  approval: Pick<Approval, "tool_name" | "run_id">,
  showOrigin: boolean,
  action: string = approval.tool_name,
): string {
  return showOrigin ? `${action} (run ${approval.run_id})` : action;
}

/** Each label starts with the visible button text, so speech and voice control still match it. */
export function decisionLabels(
  approval: Pick<Approval, "tool_name" | "run_id">,
  showOrigin: boolean,
  action?: string,
): DecisionLabels {
  const target = approvalTarget(approval, showOrigin, action);
  return { deny: `Deny: ${target}`, approve: `Approve once: ${target}` };
}
