/**
 * What the mock desktop host pretends to be:
 *
 * - `live`: an unlocked drive with projects, conversations, providers and tools
 * - `empty`: an unlocked drive with nothing on it yet
 * - `locked`: the `live` drive with its vault locked
 * - `setup`: a new drive without a vault
 * - `no-drive`: no AiDEX drive is selected
 * - `stopped`: the drive is there but its daemon is not running and will not start
 * - `errors`: the drive answers, but reading records fails
 * - `slow`: no command ever answers
 */
export const desktopScenarios = [
  "live",
  "empty",
  "locked",
  "setup",
  "no-drive",
  "stopped",
  "errors",
  "slow",
] as const;

export type DesktopScenario = (typeof desktopScenarios)[number];

export type DesktopOptions = {
  /** Default `live`. */
  scenario?: DesktopScenario;
  /** The saved theme (default `dark`). */
  theme?: "dark" | "light";
};
