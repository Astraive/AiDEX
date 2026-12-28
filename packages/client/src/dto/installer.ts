// Mirrors the reports of AiDEX Setup (apps/installer/src-tauri/src/{target,package,install}.rs) and the
// install jobs it runs (crates/updater/src/jobs.rs). Hand-written until schema generation exists.
import type { BridgeErrorPayload } from "../errors";
import type { DriveHealth, VolumeInfo } from "./drive";

/** Where AiDEX is installed: the root of a removable drive, or a folder of the current user. */
export type InstallTarget = { mode: "portable"; root: string } | { mode: "standard" };

/** What is installed at a target for this kind of computer. */
export type Installation = {
  /** The version that starts, if there is one. */
  version: string | null;
  /** The version before it, which stays as the way back. */
  previous: string | null;
  /** The active version has the desktop app. */
  desktop: boolean;
  /** The file that starts it. */
  launcher: string | null;
  /** An install or update was interrupted. The next install puts it in order. */
  unfinished: boolean;
  /** AiDEX is running from this target. */
  running: boolean;
};

/** `inspect_target`: whether AiDEX can be installed there, and what is there already. */
export type TargetInspection = {
  root: string;
  volume: VolumeInfo;
  eligible: boolean;
  /** Why AiDEX cannot be installed there, when `eligible` is false. */
  ineligible_reason: string | null;
  /** The target's manifest, if it has a usable one. */
  health: DriveHealth | null;
  /** Why the manifest that is there cannot be used. */
  health_error: SetupErrorPayload | null;
  installation: Installation | null;
};

/** What the signed `bundle.json` of a package says. */
export type PackageDetails = {
  version: string;
  created_at: string;
  signer: string;
  signer_key_id: string;
  /** The size of all its files. */
  installed_bytes: number;
  /** The free space an install needs. */
  required_bytes: number;
  /** It has the desktop app, not only the command line. */
  desktop: boolean;
};

/** `find_package` / `choose_package`: a package that can be installed has `details`, any other an `error`. */
export type PackageReport = {
  path: string;
  name: string;
  details: PackageDetails | null;
  error: SetupErrorPayload | null;
};

/** What a setup command rejects with. `kind` is an `InstallJobErrorCode` where one fits. */
export type SetupErrorPayload = BridgeErrorPayload & {
  data: {
    /** What exactly went wrong, for a report. */
    detail: string | null;
    required_bytes: number | null;
    available_bytes: number | null;
  };
};

export type InstallAction = "install" | "upgrade" | "repair" | "downgrade_to_previous" | "up_to_date";

/** `check_install`: what installing a package at a target would do, and what is in the way. */
export type InstallPlan = {
  target: TargetInspection;
  package: PackageDetails | null;
  /** `up_to_date` stands for the same version: it is checked, and repaired if it is damaged. */
  action: InstallAction | null;
  /** The package is another build of the version that is there: it replaces only a damaged one. */
  other_build: boolean;
  /** With the room that an interrupted install takes, which the next one gets back. */
  free_bytes: number | null;
  /** Nothing is installed while there is one. */
  problems: { check: "target" | "package" | "version" | "space"; error: SetupErrorPayload }[];
};

/** Why an install job failed. Mirrors `JobErrorCode` in crates/updater/src/jobs.rs. */
export type InstallJobErrorCode =
  | "low_space"
  | "read_only"
  | "drive_removed"
  | "busy"
  | "not_signed"
  | "untrusted_key"
  | "damaged"
  | "incompatible"
  | "not_newer"
  | "no_package"
  | "self_test_failed"
  | "occupied"
  | "failed";

/** An install in the background. Mirrors `InstallJob` in crates/updater/src/jobs.rs. */
export type InstallJob = {
  id: string;
  drive_root: string;
  started_at: string;
  state: "running" | "completed" | "failed" | "cancelled" | "interrupted";
  phase: "check" | "copy" | "verify" | "test" | "activate";
  /** Bytes read and written so far, over all phases; never goes back. */
  bytes_done: number;
  /** All bytes the job will read and write; 0 while that is not known. */
  bytes_total: number;
  /** The version that is installed was found damaged, and the job has not replaced it. */
  damaged: boolean;
  report: {
    action: InstallAction;
    version: string;
    dir: string;
    /** The version that stays on the drive for a rollback. */
    previous: string | null;
    warnings: string[];
  } | null;
  error: {
    code: InstallJobErrorCode;
    reason: string;
    /** A sentence for the person who started the job. */
    message: string;
    detail: string | null;
    required_bytes: number | null;
    available_bytes: number | null;
  } | null;
};
