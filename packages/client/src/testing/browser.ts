// Installs a mock host into the page the way Tauri installs itself: `@tauri-apps/api` reads the same
// globals, so the client package and every screen run unmodified.
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { EventSink } from "./events";
import type { MockWindow } from "./options";

type Host = {
  invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
};

const mockWindow = window as unknown as MockWindow<unknown, Host>;

/** The two events the desktop bridge forwards streams with. */
export const tauriEvents: EventSink = {
  notification: (event) => void emit("aidex://notification", event),
  ended: (event) => void emit("aidex://subscription-ended", event),
};

/** Starts the host `create` returns for the options the test left on `window`. */
export function install<Options>(create: (options: Options) => Host): void {
  const host = create((mockWindow.__AIDEX_MOCK__ ?? {}) as Options);
  mockWindow.__AIDEX_MOCK_HOST__ = host;
  mockIPC((command, args) => host.invoke(command, args as Record<string, unknown> | undefined), {
    shouldMockEvents: true,
  });
}
