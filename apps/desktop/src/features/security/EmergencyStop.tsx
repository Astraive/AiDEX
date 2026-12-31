import { useEffect, useRef, useState } from "react";
import { DangerAction, DangerZone, Dialog, InlineError, Notice } from "@aidex/ui/components";
import { PlayIcon, StopIcon } from "@aidex/ui/icons";
import { Button, Checkbox, Stack, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { toAidexError } from "@aidex/client/errors";
import type { EmergencyReport } from "@aidex/client/dto/policy";
import type { BridgeQuery } from "../../hooks/useBridgeQuery";
import { firstControl } from "../../hooks/useRemovalFocus";
import type { PolicyRead } from "./useSecurityStatus";

type Props = {
  policy: BridgeQuery<PolicyRead>;
  /** Reads the page's status again after a stop or a resume. */
  onChanged: () => void;
};

/** The latest thing learned about the stop, from a call made here or a read begun after it. */
type Known = { reason?: string; report?: EmergencyReport; at: number };

/** `emergency.stop` and `emergency.resume`: end all agent work at once, and allow it again. */
export function EmergencyStop({ policy, onChanged }: Props) {
  const [confirming, setConfirming] = useState(false);
  const [lockVault, setLockVault] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  // The stop and resume answers are believed at once: `policy.show` shares its connection with
  // other calls and may take long to answer, or fail. Only a read begun later replaces them.
  const [known, setKnown] = useState<Known>();
  const read = policy.data;
  let current = known;
  if (read && (!known || read.began > known.at)) {
    const reason = read.emergency_stop;
    current = { reason, report: reason ? known?.report : undefined, at: read.began };
    setKnown(current);
  }
  const reason = current?.reason;
  const report = current?.report;
  // Resume leaves with the banner, so focus goes on to the stop button that takes its place.
  const zone = useRef<HTMLDivElement>(null);
  const resumed = useRef(false);
  useEffect(() => {
    if (reason || !resumed.current) return;
    resumed.current = false;
    firstControl(zone.current)?.focus();
  }, [reason]);

  const act = async (perform: () => Promise<void>) => {
    setBusy(true);
    setError(undefined);
    try {
      await perform();
    } catch (caught) {
      setError(toAidexError(caught).message);
    } finally {
      setBusy(false);
      policy.refetch();
      onChanged();
    }
  };
  const stop = () =>
    act(async () => {
      const report = await call("emergency.stop", { lock_vault: lockVault });
      setKnown({ reason: report.reason, report, at: performance.now() });
      setConfirming(false);
    });
  const resume = () =>
    act(async () => {
      await call("emergency.resume");
      resumed.current = true;
      setKnown({ at: performance.now() });
    });
  const close = () => {
    if (busy) return;
    setConfirming(false);
    setError(undefined);
  };

  return (
    <Stack gap={3}>
      {report ? <Report report={report} /> : null}
      {error && !confirming ? (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      ) : null}
      {/* The stop needs no read, so a failed one never takes the button away. */}
      {policy.error ? (
        <InlineError onRetry={policy.refetch}>
          {reason ? "Could not check the emergency stop again" : "Could not check whether an emergency stop is on"}:{" "}
          {policy.error.message}
        </InlineError>
      ) : null}
      {reason ? (
        <Notice tone="danger" variant="banner">
          <Stack gap={3} align="start">
            <Text as="span">
              Emergency stop is on. Agent runtimes and online models stay off until you resume. Stopped runs do not start
              again. Reason: {reason}
            </Text>
            <Button
              variant="primary"
              icon={<PlayIcon />}
              disabled={busy}
              focusableWhenDisabled={busy}
              onClick={() => void resume()}
            >
              {busy ? "Resuming…" : "Resume"}
            </Button>
          </Stack>
        </Notice>
      ) : (
        <Stack ref={zone}>
          <DangerZone title="Emergency stop" titleLevel={2}>
            <DangerAction
              title="Stop everything now"
              description="Ends every run, tool and agent runtime now, and cancels what waits for approval. Agent runtimes and online models stay off until you resume."
              actionLabel="Emergency stop"
              onAction={() => setConfirming(true)}
            />
          </DangerZone>
        </Stack>
      )}
      <Dialog
        open={confirming}
        title="Stop everything?"
        description="Work in progress is cut off and cannot be continued."
        onClose={close}
      >
        <Stack gap={4}>
          <Checkbox
            label="Also lock the vault"
            description="Every secret then needs your passphrase again."
            checked={lockVault}
            onCheckedChange={setLockVault}
          />
          {error ? (
            <Notice tone="danger" role="alert">
              {error}
            </Notice>
          ) : null}
          <Stack direction="row" gap={2} justify="end">
            <Button variant="ghost" disabled={busy} onClick={close}>
              Cancel
            </Button>
            <Button
              variant="danger"
              icon={<StopIcon />}
              disabled={busy}
              focusableWhenDisabled={busy}
              onClick={() => void stop()}
            >
              {busy ? "Stopping…" : "Stop everything"}
            </Button>
          </Stack>
        </Stack>
      </Dialog>
    </Stack>
  );
}

const counted = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/** What the last stop here ended. */
function Report({ report }: { report: EmergencyReport }) {
  return (
    <>
      <Notice tone="success" role="status">
        Stopped {counted(report.terminated_processes, "process", "processes")}, cancelled{" "}
        {counted(report.cancelled_calls, "tool call")} and {counted(report.cancelled_approvals.length, "approval")}.
        {report.vault_locked ? " The vault is locked." : ""}
      </Notice>
      {report.failed_terminations ? (
        <Notice tone="danger" role="alert">
          {counted(report.failed_terminations, "process", "processes")} could not be confirmed ended.
        </Notice>
      ) : null}
    </>
  );
}
