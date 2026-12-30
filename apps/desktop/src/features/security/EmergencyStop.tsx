import { useEffect, useRef, useState } from "react";
import { DangerAction, DangerZone, Dialog, InlineError, Notice } from "@aidex/ui/components";
import { PlayIcon, StopIcon } from "@aidex/ui/icons";
import { Button, Checkbox, Stack, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { toAidexError } from "@aidex/client/errors";
import type { EmergencyReport, PolicyStatus } from "@aidex/client/dto/policy";
import type { BridgeQuery } from "../../hooks/useBridgeQuery";
import { firstControl } from "../../hooks/useRemovalFocus";

type Props = {
  policy: BridgeQuery<PolicyStatus>;
  /** Reads the page's status again after a stop or a resume. */
  onChanged: () => void;
};

/** `emergency.stop` and `emergency.resume`: end all agent work at once, and allow it again. */
export function EmergencyStop({ policy, onChanged }: Props) {
  const [confirming, setConfirming] = useState(false);
  const [lockVault, setLockVault] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [report, setReport] = useState<EmergencyReport>();
  const reason = policy.data?.emergency_stop;
  // The report belongs to the stop in effect: once that was lifted, here or elsewhere, it goes.
  const wasStopped = useRef(false);
  useEffect(() => {
    if (reason) wasStopped.current = true;
    else if (policy.data && wasStopped.current) {
      wasStopped.current = false;
      setReport(undefined);
    }
  }, [policy.data, reason]);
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
      setReport(await call("emergency.stop", { lock_vault: lockVault }));
      setConfirming(false);
    });
  const resume = () =>
    act(async () => {
      await call("emergency.resume");
      resumed.current = true;
    });
  const close = () => {
    if (busy) return;
    setConfirming(false);
    setError(undefined);
  };

  return (
    <Stack gap={3}>
      {report && (reason || !policy.data) ? <Report report={report} /> : null}
      {error && !confirming ? (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      ) : null}
      {/* The stop needs no read, so a failed one never takes the button away. */}
      {policy.error ? (
        <InlineError onRetry={policy.refetch}>
          Could not check whether an emergency stop is on: {policy.error.message}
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
