// What the installer can prepare: this computer's per-user location, and its removable drives.
import type { DriveHealth, VolumeInfo } from "../../dto/drive";
import type { DriveInspection, InitReport } from "../../dto/installer";
import { reject } from "../handlers";
import type { InstallerScenario } from "./options";

const GB = 1024 ** 3;
const SCHEMA = 2;

/** The directories a manifest declares (crates/drive/src/layout.rs). */
const directories = [
  "runtime",
  "models",
  "private/vault",
  "private/identity",
  "private/sessions",
  "private/config",
  "agents",
  "skills",
  "mcp",
  "plugins",
  "policies",
  "workspaces",
  "cache",
  "tmp",
  "logs",
  "app",
  "manifests",
  "private/memory",
  "private/index",
];

export const volume = (
  root: string,
  label: string,
  totalGb: number,
  freeGb: number,
  extra: Partial<VolumeInfo> = {},
): VolumeInfo => ({
  root,
  label,
  filesystem: "exFAT",
  total_bytes: totalGb * GB,
  free_bytes: freeGb * GB,
  removable: "removable",
  system: false,
  has_aidex_manifest: false,
  schema_version: null,
  ...extra,
});

/** Refuses the way the setup commands do when the operating system does not answer. */
export const osFailure = (): never =>
  reject({ code: "internal", kind: "io", message: "Access is denied. (os error 5)" });

/**
 * One place AiDEX can be installed: inspecting reads `location()`, and preparing it writes the
 * manifest that the next inspection finds.
 */
export function target(
  scenario: InstallerScenario,
  root: string,
  location: () => VolumeInfo,
  refusal: (volume: VolumeInfo) => string | null,
) {
  let prepared = location().has_aidex_manifest;
  const health = (): DriveHealth => ({
    writable: true,
    free_bytes: location().free_bytes,
    schema_version: SCHEMA,
    current_schema_version: SCHEMA,
    migration_required: false,
    migration_advice: null,
  });
  const inspect = (): DriveInspection => {
    if (scenario === "errors") osFailure();
    const reason = refusal(location());
    return {
      root,
      volume: {
        ...location(),
        has_aidex_manifest: prepared,
        schema_version: prepared ? SCHEMA : null,
      },
      eligible: reason === null,
      ineligible_reason: reason,
      health: prepared ? health() : null,
      health_error: null,
    };
  };
  const prepare = (): InitReport => {
    const { ineligible_reason } = inspect();
    if (ineligible_reason)
      reject({ code: "invalid_argument", kind: "not_eligible", message: ineligible_reason });
    if (scenario === "read-only")
      reject({
        code: "permission_denied",
        kind: "read_only",
        message: `drive is not writable: ${root}`,
      });
    const previous_schema_version = prepared ? SCHEMA : null;
    prepared = true;
    return { root, previous_schema_version, health: health(), directories };
  };
  return { inspect, prepare };
}
