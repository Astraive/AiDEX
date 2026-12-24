import type { Ref } from "react";
import { KeyValueList, Notice, PageHeader, SectionHeader } from "@aidex/ui/components";
import { RefreshIcon } from "@aidex/ui/icons";
import { Button, IconButton, Stack } from "@aidex/ui/primitives";
import type { InstallPlan } from "@aidex/client/dto/installer";
import { formatBytes } from "@aidex/client/format";
import { ErrorNotice } from "../../components/ErrorNotice";
import { packageFacts } from "../../components/packageFacts";
import { stepLabel, type StepId } from "../../lib/steps";
import type { InstallMode } from "../../lib/target";
import type { Query } from "../../lib/useQuery";

/** What the install does, in the words of its button. */
export function installVerb({ action, target }: InstallPlan): string {
  if (action === "upgrade") return "Upgrade";
  if (action === "up_to_date") return target.installation?.unfinished ? "Finish" : "Check and repair";
  return "Install";
}

function whatHappens({ action, package: details, target }: InstallPlan): string {
  const from = target.installation?.version;
  switch (action) {
    case "upgrade":
      return `Upgrade from ${from} to ${details?.version}. ${from} stays as the way back.`;
    case "up_to_date":
      return `${details?.version} is there already. Setup checks every file and replaces damaged ones.`;
    case null:
      return "Nothing until the problem above is solved";
    default:
      return `Install AiDEX ${details?.version}`;
  }
}

export type ReviewStepProps = {
  mode: InstallMode;
  plan: Query<InstallPlan>;
  onChange: (step: StepId) => void;
  titleRef: Ref<HTMLHeadingElement>;
};

/** Step 3: what the install will do, after everything that can be checked was checked. */
export function ReviewStep({ mode, plan, onChange, titleRef }: ReviewStepProps) {
  const { data, error, loading, reload } = plan;
  const place = data?.problems.find(({ check }) => check === "target" || check === "space");
  const other = data?.problems.find(({ check }) => check === "package" || check === "version");
  return (
    <>
      <PageHeader
        eyebrow={stepLabel("review")}
        title="Check before you install"
        description="Nothing has been written yet."
        titleRef={titleRef}
      />
      {data?.problems.length || error ? (
        <Stack gap={3}>
          {data?.problems.map((problem) => <ErrorNotice key={problem.check} error={problem.error} />)}
          {error ? <ErrorNotice error={error} /> : null}
          {place || other || error ? (
            <Stack direction="row" gap={2} wrap>
              {place || error ? <Button onClick={() => onChange("target")}>Choose another location</Button> : null}
              {other ? <Button onClick={() => onChange("package")}>Choose another package</Button> : null}
            </Stack>
          ) : null}
        </Stack>
      ) : null}
      <Stack gap={3}>
        <SectionHeader
          title="Summary"
          meta={loading ? "Checking the signature and the free space…" : undefined}
          actions={
            <IconButton
              label="Check again"
              icon={<RefreshIcon />}
              variant="soft"
              size="lg"
              onClick={reload}
            />
          }
        />
        {data ? (
          <KeyValueList
            items={[
              { label: "What happens", value: whatHappens(data) },
              { label: mode === "portable" ? "Drive" : "Folder", value: data.target.root },
              ...(data.package ? packageFacts(data.package) : []),
              {
                label: "Free space",
                value: data.package
                  ? `${formatBytes(data.free_bytes)} · needs ${formatBytes(data.package.required_bytes)}`
                  : formatBytes(data.free_bytes),
              },
            ]}
          />
        ) : null}
        {data && mode === "portable" && !data.problems.length ? (
          <Notice>Keep the drive connected until the installation is finished.</Notice>
        ) : null}
      </Stack>
    </>
  );
}
