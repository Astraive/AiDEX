import { useState } from "react";
import { Dialog, Notice } from "@aidex/ui/components";
import { Button, Select, Stack, Text } from "@aidex/ui/primitives";
import type { ConversationMode, PermissionMode } from "@aidex/client/dto/sessions";
import { PERMISSION_LABELS, permissionDescription } from "../continuation/permissions";
import { canContinueAsAgent, modeOptions } from "../thread/modes";
import type { ThreadChanges } from "../thread/useThreadChanges";
import type { ThreadSetup } from "../thread/useThreadSetup";

type Props = {
  open: boolean;
  onClose: () => void;
  setup: ThreadSetup;
  changes: ThreadChanges;
  isDisabled: boolean;
  shellNeedsFullAccess: boolean;
  onContinueAsAgent: () => void;
  /** Shows what the runtime may run of the project, to change it. False: the project has nothing to run. */
  onReviewTrust: () => Promise<boolean>;
};

const PERMISSIONS: readonly PermissionMode[] = ["supervised", "auto_accept_edits", "auto", "full_access"];

/** How far the agent of an external runtime goes without asking. The runtime keeps to it, not AiDEX. */
function runtimeHint(permission: PermissionMode, name: string, isOnly: boolean): string {
  if (isOnly) return `${name} always runs with full access.`;
  if (permission === "full_access") return `${name} runs commands and changes files without asking.`;
  if (permission === "auto_accept_edits") return `${name} changes files by itself, and asks before other actions that change something.`;
  return `${name} asks before it does something that can change files or run a command.`;
}

/** The mode of a thread, and what its agent may do without asking. */
export function ModeDialog({ open, onClose, setup, changes, isDisabled, onContinueAsAgent, onReviewTrust, ...props }: Props) {
  const { mode, permission, offeredPermissions, isExternal, project } = setup;
  const [hasNothingToTrust, setHasNothingToTrust] = useState(false);
  const runtime = setup.current.provider?.name ?? "This runtime";
  // Auto does what Supervised does, so only a thread that has it already shows it.
  const offered = PERMISSIONS.filter(
    (value) => value === permission || (value !== "auto" && (offeredPermissions?.includes(value) ?? true)),
  );
  const changeMode = async (next: ConversationMode) => {
    if (next === "agent" && canContinueAsAgent(setup)) onContinueAsAgent();
    else if (await changes.changeMode(next)) onClose();
  };
  const review = () =>
    changes.act(async () => {
      const hasFiles = await onReviewTrust();
      setHasNothingToTrust(!hasFiles);
      if (hasFiles) onClose();
    });
  return (
    <Dialog open={open} title="Mode and permissions" onClose={onClose}>
      <Stack gap={4}>
        {changes.error ? (
          <Notice tone="danger" role="alert">
            {changes.error}
          </Notice>
        ) : null}
        <Select
          label="Mode"
          disabled={isDisabled}
          value={mode}
          options={modeOptions(setup)}
          onChange={(event) => void changeMode(event.target.value as ConversationMode)}
        />
        {mode === "chat" ? null : (
          <Select
            label="Permissions"
            disabled={isDisabled || offered.length < 2}
            hint={
              isExternal
                ? runtimeHint(permission, runtime, offered.length < 2)
                : permissionDescription(permission, { shellNeedsFullAccess: props.shellNeedsFullAccess })
            }
            value={permission}
            options={offered.map((value) => ({ value, label: PERMISSION_LABELS[value] }))}
            onChange={(event) => void changes.changePermission(event.target.value as PermissionMode)}
          />
        )}
        {setup.asksForTrust && project ? (
          <Stack gap={2} align="start">
            <Button variant="outline" size="sm" disabled={isDisabled} onClick={() => void review()}>
              Files {runtime} may run…
            </Button>
            {hasNothingToTrust ? (
              <Text tone="muted" role="status">
                {project.name} has no extensions, hooks or other files that {runtime} would run.
              </Text>
            ) : null}
          </Stack>
        ) : null}
        <Text tone="muted">Plan and Agent need a project. Chat works without one.</Text>
      </Stack>
    </Dialog>
  );
}
