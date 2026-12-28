import type { Ref } from "react";
import { KeyValueList, PageHeader, SectionHeader } from "@aidex/ui/components";
import { FolderIcon } from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { ErrorNotice } from "../../components/ErrorNotice";
import { packageFacts } from "../../components/packageFacts";
import { stepLabel } from "../../lib/steps";
import type { PackageChoice } from "../../lib/usePackage";

export type PackageStepProps = {
  choice: PackageChoice;
  onChoose: () => void;
  titleRef: Ref<HTMLHeadingElement>;
};

/** Step 2: the package next to Setup, or a file the user chooses. */
export function PackageStep({ choice, onChoose, titleRef }: PackageStepProps) {
  const { report, error, loading, choosing } = choice;
  return (
    <>
      <PageHeader
        eyebrow={stepLabel("package")}
        title="Choose the AiDEX package"
        description="The package holds the app. Setup installs it only if its signature is from a publisher that this version of Setup trusts."
        titleRef={titleRef}
      />
      <Stack gap={3}>
        <SectionHeader
          title="Package"
          meta={loading ? "Looking next to Setup…" : choosing ? "Checking…" : undefined}
          actions={
            <Button
              variant={report ? "outline" : "primary"}
              icon={<FolderIcon />}
              onClick={onChoose}
              disabled={choosing}
              focusableWhenDisabled
            >
              {report ? "Choose another file" : "Choose a file"}
            </Button>
          }
        />
        {report ? (
          <Text>{report.name}</Text>
        ) : loading ? null : (
          <Text>Setup found no package next to it. Choose the .zip or .tar.gz file that you downloaded.</Text>
        )}
        {report?.details ? (
          <KeyValueList items={[{ label: "Version", value: report.details.version }, ...packageFacts(report.details)]} />
        ) : null}
        {report?.error ? <ErrorNotice key={report.path} error={report.error} /> : null}
        {error ? <ErrorNotice error={error} /> : null}
      </Stack>
    </>
  );
}
