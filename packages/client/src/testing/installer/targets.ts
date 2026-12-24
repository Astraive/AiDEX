// Where the mock computer can hold AiDEX: its removable drives, and the user's own folder.
import type { DriveHealth, VolumeInfo } from "../../dto/drive";
import type { Installation, InstallTarget, TargetInspection } from "../../dto/installer";
import { reject } from "../handlers";
import { jobError, setupError } from "./errors";
import type { InstallerOptions } from "./options";

const GB = 1024 ** 3;
const SCHEMA = 2;
const STANDARD_ROOT = "C:\\Users\\you\\AppData\\Local\\AiDEX";

export type Place = {
  root: string;
  volume: VolumeInfo;
  installation: Installation | null;
};

function place(
  root: string,
  label: string,
  totalGb: number,
  freeGb: number,
  volume: Partial<VolumeInfo> = {},
): Place {
  return {
    root,
    volume: {
      root,
      label,
      filesystem: "exFAT",
      total_bytes: totalGb * GB,
      free_bytes: Math.round(freeGb * GB),
      removable: "removable",
      system: false,
      has_aidex_manifest: false,
      schema_version: null,
      ...volume,
    },
    installation: null,
  };
}

/** What `place` holds once `version` is installed there. */
export function installed(place: Place, version: string, previous: string | null = null): Installation {
  place.volume.has_aidex_manifest = true;
  place.volume.schema_version = SCHEMA;
  place.installation = {
    version,
    previous,
    desktop: true,
    launcher: `${place.root.replace(/\\$/, "")}\\AiDEX.exe`,
    unfinished: false,
    running: false,
  };
  return place.installation;
}

/** Refuses the way the setup commands do when the operating system does not answer. */
const osFailure = (): never =>
  reject(setupError("internal", "drive_io", "Access is denied. (os error 5)"));

const refusal = ({ system, removable }: VolumeInfo): string | null =>
  system
    ? "This is the system drive that holds the operating system."
    : removable === "fixed"
      ? "This is an internal disk or the disk this computer runs from. AiDEX installs only on other removable or USB drives."
      : null;

export function createTargets({ scenario = "live", installed: version = "0.1.0" }: InstallerOptions) {
  const system = { filesystem: "NTFS", removable: "fixed", system: true } as const;
  const standard = place("C:\\", "Windows", 953, 412, system);
  standard.root = STANDARD_ROOT;
  const drives = [
    place("C:\\", "Windows", 953, 412, system),
    place("E:\\", "AIDEX", 256, 171),
    place("F:\\", "Portable SSD", 512, 498, { removable: "usb_fixed" }),
    place("G:\\", "Old stick", 8, 0.3),
    place("H:\\", "Travel", 64, 41),
  ];
  installed(drives[1], version);
  Object.assign(installed(drives[4], version), { unfinished: true });
  const found = scenario === "empty" ? [] : drives;

  const find = (target: InstallTarget): Place => {
    if (scenario === "errors") osFailure();
    if (target.mode === "standard") return standard;
    return (
      found.find((drive) => drive.root === target.root) ??
      reject(jobError("drive_removed", { detail: `drive root not found: ${target.root}` }))
    );
  };

  const health = (place: Place): DriveHealth => ({
    writable: scenario !== "read-only",
    free_bytes: place.volume.free_bytes,
    schema_version: SCHEMA,
    current_schema_version: SCHEMA,
    migration_required: false,
    migration_advice: null,
  });

  const inspect = (target: InstallTarget): TargetInspection => {
    const place = find(target);
    const reason = target.mode === "standard" ? null : refusal(place.volume);
    return {
      root: place.root,
      volume: place.volume,
      eligible: reason === null,
      ineligible_reason: reason,
      health: place.volume.has_aidex_manifest ? health(place) : null,
      health_error: null,
      installation: place.installation,
    };
  };

  return {
    find,
    inspect,
    volumes: () => (scenario === "errors" ? osFailure() : found.map((drive) => drive.volume)),
  };
}

export type Targets = ReturnType<typeof createTargets>;
