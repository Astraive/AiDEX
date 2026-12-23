/**
 * What the mock installer host pretends to be:
 *
 * - `live`: a computer with a system disk, two removable drives that fit and one that is too small
 * - `empty`: nothing but the standard per-user location
 * - `errors`: neither the drives nor the per-user location can be inspected
 * - `read-only`: every target refuses to be written
 * - `slow`: targets are inspected, but preparing one never finishes
 */
export const installerScenarios = ["live", "empty", "errors", "read-only", "slow"] as const;

export type InstallerScenario = (typeof installerScenarios)[number];

/** Default `live`. */
export type InstallerOptions = { scenario?: InstallerScenario };
