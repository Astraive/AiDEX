import path from "node:path";

/** The apps with a static export and a mock host. */
export const apps = ["desktop", "installer"] as const;
export type App = (typeof apps)[number];

/** `AIDEX_E2E_PORT`, or the first port after the two dev servers. */
export const e2ePort = (): number => Number(process.env.AIDEX_E2E_PORT || 3313);

/** Both exports share one port and are told apart by host name, which browsers send to loopback. */
export const appUrl = (app: App): string => `http://${app}.localhost:${e2ePort()}/`;

/** Where `next build` writes the static export of `app`. */
export const exportDir = (app: App): string =>
  path.resolve(__dirname, "../../../../apps", app, "out");
