import type { Ref } from "react";
import { KeyValueList, Notice, PageHeader } from "@aidex/ui/components";
import { Stack } from "@aidex/ui/primitives";
import type { InstallJob, TargetInspection } from "@aidex/client/dto/installer";
import { ErrorNotice } from "../../components/ErrorNotice";
import { stepLabel } from "../../lib/steps";
import type { InstallMode } from "../../lib/target";
import type { Launch } from "./useLaunch";

function title(report: NonNullable<InstallJob["report"]>): string {
  switch (report.action) {
    case "upgrade":
      return `AiDEX was upgraded to ${report.version}`;
    case "repair":
      return `AiDEX ${report.version} was repaired`;
    case "up_to_date":
      return `AiDEX ${report.version} is complete`;
    default:
      return `AiDEX ${report.version} is installed`;
  }
}

type Props = {
  mode: InstallMode;
  job: InstallJob;
  target: TargetInspection | null;
  launch: Launch;
  titleRef: Ref<HTMLHeadingElement>;
};

export function Finished({ mode, job, target, launch, titleRef }: Props) {
  const { report } = job;
  if (!report) return null;
  const installation = target?.installation;
  const facts = [
    { label: mode === "portable" ? "Drive" : "Folder", value: target?.root ?? job.drive_root },
    ...(installation?.launcher ? [{ label: "Start AiDEX with", value: installation.launcher }] : []),
    ...(report.previous ? [{ label: "Way back", value: `AiDEX ${report.previous} stays installed` }] : []),
  ];
  return (
    <>
      <PageHeader
        eyebrow={stepLabel("install")}
        title={title(report)}
        description={
          report.action === "up_to_date"
            ? "Every file is there and unchanged. Nothing had to be replaced."
            : "The signature and every file were checked."
        }
        titleRef={titleRef}
      />
      <KeyValueList items={facts} />
      <Stack gap={3}>
        {report.warnings.map((warning) => (
          <Notice key={warning} tone="warning">
            {warning}
          </Notice>
        ))}
        {launch.state === "open" ? (
          <Notice tone="success" variant="banner" role="status">
            AiDEX was started. You can close Setup.
          </Notice>
        ) : null}
        {launch.error ? <ErrorNotice error={launch.error} /> : null}
        {installation && !installation.desktop ? (
          <Notice>This package has no desktop app. Start AiDEX in a terminal with the file above.</Notice>
        ) : null}
        {installation?.running && launch.state !== "open" && report.action !== "up_to_date" ? (
          <Notice>AiDEX is open already. Close it and open it again to use the new version.</Notice>
        ) : null}
        <Notice>
          You set up models, agents and accounts in AiDEX itself.
          {mode === "portable" ? " Eject the drive before you unplug it." : ""}
        </Notice>
      </Stack>
    </>
  );
}
