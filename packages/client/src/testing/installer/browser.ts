import { install } from "../browser";
import { createInstallerHost } from "./index";
import type { InstallerOptions } from "./options";

install((options: InstallerOptions) => createInstallerHost(options));
