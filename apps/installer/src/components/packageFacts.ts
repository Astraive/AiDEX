import type { PackageDetails } from "@aidex/client/dto/installer";
import { formatBytes } from "@aidex/client/format";

/** What a signed package says about itself, as rows below its version. */
export const packageFacts = (details: PackageDetails) => [
  { label: "Signed by", value: details.signer },
  { label: "Includes", value: details.desktop ? "Desktop app and command line" : "Command line only" },
  { label: "Size", value: formatBytes(details.installed_bytes) },
];
