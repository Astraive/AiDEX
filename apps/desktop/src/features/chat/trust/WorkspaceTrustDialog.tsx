import { useEffect, useRef } from "react";
import { ProgramList } from "@aidex/ui/chat";
import { Dialog, Notice } from "@aidex/ui/components";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import type { WorkspaceTrust } from "@aidex/client/dto/runtime";
import { programOf, trustWarnings } from "./trustItems";

type Props = {
  /** What to decide about. Closed without it. */
  trust: WorkspaceTrust | undefined;
  runtimeName: string;
  projectName: string;
  isSaving: boolean;
  error: string | undefined;
  onDecide: (trusted: boolean) => void;
  onClose: () => void;
};

/**
 * Lists the files of a project that a runtime would run, before it runs any of them. Not trusting them is
 * the first answer and has the focus; closing answers nothing, and they stay off.
 */
export function WorkspaceTrustDialog({ trust, runtimeName, projectName, isSaving, error, onDecide, onClose }: Props) {
  const denyRef = useRef<HTMLButtonElement>(null);
  const items = trust?.items ?? [];
  // Another list than the one that was read: whoever is about to trust it starts from the safe answer again.
  const digest = trust?.digest;
  useEffect(() => denyRef.current?.focus(), [digest]);
  return (
    <Dialog
      open={trust !== undefined}
      title={`Let ${runtimeName} run files from ${projectName}?`}
      description="These files come with the project. They run as you, without asking for each step. Trust them only if you know who wrote them."
      size="lg"
      builtInColors
      dismissible={!isSaving}
      initialFocusRef={denyRef}
      onClose={onClose}
      footer={
        <>
          <Button variant="outline" disabled={isSaving} focusableWhenDisabled onClick={() => onDecide(true)}>
            Trust and run them
          </Button>
          <Button ref={denyRef} variant="primary" disabled={isSaving} focusableWhenDisabled onClick={() => onDecide(false)}>
            Do not trust
          </Button>
        </>
      }
    >
      <Stack gap={4}>
        {error ? (
          <Notice tone="danger" role="alert">
            {error}
          </Notice>
        ) : null}
        {trust?.state === "changed" ? (
          <Notice tone="warning">These files changed since you decided about them, so your last answer does not count any more.</Notice>
        ) : null}
        {trustWarnings(items).map((warning) => (
          <Notice key={warning} tone="warning">
            {warning}
          </Notice>
        ))}
        <ProgramList label="Files that would run" programs={items.map(programOf)} />
        <Text tone="muted">
          They can load packages and programs that are not in this list. With your trust {runtimeName} may also start agents of its
          own, which run their tools without asking.
        </Text>
        <Text tone="muted">
          Without it {runtimeName} still works in the project, but leaves all of this off. You are asked again when a file changes.
        </Text>
      </Stack>
    </Dialog>
  );
}
