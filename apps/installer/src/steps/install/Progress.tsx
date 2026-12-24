import type { Ref } from "react";
import { Notice, PageHeader, StepList, type Step } from "@aidex/ui/components";
import { Heading, ProgressBar, Stack, Text } from "@aidex/ui/primitives";
import type { InstallJob } from "@aidex/client/dto/installer";
import { formatBytes } from "@aidex/client/format";
import { stepLabel } from "../../lib/steps";
import type { InstallMode } from "../../lib/target";
import type { InstallRun } from "../../lib/useInstall";

const phases: readonly { id: InstallJob["phase"]; title: string }[] = [
  { id: "check", title: "Check the package and the free space" },
  { id: "copy", title: "Copy the files" },
  { id: "verify", title: "Check every copied file" },
  { id: "test", title: "Try the new version" },
  { id: "activate", title: "Switch to the new version" },
];

/** Whole percents that say 100 only when everything is done. */
export const percentOf = ({ bytes_done, bytes_total }: Pick<InstallJob, "bytes_done" | "bytes_total">): number =>
  bytes_total > 0 ? Math.min(99, Math.floor((bytes_done / bytes_total) * 100)) : 0;

type Props = {
  mode: InstallMode;
  root: string | undefined;
  run: Extract<InstallRun, { phase: "starting" | "running" }>;
  titleRef: Ref<HTMLHeadingElement>;
};

export function Progress({ mode, root, run, titleRef }: Props) {
  const job = run.phase === "running" ? run.job : null;
  const active = phases.findIndex(({ id }) => id === (job?.phase ?? "check"));
  const percent = job ? percentOf(job) : 0;
  const steps: Step[] = phases.map(({ title }, index) => ({
    title,
    status: index < active ? "done" : index === active ? "active" : "pending",
  }));
  return (
    <>
      <PageHeader eyebrow={stepLabel("install")} title="Installing AiDEX" description={job?.drive_root ?? root} titleRef={titleRef} />
      <Stack gap={3}>
        <Stack direction="row" justify="between" align="end" gap={4}>
          <Heading level={2}>{percent}%</Heading>
          <Text variant="label" tone="secondary">
            {job?.bytes_total ? `${formatBytes(job.bytes_done)} of ${formatBytes(job.bytes_total)} written and checked` : "Starting…"}
          </Text>
        </Stack>
        <ProgressBar label="Installation" value={percent} />
      </Stack>
      <StepList steps={steps} />
      {run.phase === "running" && run.stop === "late" ? (
        <Notice role="status">It is too late to cancel: AiDEX is switching to the new version.</Notice>
      ) : mode === "portable" ? (
        <Notice>Keep the drive connected until the installation is finished.</Notice>
      ) : null}
    </>
  );
}
