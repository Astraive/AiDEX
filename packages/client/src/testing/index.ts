// The entry browser tests import. It runs in Node: the mock hosts themselves are bundled for the
// page, and no app may import anything below this folder.
import { execFileSync } from "node:child_process";
import path from "node:path";
import type { App } from "./serving";

export type { EventSink } from "./events";
export type { DesktopHost } from "./desktop/index";
export { desktopScenarios, type DesktopOptions, type DesktopScenario } from "./desktop/options";
export type { InstallerHost } from "./installer/index";
export {
  installerScenarios,
  type InstallerOptions,
  type InstallerScenario,
} from "./installer/options";
export { MOCK_MARKER, type MockWindow } from "./options";
export { appUrl, e2ePort, exportDir, type App } from "./serving";

/** The mock host of `app` as one script for `addInitScript`, built from its source. */
export function bundleMock(app: App): string {
  const entry = path.join(__dirname, app, "browser.ts");
  return execFileSync("bun", ["build", entry, "--target=browser", "--format=iife"], {
    encoding: "utf8",
  });
}
