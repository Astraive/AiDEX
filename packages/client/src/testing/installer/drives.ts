import type { VolumeInfo } from "../../dto/drive";
import type { InstallerCommands } from "../../methods/installer";
import { reject, type Handlers } from "../handlers";
import type { InstallerScenario } from "./options";
import { osFailure, target, volume } from "./targets";

const volumes: VolumeInfo[] = [
  volume("C:\\", "Windows", 953, 412, { filesystem: "NTFS", removable: "fixed", system: true }),
  volume("E:\\", "AIDEX", 256, 171, { has_aidex_manifest: true, schema_version: 2 }),
  volume("F:\\", "Portable SSD", 512, 498, { removable: "usb_fixed" }),
  volume("G:\\", "Old stick", 8, 7.2),
];

const refusal = ({ system, removable }: VolumeInfo): string | null =>
  system
    ? "This is the system drive that holds the operating system."
    : removable === "fixed"
      ? "This is an internal disk or the disk this computer runs from. AiDEX installs only on other removable or USB drives."
      : null;

type DriveCommands = Pick<InstallerCommands, "list_drives" | "inspect_drive" | "init_drive">;

export function drivesCommands(scenario: InstallerScenario): Handlers<DriveCommands> {
  const found = scenario === "empty" ? [] : volumes;
  const targets = new Map(
    found.map((drive) => [drive.root, target(scenario, drive.root, () => drive, refusal)]),
  );
  const at = (root: string) =>
    targets.get(root) ??
    reject({ code: "not_found", kind: "missing_root", message: `drive root not found: ${root}` });

  return {
    list_drives: () =>
      scenario === "errors" ? osFailure() : [...targets.values()].map((drive) => drive.inspect().volume),
    inspect_drive: ({ root }) => at(root).inspect(),
    init_drive: ({ root }) => at(root).prepare(),
  };
}
