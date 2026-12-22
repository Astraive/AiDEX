import { install, tauriEvents } from "../browser";
import { createDesktopHost } from "./index";
import type { DesktopOptions } from "./options";

install((options: DesktopOptions) => createDesktopHost(options, tauriEvents));
