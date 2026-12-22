import { defineConfig, devices } from "@playwright/test";
import { appUrl, e2ePort, type App } from "./packages/client/src/testing";

// Browser tests run each app's static export against a mock host (packages/client/README.md).
// `bun run test:e2e` builds the exports first; add `--no-deps` to reuse the last ones.
const app = (name: App) => [
  { name: `${name}-build`, testDir: `apps/${name}/e2e`, testMatch: "build.setup.ts" },
  {
    name,
    testDir: `apps/${name}/e2e`,
    dependencies: [`${name}-build`],
    use: { ...devices["Desktop Chrome"], baseURL: appUrl(name) },
  },
];

export default defineConfig({
  // `dist/` is ignored by Git; screenshots go to `dist/e2e/<app>`.
  outputDir: "dist/e2e/results",
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  reporter: "list",
  use: { trace: "off" },
  webServer: {
    command: "bun packages/client/src/testing/serve.ts",
    port: e2ePort(),
    reuseExistingServer: false,
  },
  projects: [...app("desktop"), ...app("installer")],
});
