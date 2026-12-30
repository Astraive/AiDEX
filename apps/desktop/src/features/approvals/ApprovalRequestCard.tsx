import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { formatDateTime, InlineError, MediaItem, Notice } from "@aidex/ui/components";
import { CheckIcon, ClipboardCheckIcon, XIcon } from "@aidex/ui/icons";
import { Button, Card, IconBadge, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import { builtInColors } from "@aidex/ui/themes";
import type { Approval, ApprovalStatus } from "@aidex/client/dto/sessions";
import { describeApproval } from "../../lib/approvalDescriptions";
import { approvable } from "./approvalDecision";
import { decisionLabels } from "./approvalLabels";
import { needsDrawing, RequestDetails } from "./RequestDetails";
import { firstAction, focusDropped } from "./useDecisionFocus";
import { useWholeRequest, type WholeRequest } from "./useWholeRequest";

type Props = {
  approval: Approval;
  /** Disables the decision buttons while this or another decision is being sent. */
  busy?: boolean;
  /**
   * Called with the decision and the request as it was shown, which is complete once it can be
   * approved. The caller sends `approvalDecision(shown, approved, commandId)` to `approval.respond`;
   * nothing is decided locally.
   */
  onDecide: (approved: boolean, shown: Approval) => void;
  /** Names the owning run and runtime, for lists that mix conversations (the Security approvals). */
  showOrigin?: boolean;
};

const statusIndicator: Record<ApprovalStatus, { label: string; tone: "success" | "warning" | "neutral" }> = {
  pending: { label: "Waiting for you", tone: "warning" },
  approved: { label: "Approved", tone: "success" },
  denied: { label: "Denied", tone: "neutral" },
  expired: { label: "Expired", tone: "neutral" },
};

/** Why a request that did not arrive whole cannot be approved. */
function LoadProblem({ id, load, onRetry }: { id: string; load: WholeRequest["load"]; onRetry: () => void }) {
  if (load?.state === "failed")
    return (
      <InlineError id={id} retrying={load.retrying} onRetry={onRetry}>
        The rest of this request did not load: {load.message.replace(/\.$/, "")}. You can approve it once all of it is
        shown.
      </InlineError>
    );
  if (load?.state === "too_large")
    return (
      <Notice id={id} tone="warning">
        This request is too large to show completely, so you cannot approve it. Deny it, or ask for a smaller action.
      </Notice>
    );
  return null;
}

/**
 * One broker approval request: the question in plain words, what it would run or change, and Approve
 * once / Deny while it is pending. A request that arrived cut is loaded whole first (`useWholeRequest`).
 * It can be denied at any time, and approved only once all of it is on screen, its diffs drawn. Used by
 * the conversation and by the Security approvals.
 */
export function ApprovalRequestCard({ approval, busy = false, onDecide, showOrigin = false }: Props) {
  const status = statusIndicator[approval.status];
  const pending = approval.status === "pending";
  const expires = pending && approval.expires_at ? formatDateTime(new Date(approval.expires_at)) : null;
  const { approval: shown, load, retry } = useWholeRequest(approval);
  const cut = shown.arguments_truncated || shown.preview_truncated;
  const origin = approval.runtime_id ? `Runtime ${approval.runtime_id}` : "AiDEX Native";
  const request = useMemo(() => describeApproval(shown), [shown]);
  const labels = decisionLabels(approval, showOrigin, request.action);
  const reasonId = useId();
  const warningId = useId();

  // Another request, or this one once it is whole, starts over: its raw request and its diffs.
  const details = `${approval.id} ${approval.fingerprint} ${cut}`;
  const [drawn, setDrawn] = useState<string | null>(null);
  const onShown = useCallback(() => setDrawn(details), [details]);
  const loading = load?.state === "loading";
  const complete = approvable(shown) && (!needsDrawing(request) || drawn === details);
  const warned = !loading && request.warnings.length > 0;
  const described = [...(complete ? [] : [reasonId]), ...(warned ? [warningId] : [])].join(" ");
  const waiting = pending && !complete && (loading || load === null);

  // A retry that works takes its button away, and with it the focus: that goes to the first decision.
  const retried = useRef(false);
  useEffect(() => {
    if (load?.state === "failed") return;
    if (retried.current && focusDropped()) firstAction(approval.id)?.focus();
    retried.current = false;
  }, [load?.state, approval.id]);

  return (
    <Card padding="md" {...builtInColors}>
      <Stack gap={4}>
        <MediaItem
          media={<IconBadge tone={pending ? "accent" : "neutral"} icon={<ClipboardCheckIcon />} />}
          title={request.question}
          titleLevel={3}
          description={showOrigin ? `${origin} · Run ${approval.run_id}` : undefined}
          trailing={<StatusIndicator tone={status.tone} label={status.label} />}
        />
        {/* Not while loading: what the daemon sent would be replaced a moment later. */}
        {loading ? null : <RequestDetails key={details} request={request} tool={approval.tool_name} onShown={onShown} />}
        {/* Below the request, which can be many screens long: they belong where the decision is made. */}
        {warned ? (
          <Stack id={warningId} gap={2}>
            {request.warnings.map((warning) => (
              <Notice key={warning} tone="warning">
                {warning}
              </Notice>
            ))}
          </Stack>
        ) : null}
        <LoadProblem
          id={reasonId}
          load={load}
          onRetry={() => {
            retried.current = true;
            retry();
          }}
        />
        {expires ? <Text tone="muted">Expires {expires} if you do not answer.</Text> : null}
        {cut && !pending ? <Text tone="muted">Only part of this request is shown.</Text> : null}
        {pending ? (
          // While a decision is sent the buttons stay focusable, so the pressed one keeps focus;
          // `useDecisionFocus` moves it on once the request is decided (it finds them by DECISION_ATTRIBUTE).
          <Stack direction="row" gap={3} align="center" justify="end" data-approval-decision={approval.id}>
            {waiting ? (
              <Text id={reasonId} role="status" tone="muted">
                Loading the whole request…
              </Text>
            ) : null}
            <Stack direction="row" gap={2}>
              <Button
                variant="outline"
                size="md"
                icon={<XIcon />}
                aria-label={labels.deny}
                disabled={busy}
                focusableWhenDisabled={busy}
                onClick={() => onDecide(false, shown)}
              >
                Deny
              </Button>
              <Button
                variant="primary"
                size="md"
                icon={<CheckIcon />}
                aria-label={labels.approve}
                aria-describedby={described || undefined}
                disabled={busy || !complete}
                focusableWhenDisabled={busy}
                onClick={() => onDecide(true, shown)}
              >
                Approve once
              </Button>
            </Stack>
          </Stack>
        ) : null}
      </Stack>
    </Card>
  );
}
