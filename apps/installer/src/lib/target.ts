import type { InstallTarget, TargetInspection } from "@aidex/client/dto/installer";

export type InstallMode = InstallTarget["mode"];

/** What Setup offers first: AiDEX is made to travel on a USB drive. */
export const DEFAULT_INSTALL_MODE: InstallMode = "portable";

/** A target in a sentence: "on" a drive, or "in" a folder. */
export const placeName = (mode: InstallMode, { root }: TargetInspection): string =>
  `${mode === "portable" ? "on" : "in"} ${root}`;

/** What is at a target now, in one sentence. */
export function targetState(mode: InstallMode, target: TargetInspection): string {
  const version = target.installation?.version;
  return version
    ? `AiDEX ${version} is installed ${placeName(mode, target)}.`
    : `AiDEX is not installed ${placeName(mode, target)} yet.`;
}
