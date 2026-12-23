import { memo, useEffect, useId, useMemo, useRef } from "react";
import { CodeBlock, CodeDiff, InlineError, MediaItem, Notice } from "@aidex/ui/components";
import { CheckIcon, ClipboardCheckIcon, XIcon } from "@aidex/ui/icons";
import { Button, Card, IconBadge, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import type { Approval, ApprovalStatus } from "@aidex/client/dto/sessions";
import { describeApproval, type ApprovalDescription } from "../../lib/approvalDescriptions";
import { RawDisclosure } from "../system/RawDisclosure";
import { approvable } from "./approvalDecision";
import { decisionLabels } from "./approvalLabels";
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

/**
 * What the request would run or change (untrusted text, shown as code that wraps, so none of it is out
 * of view), and the raw request behind a disclosure. Memoized: a request can be a megabyte, and the
 * lists that hold it are read again several times a second.
 */
const RequestDetails = memo(function RequestDetails({ request, tool }: { request: ApprovalDescription; tool: string }) {
  return (
    <>
      {request.sections.map((section) => (
        <CodeBlock key={section.title} wrap title={section.title} code={section.text} />
      ))}
      {request.diffs.map((diff) => (
        <Stack key={diff.path} gap={2}>
          {!diff.patch ? (
            <Text>{diff.path}</Text>
          ) : diff.cut ? (
            <CodeBlock wrap title={diff.path} language="diff" code={diff.patch} />
          ) : (
            <CodeDiff fileName={diff.path} patch={diff.patch} />
          )}
          {diff.note ? <Text tone="muted">{diff.note}</Text> : null}
        </Stack>
      ))}
      {request.notes.map((note) => (
        <Text key={note} tone="muted">
          {note}
        </Text>
      ))}
      {request.warnings.map((warning) => (
        <Notice key={warning} tone="warning">
          {warning}
        </Notice>
      ))}
      <RawDisclosure label="Raw request" defaultOpen={request.rawOpen}>
        <CodeBlock wrap title={tool} language="json" code={request.raw} />
      </RawDisclosure>
    </>
  );
});

/** Why a waiting request cannot be approved yet, or at all. */
function LoadStatus({ id, load, onRetry }: { id: string; load: WholeRequest["load"]; onRetry: () => void }) {
  switch (load?.state) {
    case "loading":
      return (
        <Text id={id} role="status" tone="muted">
          Loading the whole request. You can approve it once all of it is shown.
        </Text>
      );
    case "failed":
      return (
        <InlineError id={id} retrying={load.retrying} onRetry={onRetry}>
          The rest of this request did not load: {load.message.replace(/\.$/, "")}. You can approve it once all of it is
          shown.
        </InlineError>
      );
    case "too_large":
      return (
        <Notice id={id} tone="warning">
          This request is too large to show completely, so you cannot approve it. Deny it, or ask for a smaller action.
        </Notice>
      );
    default:
      return null;
  }
}

/**
 * One broker approval request: the question in plain words, what it would run or change, and Approve
 * once / Deny while it is pending. A request that arrived cut is loaded whole first (`useWholeRequest`):
 * it can be denied at any time, and approved only once all of it is on screen. Used by the conversation
 * and by the Security approvals.
 */
export function ApprovalRequestCard({ approval, busy = false, onDecide, showOrigin = false }: Props) {
  const status = statusIndicator[approval.status];
  const pending = approval.status === "pending";
  const { approval: shown, load, retry } = useWholeRequest(approval);
  const cut = shown.arguments_truncated || shown.preview_truncated;
  const origin = approval.runtime_id ? `Runtime ${approval.runtime_id}` : "AiDEX Native";
  const request = useMemo(() => describeApproval(shown), [shown]);
  const labels = decisionLabels(approval, showOrigin, request.action);
  const reasonId = useId();

  // A retry that works takes its button away, and with it the focus: that goes to the first decision.
  const retried = useRef(false);
  useEffect(() => {
    if (load?.state === "failed") return;
    if (retried.current && focusDropped()) firstAction(approval.id)?.focus();
    retried.current = false;
  }, [load?.state, approval.id]);

  return (
    <Card padding="md">
      <Stack gap={4}>
        <MediaItem
          media={<IconBadge tone={pending ? "accent" : "neutral"} icon={<ClipboardCheckIcon />} />}
          title={request.question}
          titleLevel={3}
          description={showOrigin ? `${origin} · Run ${approval.run_id}` : undefined}
          trailing={<StatusIndicator tone={status.tone} label={status.label} />}
        />
        {/* Not while loading: what the daemon sent would be replaced a moment later. Keyed, so a
            different request, or one that is now whole, starts from its own raw request default. */}
        {load?.state === "loading" ? null : (
          <RequestDetails key={`${approval.id} ${cut}`} request={request} tool={approval.tool_name} />
        )}
        <LoadStatus
          id={reasonId}
          load={load}
          onRetry={() => {
            retried.current = true;
            retry();
          }}
        />
        {cut && !pending ? <Text tone="muted">Only part of this request is shown.</Text> : null}
        {pending ? (
          // While a decision is sent the buttons stay focusable, so the pressed one keeps focus;
          // `useDecisionFocus` moves it on once the request is decided (it finds them by DECISION_ATTRIBUTE).
          <Stack direction="row" gap={2} justify="end" data-approval-decision={approval.id}>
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
              aria-describedby={load ? reasonId : undefined}
              disabled={busy || !approvable(shown)}
              focusableWhenDisabled={busy}
              onClick={() => onDecide(true, shown)}
            >
              Approve once
            </Button>
          </Stack>
        ) : null}
      </Stack>
    </Card>
  );
}
