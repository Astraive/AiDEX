import type { InstallTarget, TargetInspection } from "@aidex/client/dto/installer";

export type InstallMode = InstallTarget["mode"];

/** What Setup offers first: AiDEX is made to travel on a USB drive. */
export const DEFAULT_INSTALL_MODE: InstallMode = "portable";

/** What is at a target now, in one sentence. */
export function targetState({ root, installation }: TargetInspection): string {
  if (installation?.version) return `AiDEX ${installation.version} is installed on ${root}.`;
  return `AiDEX is not installed on ${root} yet.`;
}
