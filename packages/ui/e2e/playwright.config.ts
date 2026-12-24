import { defineConfig, devices } from "@playwright/test";

/** Run with `bun run --cwd packages/ui test:e2e`, which builds the gallery first. */
export default defineConfig({
  testDir: __dirname,
  outputDir: "../dist/e2e/results",
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  reporter: "list",
  use: { ...devices["Desktop Chrome"], reducedMotion: "reduce", trace: "off", viewport: { width: 1280, height: 1540 } },
});
