// The packages of the mock computer, and what installing one would do.
import type {
  InstallAction,
  InstallPlan,
  InstallTarget,
  PackageDetails,
  PackageReport,
  SetupErrorPayload,
} from "../../dto/installer";
import { reject } from "../handlers";
import { jobError, setupError } from "./errors";
import type { InstallerOptions } from "./options";
import { SIGNED_PACKAGE, type Targets } from "./targets";

const MB = 1024 ** 2;

const details: PackageDetails = {
  version: "0.2.0",
  created_at: "2026-12-01T09:30:00.000Z",
  signer: "aidex-release",
  signer_key_id: "ed25519:5f1c9a7e3b2d4c60",
  installed_bytes: 612 * MB,
  required_bytes: 676 * MB,
  desktop: true,
};

const report = (name: string, error: SetupErrorPayload | null = null): PackageReport => ({
  path: `C:\\Users\\you\\Downloads\\${name}`,
  name,
  details: error ? null : details,
  error,
});

const signed = report(SIGNED_PACKAGE);
const packages = {
  signed,
  rebuilt: report("aidex-portable-0.2.0-rebuilt.zip"),
  unsigned: report("aidex-portable-0.2.0-unsigned.zip", jobError("not_signed")),
  foreign: report(
    "aidex-portable-0.2.0-linux-x64.tar.gz",
    jobError(
      "incompatible",
      undefined,
      "This package is for Linux (x64), but this computer needs one for Windows (x64).",
    ),
  ),
  none: null,
} satisfies Record<NonNullable<InstallerOptions["package"]>, PackageReport | null>;

const number = (version: string) => version.split(".").map(Number);

function action(current: string | null): InstallAction | SetupErrorPayload {
  if (current === null) return "install";
  if (current === details.version) return "up_to_date";
  const [now, next] = [number(current), number(details.version)];
  const step = next.findIndex((part, index) => part !== now[index]);
  return next[step] > now[step]
    ? "upgrade"
    : jobError(
        "not_newer",
        undefined,
        `AiDEX ${current} is already there, which is newer than ${details.version}.`,
      );
}

export function createPackages({ scenario, package: beside = "signed" }: InstallerOptions, targets: Targets) {
  const check = (target: InstallTarget, path: string): InstallPlan => {
    const inspection = targets.inspect(target);
    const found = Object.values(packages).find((candidate) => candidate?.path === path);
    const problems: InstallPlan["problems"] = [];
    if (inspection.ineligible_reason)
      problems.push({
        check: "target",
        error: setupError("invalid_argument", "not_eligible", inspection.ineligible_reason),
      });
    else if (scenario === "read-only") problems.push({ check: "target", error: jobError("read_only") });
    if (!found) problems.push({ check: "package", error: jobError("no_package") });
    else if (found.error) problems.push({ check: "package", error: found.error });
    const { build, leftoverBytes } = targets.find(target);
    const free = inspection.volume.free_bytes === null ? null : inspection.volume.free_bytes + leftoverBytes;
    const next = found?.details ? action(inspection.installation?.version ?? null) : null;
    if (next !== null && typeof next !== "string") problems.push({ check: "version", error: next });
    // The version that is there already is only read, unless it is damaged.
    if (found?.details && next !== "up_to_date" && free !== null && free < details.required_bytes)
      problems.push({
        check: "space",
        error: jobError("low_space", {
          required_bytes: details.required_bytes,
          available_bytes: free,
        }),
      });
    return {
      target: inspection,
      package: found?.details ?? null,
      action: typeof next === "string" ? next : null,
      other_build: next === "up_to_date" && found?.name !== build,
      free_bytes: free,
      problems,
    };
  };

  return {
    find: () => packages[beside],
    choose: () => signed,
    check,
    /** The plan of an install that can start; anything in its way rejects. */
    require(target: InstallTarget, path: string) {
      const plan = check(target, path);
      if (plan.problems.length) reject(plan.problems[0].error);
      return { ...plan, action: plan.action ?? "install", build: path.split("\\").pop() ?? path, details };
    },
  };
}

export type Packages = ReturnType<typeof createPackages>;
