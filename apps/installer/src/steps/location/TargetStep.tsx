import type { Ref } from "react";
import { InlineError, PageHeader, SectionHeader } from "@aidex/ui/components";
import { LaptopIcon, RefreshIcon, UsbDriveIcon } from "@aidex/ui/icons";
import { Badge, ChoiceCardGroup, IconButton, Stack, Text, type ChoiceCardOption } from "@aidex/ui/primitives";
import { isEligibleVolume, removableLabels, type VolumeInfo } from "@aidex/client/dto/drive";
import type { TargetInspection } from "@aidex/client/dto/installer";
import { ErrorKind, type AidexError } from "@aidex/client/errors";
import { formatBytes } from "@aidex/client/format";
import { TargetNotices } from "../../components/TargetNotices";
import { stepLabel } from "../../lib/steps";
import type { InstallMode } from "../../lib/target";
import type { Query } from "../../lib/useQuery";

const modes: readonly ChoiceCardOption<InstallMode>[] = [
  {
    value: "portable",
    title: "Portable",
    description: "On a USB drive. Take AiDEX and your work to any computer.",
    icon: <UsbDriveIcon />,
    meta: <Badge tone="neutral">Recommended</Badge>,
  },
  {
    value: "standard",
    title: "Standard",
    description: "On this computer, in your own user folder. No administrator rights needed.",
    icon: <LaptopIcon />,
  },
];

function driveBadge(volume: VolumeInfo) {
  if (volume.system) return <Badge tone="neutral">System drive</Badge>;
  if (volume.removable === "unknown") return <Badge tone="neutral">Cannot be used</Badge>;
  if (!isEligibleVolume(volume)) return <Badge tone="neutral">Not a USB drive</Badge>;
  if (volume.has_aidex_manifest) return <Badge tone="accent">Has AiDEX files</Badge>;
  return null;
}

const freeSpace = ({ free_bytes }: VolumeInfo): string =>
  free_bytes === null ? "Free space unknown" : `${formatBytes(free_bytes)} free`;

function driveOption(volume: VolumeInfo): ChoiceCardOption<string> {
  const space =
    volume.total_bytes === null
      ? "Size unknown"
      : volume.free_bytes === null
        ? formatBytes(volume.total_bytes)
        : `${freeSpace(volume)} of ${formatBytes(volume.total_bytes)}`;
  return {
    value: volume.root,
    title: `${volume.label ?? "Untitled drive"} (${volume.root})`,
    description: [removableLabels[volume.removable], volume.filesystem, space].filter(Boolean).join(" · "),
    meta: driveBadge(volume),
    disabled: !isEligibleVolume(volume),
  };
}

const readError = (error: AidexError, what: string): string =>
  error.kind === ErrorKind.bridgeUnavailable
    ? "This page runs in a browser. Open the AiDEX Setup app to install AiDEX."
    : `Setup could not read ${what}: ${error.message}`;

export type TargetStepProps = {
  mode: InstallMode;
  onModeChange: (mode: InstallMode) => void;
  driveRoot: string | null;
  onDriveChange: (root: string) => void;
  drives: Query<VolumeInfo[]>;
  /** The chosen place; nothing before one is chosen. */
  inspection: Query<TargetInspection>;
  /** Look at the drives and the chosen place again. */
  onRefresh: () => void;
  titleRef: Ref<HTMLHeadingElement>;
};

/** Step 1: a removable drive, or the folder of the current user. */
export function TargetStep({
  mode,
  onModeChange,
  driveRoot,
  onDriveChange,
  drives,
  inspection,
  onRefresh,
  titleRef,
}: TargetStepProps) {
  const portable = mode === "portable";
  const busy = portable ? drives.loading : inspection.loading;
  return (
    <>
      <PageHeader
        eyebrow={stepLabel("target")}
        title="Where do you want to install AiDEX?"
        description="Setup only adds its own folders. It never formats a drive or changes your files."
        titleRef={titleRef}
      />
      <ChoiceCardGroup
        label="Location"
        labelVisibility="hidden"
        options={modes}
        value={mode}
        onValueChange={onModeChange}
        columns={2}
      />
      <Stack gap={3}>
        <SectionHeader
          title={portable ? "Drive" : "Folder"}
          meta={busy ? "Looking…" : undefined}
          actions={
            <IconButton
              label={portable ? "Look for drives again" : "Check the folder again"}
              icon={<RefreshIcon />}
              variant="soft"
              size="lg"
              onClick={onRefresh}
            />
          }
        />
        {portable ? (
          <Drives drives={drives} driveRoot={driveRoot} onDriveChange={onDriveChange} onRefresh={onRefresh} />
        ) : inspection.data ? (
          <Text>
            {inspection.data.root} · {freeSpace(inspection.data.volume)}
          </Text>
        ) : null}
        {inspection.error ? (
          <InlineError onRetry={onRefresh} retrying={inspection.loading}>
            {readError(inspection.error, portable ? "this drive" : "your user folder")}
          </InlineError>
        ) : null}
        {inspection.data ? <TargetNotices mode={mode} target={inspection.data} /> : null}
      </Stack>
    </>
  );
}

function Drives({
  drives,
  driveRoot,
  onDriveChange,
  onRefresh,
}: Pick<TargetStepProps, "drives" | "driveRoot" | "onDriveChange" | "onRefresh">) {
  if (drives.error)
    return (
      <InlineError onRetry={onRefresh} retrying={drives.loading}>
        {readError(drives.error, "the drives of this computer")}
      </InlineError>
    );
  if (!drives.data) return null;
  const usable = drives.data.filter(isEligibleVolume);
  const others = drives.data.filter((volume) => !isEligibleVolume(volume));
  if (!usable.length)
    return (
      <>
        <Text>No USB drive found. Connect one, then look again.</Text>
        {others.length ? (
          <Text variant="label" tone="muted">
            Setup does not use the system drive or internal disks.
          </Text>
        ) : null}
      </>
    );
  return (
    <ChoiceCardGroup
      label="Drive"
      labelVisibility="hidden"
      variant="rows"
      options={usable.concat(others).map(driveOption)}
      value={driveRoot ?? ""}
      onValueChange={onDriveChange}
    />
  );
}
