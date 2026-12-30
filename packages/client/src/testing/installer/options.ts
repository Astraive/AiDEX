import type { InstallJobErrorCode } from "../../dto/installer";

/**
 * The computer the mock installer host pretends to run on:
 *
 * - `live`: a system disk and removable drives: `E:` has AiDEX, `F:` has nothing, `G:` is too full, and
 *   on `H:` an install was interrupted, whose copy takes the room that the next one needs
 * - `empty`: nothing but the user's own folder
 * - `errors`: neither the drives nor the user's folder can be read
 * - `read-only`: like `live`, but nothing can be written
 */
export const installerScenarios = ["live", "empty", "errors", "read-only"] as const;

export type InstallerScenario = (typeof installerScenarios)[number];

export type InstallerOptions = {
  /** Default `live`. */
  scenario?: InstallerScenario;
  /** The package next to Setup. Default `signed`; the file dialog always gives the signed one. */
  package?: "signed" | "rebuilt" | "unsigned" | "foreign" | "none";
  /** The version on `E:` and `H:`, from the signed package; that one has 0.2.0. Default 0.1.0. */
  installed?: string;
  /** Whether AiDEX is open on `E:`. Default `false`. */
  running?: boolean;
  /** Whether `F:` is away the second time Setup looks for drives. Default `false`. */
  away?: boolean;
  /** Whether `E:` has no room for another copy. Default `false`. */
  full?: boolean;
  /**
   * How an install goes: `completes` (the default), `waits` in the middle until it is cancelled,
   * `activates` for good, or an error in the middle. After `drive_removed` the place cannot be
   * inspected once; then the drive is back.
   */
  job?: "completes" | "waits" | "activates" | InstallJobErrorCode;
  /** Whether AiDEX starts afterwards. Default `true`. */
  launches?: boolean;
};
