import type { ServiceErrorCode } from "../../errors";
import type { InstallJobErrorCode, SetupErrorPayload } from "../../dto/installer";

/** The service category and the sentence of each install error, as in the installer's `error.rs`. */
export const jobErrors: Record<InstallJobErrorCode, readonly [ServiceErrorCode, string]> = {
  low_space: ["unavailable", "The drive does not have enough free space."],
  read_only: ["permission_denied", "AiDEX cannot write to this drive."],
  drive_removed: ["unavailable", "The drive was removed. Connect it and try again."],
  busy: ["conflict", "Another install or update is running on this drive."],
  not_signed: ["conflict", "This package is not signed, so AiDEX does not install it."],
  untrusted_key: ["conflict", "This version of AiDEX does not trust the signer of the package."],
  damaged: ["conflict", "The package is damaged. Download it again."],
  incompatible: ["incompatible_version", "This package does not fit this computer or this drive."],
  not_newer: ["incompatible_version", "The drive already has this version or a newer one."],
  no_package: ["not_found", "There is no AiDEX package to install."],
  self_test_failed: ["conflict", "The new version does not run on this computer."],
  occupied: [
    "conflict",
    "A file on the drive has the name of the AiDEX launcher. Move it and try again.",
  ],
  failed: ["internal", "The installation failed."],
};

/** What a setup command rejects with. */
export const setupError = (
  code: ServiceErrorCode,
  kind: string,
  message: string,
  data: Partial<SetupErrorPayload["data"]> = {},
): SetupErrorPayload => ({
  code,
  kind,
  message,
  data: { detail: null, required_bytes: null, available_bytes: null, ...data },
});

export const jobError = (
  kind: InstallJobErrorCode,
  data?: Partial<SetupErrorPayload["data"]>,
  message = jobErrors[kind][1],
) => setupError(jobErrors[kind][0], kind, message, data);
