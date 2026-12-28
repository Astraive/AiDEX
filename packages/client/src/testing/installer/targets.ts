// Where the mock computer can hold AiDEX: its removable drives, and the user's own folder.
import type { DriveHealth, VolumeInfo } from "../../dto/drive";
import type { Installation, InstallTarget, TargetInspection } from "../../dto/installer";
import { reject } from "../handlers";
import { jobError, setupError } from "./errors";
import type { InstallerOptions } from "./options";

const GB = 1024 ** 3;
const SCHEMA = 2;
/** The package that the drives with AiDEX have, and that the file dialog gives. */
export const SIGNED_PACKAGE = "aidex-portable-0.2.0-windows-x64.zip";
const STANDARD_ROOT = "C:\\Users\\you\\AppData\\Local\\AiDEX";

export type Place = {
  root: string;
  volume: VolumeInfo;
  installation: Installation | null;
  /** The file name of the package that is installed. */
  build: string | null;
  /** What an interrupted install left there. */
  leftoverBytes: number;
  /** It was unplugged, and is back after the next inspection. */
  unplugged: boolean;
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
    build: null,
    leftoverBytes: 0,
    unplugged: false,
  };
}

/** What `place` holds once `version` is installed there from the package `build`. */
export function installed(
  place: Place,
  build: string,
  version: string,
  previous: string | null = null,
): Installation {
  place.build = build;
  place.volume.free_bytes = (place.volume.free_bytes ?? 0) + place.leftoverBytes;
  place.leftoverBytes = 0;
  place.volume.has_aidex_manifest = true;
  place.volume.schema_version = SCHEMA;
  place.installation = {
    version,
    previous,
    desktop: true,
    launcher: `${place.root.replace(/\\$/, "")}\\AiDEX.exe`,
    unfinished: false,
    running: place.installation?.running ?? false,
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

export function createTargets({
  scenario = "live",
  installed: version = "0.1.0",
  running = false,
  away = false,
  full = false,
}: InstallerOptions) {
  const system = { filesystem: "NTFS", removable: "fixed", system: true } as const;
  const standard = place("C:\\", "Windows", 953, 412, system);
  standard.root = STANDARD_ROOT;
  const drives = [
    place("C:\\", "Windows", 953, 412, system),
    place("E:\\", "AIDEX", 256, full ? 0.2 : 171),
    place("F:\\", "Portable SSD", 512, 498, { removable: "usb_fixed" }),
    place("G:\\", "Old stick", 8, 0.3),
    place("H:\\", "Travel", 64, 0.5),
  ];
  installed(drives[1], SIGNED_PACKAGE, version).running = running;
  Object.assign(installed(drives[4], SIGNED_PACKAGE, version), { unfinished: true });
  drives[4].leftoverBytes = 0.4 * GB;
  const found = scenario === "empty" ? [] : drives;
  let looks = 0;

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
    if (place.unplugged) {
      place.unplugged = false;
      reject(jobError("drive_removed", { detail: `drive root not found: ${place.root}` }));
    }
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
    volumes: () => {
      if (scenario === "errors") osFailure();
      looks += 1;
      return found.map((drive) => drive.volume).filter(({ root }) => !(away && looks === 2 && root === "F:\\"));
    },
  };
}

export type Targets = ReturnType<typeof createTargets>;
