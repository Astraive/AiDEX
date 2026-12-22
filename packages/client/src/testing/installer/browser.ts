import { install } from "../browser";
import { createInstallerHost } from "./host";
import type { InstallerOptions } from "./options";

install((options: InstallerOptions) => createInstallerHost(options));
