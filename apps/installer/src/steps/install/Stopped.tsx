import type { Ref } from "react";
import { Notice, PageHeader } from "@aidex/ui/components";
import { Button, Stack } from "@aidex/ui/primitives";
import type { TargetInspection } from "@aidex/client/dto/installer";
import { ErrorNotice } from "../../components/ErrorNotice";
import { stepLabel } from "../../lib/steps";
import { targetState, type InstallMode } from "../../lib/target";
import type { InstallRun } from "../../lib/useInstall";
import type { Query } from "../../lib/useQuery";

/** The version that is there is whole and at least as new, so there was nothing to do. */
export const isNotNeeded = (run: InstallRun): boolean =>
  run.phase === "failed" && run.error.kind === "not_newer";

/** What the interrupted install left, as the place says it now. Without an answer it is not known. */
function leftBehind(
  mode: InstallMode,
  { data, error, loading }: Query<TargetInspection>,
  damaged: boolean,
): string | null {
  if (!data) {
    if (!error) return null;
    return mode === "portable"
      ? "Setup cannot look at the drive now. Connect it and check again to see what is installed."
      : "Setup cannot look at the folder now. Check again to see what is installed.";
  }
  if (loading) return null;
  const state = targetState(mode, data, damaged);
  return data.installation?.unfinished
    ? `${state} Try again to put it in order.`
    : `${state} Your files were not changed.`;
}

type Props = {
  mode: InstallMode;
  run: Extract<InstallRun, { phase: "cancelled" | "failed" }>;
  inspection: Query<TargetInspection>;
  titleRef: Ref<HTMLHeadingElement>;
};

export function Stopped({ mode, run, inspection, titleRef }: Props) {
  const state = leftBehind(mode, inspection, run.damaged);
  const notNeeded = isNotNeeded(run);
  return (
    <>
      <PageHeader
        eyebrow={stepLabel("install")}
        title={
          run.phase === "cancelled"
            ? "The installation was cancelled"
            : notNeeded
              ? "Nothing had to be installed"
              : "The installation did not finish"
        }
        titleRef={titleRef}
      />
      <Stack gap={3}>
        {run.phase === "failed" ? (
          notNeeded ? <Notice role="status">{run.error.message}</Notice> : <ErrorNotice error={run.error} />
        ) : null}
        {state ? <Notice>{state}</Notice> : null}
        {inspection.error ? (
          <Stack direction="row">
            <Button onClick={inspection.reload} disabled={inspection.loading} focusableWhenDisabled>
              Check again
            </Button>
          </Stack>
        ) : null}
      </Stack>
    </>
  );
}
