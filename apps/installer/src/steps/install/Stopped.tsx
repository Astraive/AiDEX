import type { Ref } from "react";
import { Notice, PageHeader } from "@aidex/ui/components";
import { Stack } from "@aidex/ui/primitives";
import type { TargetInspection } from "@aidex/client/dto/installer";
import { ErrorNotice } from "../../components/ErrorNotice";
import { stepLabel } from "../../lib/steps";
import { targetState, type InstallMode } from "../../lib/target";
import type { InstallRun } from "../../lib/useInstall";
import type { Query } from "../../lib/useQuery";

/** What the interrupted install left, as the place says it now. */
function leftBehind(mode: InstallMode, { data, error, loading }: Query<TargetInspection>): string | null {
  if (loading) return null;
  if (!data) return error ? "Setup cannot look at the place now. Whatever was installed there was not replaced." : null;
  return data.installation?.unfinished
    ? `${targetState(mode, data)} Try again to put it in order.`
    : `${targetState(mode, data)} Your files were not changed.`;
}

type Props = {
  mode: InstallMode;
  run: Extract<InstallRun, { phase: "cancelled" | "failed" }>;
  inspection: Query<TargetInspection>;
  titleRef: Ref<HTMLHeadingElement>;
};

export function Stopped({ mode, run, inspection, titleRef }: Props) {
  const state = leftBehind(mode, inspection);
  return (
    <>
      <PageHeader
        eyebrow={stepLabel("install")}
        title={run.phase === "cancelled" ? "The installation was cancelled" : "The installation did not finish"}
        titleRef={titleRef}
      />
      <Stack gap={3}>
        {run.phase === "failed" ? <ErrorNotice error={run.error} /> : null}
        {state ? <Notice>{state}</Notice> : null}
      </Stack>
    </>
  );
}
