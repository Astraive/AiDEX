import path from "node:path";
import {
  bundleMock,
  type DesktopHost,
  type DesktopOptions,
  type MockWindow,
} from "@aidex/client/testing";
import { expect, test as base, type Page } from "@playwright/test";
import { resolveRoute } from "../src/lib/places";
import type { Route } from "../src/lib/routes";

/** The page's window, for scripting the host with `page.evaluate`. */
export type HostWindow = Window & MockWindow<DesktopOptions, DesktopHost>;

type Fixtures = {
  /** Errors the page reported. A test fails when any is left at its end. */
  problems: string[];
  /** Load the app on a mock host. */
  open: (options?: DesktopOptions) => Promise<void>;
};

export const test = base.extend<Fixtures, { mockHost: string }>({
  mockHost: [async ({}, use) => use(bundleMock("desktop")), { scope: "worker" }],

  problems: [
    async ({ page, baseURL }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(`page error: ${error.message}`));
      page.on("console", (message) => {
        if (message.type() === "error") problems.push(`console error: ${message.text()}`);
      });
      // The app talks to the outside only through the host, so a request to anywhere else is a bug.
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

/** The window sizes the design is checked at. */
export const sizes = [
  { width: 1440, height: 900 },
  { width: 1024, height: 700 },
] as const;

/** Where screenshots go: below `dist/`, which Git ignores. */
export const shotsDir = (width: number, height: number, theme: string): string =>
  path.resolve(__dirname, "../../../dist/e2e/desktop", `${width}x${height}-${theme}`);

/** The one sidebar: the main navigation, or that of the settings in its place. */
export const mainNavigation = (page: Page) =>
  page.getByRole("navigation", { name: /^(Main navigation|Settings)$/ });

/** The panel beside the thread. */
export const sidePanel = (page: Page) => page.getByRole("complementary", { name: "Panel" });

/** Waits until the host has answered everything the page asked for, and nothing more is asked. */
export async function settled(page: Page): Promise<void> {
  await page.waitForFunction(async () => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    if (!host || host.pending() > 0) return false;
    const asked = host.calls.length;
    await new Promise((resolve) => setTimeout(resolve, 150));
    return host.pending() === 0 && host.calls.length === asked;
  });
}

/** Goes through the launch screens to the workspace, whatever they ask for on this drive. */
export async function enterWorkspace(page: Page): Promise<void> {
  const next = page.getByRole("button", { name: /continue/i }).and(page.locator(":enabled"));
  await expect(async () => {
    if (await mainNavigation(page).isVisible()) return;
    await next.first().click({ timeout: 500 });
    await expect(mainNavigation(page)).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 20_000 });
}

type Navigation = { route: Route; navigate: (route: Route) => void };

/**
 * Opens `route` the way a link inside the app does. Routes have no URL, and what leads to one
 * changes with the design, so this calls the `navigate` of `NavigationProvider` itself
 * (src/app/providers/navigation.tsx), found through React's own tree. An old name opens what took
 * its place (src/lib/places.ts).
 */
export async function openRoute(page: Page, route: Route): Promise<void> {
  const shown = (target?: Route) => page.evaluate(async (target) => {
    type Fiber = { memoizedProps?: { value?: unknown }; return: Fiber | null };
    const find = (): Navigation | null => {
      const main = document.querySelector("main");
      const key = main && Object.keys(main).find((name) => name.startsWith("__reactFiber$"));
      let fiber = key ? (main as unknown as Record<string, Fiber>)[key] : null;
      while (fiber) {
        const value = fiber.memoizedProps?.value as Partial<Navigation> | null | undefined;
        if (value && typeof value.navigate === "function" && value.route)
          return value as Navigation;
        fiber = fiber.return;
      }
      return null;
    };
    if (target) find()?.navigate(target);
    await new Promise((resolve) => setTimeout(resolve, 50));
    return find()?.route ?? null;
  }, target);
  await shown(route);
  await expect.poll(() => shown(), { message: "the route the app shows" }).toEqual(resolveRoute(route).route);
}
