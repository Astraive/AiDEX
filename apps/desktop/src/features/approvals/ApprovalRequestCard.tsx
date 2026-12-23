import { CodeBlock, CodeDiff, MediaItem, Notice } from "@aidex/ui/components";
import { CheckIcon, ClipboardCheckIcon, XIcon } from "@aidex/ui/icons";
import { Button, Card, IconBadge, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import type { Approval, ApprovalStatus } from "@aidex/client/dto/sessions";
import { describeApproval } from "../../lib/approvalDescriptions";
import { RawDisclosure } from "../system/RawDisclosure";
import { approvable } from "./approvalDecision";
import { decisionLabels } from "./approvalLabels";

type Props = {
  approval: Approval;
  /** Disables the decision buttons while this or another decision is being sent. */
  busy?: boolean;
  /**
   * Called with the decision. The caller sends `approvalDecision(approval, approved, commandId)` to
   * `approval.respond`; nothing is decided locally.
   */
  onDecide: (approved: boolean) => void;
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
 * One broker approval request: the question in plain words, the command or file diff it would run
 * (untrusted text, shown as code that wraps, so none of it is out of view), the raw request behind a
 * disclosure, a warning when the request was truncated, and Approve once / Deny while it is pending. A
 * truncated request can be denied but not approved. Used by the conversation and by the Security approvals.
 */
export function ApprovalRequestCard({ approval, busy = false, onDecide, showOrigin = false }: Props) {
  const status = statusIndicator[approval.status];
  const pending = approval.status === "pending";
  const truncated = approval.arguments_truncated || approval.preview_truncated;
  const origin = approval.runtime_id ? `Runtime ${approval.runtime_id}` : "AiDEX Native";
  const request = describeApproval(approval);
  const labels = decisionLabels(approval, showOrigin, request.action);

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
        {/* Keyed by the request, so a different one starts from its own default. */}
        <RawDisclosure key={approval.id} label="Raw request" defaultOpen={request.rawOpen}>
          <CodeBlock wrap title={approval.tool_name} language="json" code={request.raw} />
        </RawDisclosure>
        {truncated ? (
          <Notice tone="warning">This request is too large to show completely. Deny it, or ask for a smaller action.</Notice>
        ) : null}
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
              onClick={() => onDecide(false)}
            >
              Deny
            </Button>
            <Button
              variant="primary"
              size="md"
              icon={<CheckIcon />}
              aria-label={labels.approve}
              disabled={busy || !approvable(approval)}
              focusableWhenDisabled={busy}
              onClick={() => onDecide(true)}
            >
              Approve once
            </Button>
          </Stack>
        ) : null}
      </Stack>
    </Card>
  );
}
