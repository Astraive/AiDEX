import type { Ref } from "react";
import type { TargetInspection } from "@aidex/client/dto/installer";
import type { InstallRun } from "../../lib/useInstall";
import type { Query } from "../../lib/useQuery";
import type { InstallMode } from "../../lib/target";
import { Finished } from "./Finished";
import { Progress } from "./Progress";
import { Stopped } from "./Stopped";
import type { Launch } from "./useLaunch";

export type InstallStepProps = {
  mode: InstallMode;
  run: InstallRun;
  /** The place, looked at again once the install is over. */
  inspection: Query<TargetInspection>;
  launch: Launch;
  titleRef: Ref<HTMLHeadingElement>;
};

/** Step 4: the install as it runs, and how it ended. */
export function InstallStep({ mode, run, inspection, launch, titleRef }: InstallStepProps) {
  switch (run.phase) {
    case "idle":
      return null;
    case "starting":
    case "running":
      return <Progress mode={mode} root={inspection.data?.root} run={run} titleRef={titleRef} />;
    case "finished":
      return (
        <Finished mode={mode} job={run.job} target={inspection.data} launch={launch} titleRef={titleRef} />
      );
    case "cancelled":
    case "failed":
      return <Stopped mode={mode} run={run} inspection={inspection} titleRef={titleRef} />;
  }
}
