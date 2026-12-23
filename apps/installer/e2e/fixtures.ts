import {
  bundleMock,
  type InstallerHost,
  type InstallerOptions,
  type MockWindow,
} from "@aidex/client/testing";
import { expect, test as base, type Page } from "@playwright/test";

type HostWindow = Window & MockWindow<InstallerOptions, InstallerHost>;

type Fixtures = {
  /** Errors the page reported. A test fails when any is left at its end. */
  problems: string[];
  /** Load AiDEX Setup on a mock host. */
  open: (options?: InstallerOptions) => Promise<void>;
};

export const test = base.extend<Fixtures, { mockHost: string }>({
  mockHost: [async ({}, use) => use(bundleMock("installer")), { scope: "worker" }],

  problems: [
    async ({ page, baseURL }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(`page error: ${error.message}`));
      page.on("console", (message) => {
        if (message.type() === "error") problems.push(`console error: ${message.text()}`);
      });
      // Setup talks to the outside only through the host, so a request to anywhere else is a bug.
      await page.route(
        (url) => url.origin !== new URL(baseURL ?? "").origin,
        (route) => {
          problems.push(`request to ${route.request().url()}`);
          return route.abort();
        },
      );
      await use(problems);
      expect(problems, "errors the page reported").toEqual([]);
    },
    { auto: true },
  ],

  open: async ({ page, mockHost }, use) => {
    await use(async (options = {}) => {
      await page.addInitScript((value) => {
        (window as HostWindow).__AIDEX_MOCK__ = value;
      }, options);
      await page.addInitScript({ content: mockHost });
      await page.goto("/");
    });
  },
});

export { expect };

/** The commands Setup has sent to the host so far. */
export const commands = (page: Page): Promise<readonly string[]> =>
  page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__?.calls ?? []);

/** The numbered steps, whose entry for the step on screen is marked as current. */
export const currentStep = (page: Page) =>
  page.getByRole("navigation").locator('[aria-current="step"]');
