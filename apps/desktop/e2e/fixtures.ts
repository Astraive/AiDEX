import path from "node:path";
import {
  bundleMock,
  type DesktopHost,
  type DesktopOptions,
  type MockWindow,
} from "@aidex/client/testing";
import { expect, test as base, type Page, type Request } from "@playwright/test";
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

/** The files a page still loads, and how many it asked for so far. */
type Loads = { open: Set<Request>; asked: number };
const loads = new WeakMap<Page, Loads>();

function watchLoads(page: Page): void {
  const watched: Loads = { open: new Set(), asked: 0 };
  loads.set(page, watched);
  page.on("request", (request) => {
    watched.asked += 1;
    watched.open.add(request);
  });
  page.on("requestfinished", (request) => void watched.open.delete(request));
  page.on("requestfailed", (request) => void watched.open.delete(request));
}

export const test = base.extend<Fixtures, { mockHost: string }>({
  mockHost: [async ({}, use) => use(bundleMock("desktop")), { scope: "worker" }],

  problems: [
    async ({ page, baseURL }, use) => {
      const problems: string[] = [];
      watchLoads(page);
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

/**
 * Waits until the page has everything it asked for, shows it, and asks for nothing more: the host's
 * answers, and the parts of the app that load when they are first shown, such as a diff.
 */
export async function settled(page: Page): Promise<void> {
  const files = loads.get(page);
  if (!files) throw new Error("this page was not opened by the `page` fixture");
  let asked: number;
  do asked = files.asked;
  while (!(await staysTheSame(page)) || files.open.size > 0 || files.asked !== asked);
}

/** Whether the page has all it asked the host for, and nothing changes on it for a moment. */
const staysTheSame = (page: Page): Promise<boolean> =>
  page.evaluate(async () => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    const calls = host?.calls.length;
    let hasChanged = false;
    const observer = new MutationObserver(() => {
      hasChanged = true;
    });
    observer.observe(document, { childList: true, characterData: true, subtree: true });
    await new Promise((resolve) => setTimeout(resolve, 150));
    // Not longer than this: a page that shows a run reads it again every 250 ms.
    const isQuiet = host?.calls.length === calls;
    // Its turn comes after the work that waits, which a slow machine has not done by now. The frame is
    // for a page that stands still: the browser finds no idle time while it draws nothing.
    await new Promise((resolve) => {
      requestAnimationFrame(() => {});
      requestIdleCallback(resolve, { timeout: 2000 });
    });
    observer.disconnect();

    const isLoading =
      document.body.innerText.includes("Loading diff…") ||
      // A diff is empty until its code is colored, which is the last thing that happens to it.
      [...document.querySelectorAll("diffs-container")].some(
        ({ shadowRoot }) => !shadowRoot?.querySelector("[data-line]"),
      );
    return host?.pending() === 0 && isQuiet && !hasChanged && !isLoading;
  });

/** Goes through the launch screens and the first-run guide to the workspace, whatever they ask for. */
export async function enterWorkspace(page: Page): Promise<void> {
  const next = page.getByRole("button", { name: /continue|skip setup/i }).and(page.locator(":enabled"));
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
    type Fiber = {
      memoizedProps?: { value?: unknown } | null;
      return: Fiber | null;
      child: Fiber | null;
      sibling: Fiber | null;
      stateNode: { current: Fiber };
    };
    const within = (first: Fiber | null): Navigation | null => {
      for (let fiber = first; fiber; fiber = fiber.sibling) {
        const value = fiber.memoizedProps?.value as Partial<Navigation> | null | undefined;
        if (value && typeof value.navigate === "function" && value.route) return value as Navigation;
        const found = within(fiber.child);
        if (found) return found;
      }
      return null;
    };
    const find = (): Navigation | null => {
      const main = document.querySelector("main");
      const key = main && Object.keys(main).find((name) => name.startsWith("__reactFiber$"));
      let top = key ? (main as unknown as Record<string, Fiber>)[key] : undefined;
      while (top?.return) top = top.return;
      // React keeps two trees and swaps them. The way up may lead through the one that is out of date, so
      // the search starts at the root, which knows the one on screen.
      return top ? within(top.stateNode.current) : null;
    };
    if (target) find()?.navigate(target);
    await new Promise((resolve) => setTimeout(resolve, 50));
    return find()?.route ?? null;
  }, target);
  await shown(route);
  await expect.poll(() => shown(), { message: "the route the app shows" }).toEqual(resolveRoute(route).route);
}
