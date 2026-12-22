import type { InstallerCommands } from "../../methods/installer";
import type { Handlers } from "../handlers";
import type { InstallerScenario } from "./options";
import { target, volume } from "./targets";

const ROOT = "C:\\Users\\you\\AppData\\Local\\AiDEX";
const disk = volume("C:\\", "Windows", 953, 412, {
  filesystem: "NTFS",
  removable: "fixed",
  system: true,
});

type NormalCommands = Pick<InstallerCommands, "inspect_normal_target" | "init_normal_target">;

/** The standard install: a folder of the current user, on whatever disk holds it. */
export function normalTargetCommands(scenario: InstallerScenario): Handlers<NormalCommands> {
  const normal = target(scenario, ROOT, () => disk, () => null);
  return {
    inspect_normal_target: normal.inspect,
    init_normal_target: normal.prepare,
  };
}
