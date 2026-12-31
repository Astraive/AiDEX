import { useMemo } from "react";
import { ApprovalCard, type ApprovalCardProps } from "@aidex/ui/chat";
import { Stack } from "@aidex/ui/primitives";
import type { Approval } from "@aidex/client/dto/sessions";
import { describeApproval } from "../../lib/approvalDescriptions";
import { DECISION_ATTRIBUTE } from "./useDecisionFocus";
import { useWholeRequest, type WholeRequest } from "./useWholeRequest";

type Props = {
  approval: Approval;
  /** The project it would happen in. */
  workspace?: { name: string; path?: string };
  /** The answer to this request is on its way. */
  busy?: boolean;
  /** Why the last answer was not accepted. */
  error?: string;
  /** Why nobody can answer any more. Its buttons give way to it. */
  unavailable?: string;
  /** Takes the focus when it appears. */
  autoFocus?: boolean;
  /** Names the run, for lists that mix the requests of several. */
  showRun?: boolean;
  /**
   * Called with the decision and the request as it was shown, which is complete once it can be approved.
   * The caller sends it to `approval.respond`; nothing is decided here.
   */
  onDecide: (approved: boolean, shown: Approval) => void;
};

/** Why a waiting request is not whole yet, or could not be loaded. */
function missingPart({ load, retry }: WholeRequest): ApprovalCardProps["missing"] {
  if (load?.state === "loading") return { reason: "Loading the whole request…" };
  if (load?.state !== "failed") return undefined;
  const reason = load.message.replace(/\.$/, "");
  return {
    reason: `The rest of this request did not load: ${reason}. You can approve it once all of it is shown.`,
    onRetry: retry,
    retrying: load.retrying,
  };
}

const sentence = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

/**
 * One request of the execution broker or of an agent: what it would run or change, and Approve once or Deny
 * while it waits. A request that arrived cut is loaded whole first (`useWholeRequest`). It can be denied at
 * any time, and approved only once all of it is on screen. Used by the thread and by the Security approvals.
 */
export function ApprovalRequestCard({
  approval,
  workspace,
  busy = false,
  error,
  unavailable,
  autoFocus = false,
  showRun = false,
  onDecide,
}: Props) {
  const whole = useWholeRequest(approval);
  const { approval: shown, load } = whole;
  const request = useMemo(() => describeApproval(shown), [shown]);
  const isCut = shown.arguments_truncated || shown.preview_truncated;
  // Not while loading: what the daemon sent would be replaced a moment later.
  const isLoading = load?.state === "loading";
  const notes = [...request.notes, ...(isCut && shown.status !== "pending" ? ["Only part of this request is shown."] : [])];

  return (
    <Stack {...{ [DECISION_ATTRIBUTE]: approval.id }}>
      <ApprovalCard
        // The same request with other content is another one.
        requestId={`${approval.id} ${approval.fingerprint}`}
        action={sentence(request.action)}
        requester={request.requester}
        effect={request.effect}
        context={showRun ? approval.run_id : undefined}
        workspace={workspace}
        scope="once"
        // An external runtime sets no end.
        expiresAt={approval.expires_at}
        sections={isLoading ? [] : request.sections}
        files={isLoading ? [] : request.diffs}
        details={
          isLoading
            ? []
            : [
                ...(request.changes ? [{ label: "Changes", value: request.changes }] : []),
                ...notes.map((value) => ({ label: "Note", value })),
              ]
        }
        warnings={isLoading ? [] : request.warnings}
        raw={isLoading ? undefined : { text: request.raw, open: request.rawOpen }}
        complete={load?.state !== "too_large"}
        missing={missingPart(whole)}
        status={approval.status}
        unavailable={unavailable}
        busy={busy}
        error={error}
        autoFocus={autoFocus}
        onApprove={() => onDecide(true, shown)}
        onDeny={() => onDecide(false, shown)}
      />
    </Stack>
  );
}
