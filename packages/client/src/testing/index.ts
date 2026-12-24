// The entry browser tests import. It runs in Node: the mock hosts themselves are bundled for the
// page, and no app may import anything below this folder.
export { bundleMock } from "./bundle";
export type { EventSink } from "./events";
export type { DesktopHost } from "./desktop/host";
export { fileEdit, fileWrite, folderDelete } from "./desktop/largeRequests";
export { approval, approvalContent } from "./desktop/nativeView";
export { desktopScenarios, type DesktopOptions, type DesktopScenario } from "./desktop/options";
export type { InstallerHost } from "./installer/host";
export {
  installerScenarios,
  type InstallerOptions,
  type InstallerScenario,
} from "./installer/options";
export { MOCK_MARKER, type MockWindow } from "./options";
export { appUrl, e2ePort, exportDir, type App } from "./serving";
