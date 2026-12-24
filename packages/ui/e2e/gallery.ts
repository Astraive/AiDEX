import { readFileSync } from "node:fs";
import path from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test as base, type Locator, type Page } from "@playwright/test";
import { resolveColor, type Rgba } from "../src/tokens/contrast";
import { block, read } from "../src/tokens/stylesheets";

const OUT = path.join(__dirname, "..", "dist", "e2e", "gallery");
const ORIGIN = "http://gallery.test";
const TYPES: Record<string, string> = {
  ".css": "text/css",
  ".html": "text/html",
  ".js": "text/javascript",
  ".woff2": "font/woff2",
};

export { expect };

export type Theme = "dark" | "light";

/** Opens the gallery. The files are answered here, so no server or port is needed and nothing else loads. */
export const test = base.extend<{ gallery: Page; outside: string[]; section: string }>({
  /** The page to open, e.g. `controls`; without one it is the first page. */
  section: ["", { option: true }],
  outside: async ({}, use) => use([]),
  gallery: async ({ page, outside, section }, use) => {
    await page.route("**/*", async (route) => {
      const { origin, pathname } = new URL(route.request().url());
      const file = path.join(OUT, pathname === "/" ? "index.html" : pathname);
      if (origin !== ORIGIN || !file.startsWith(OUT)) {
        outside.push(route.request().url());
        return route.abort();
      }
      return route.fulfill({ body: readFileSync(file), contentType: TYPES[path.extname(file)] });
    });
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
    await page.goto(`${ORIGIN}/#${section}`);
    await expect(page.getByRole("radiogroup", { name: "Theme" })).toBeVisible();
    if (section === "") {
      // The diff and the code block load their highlighter on demand.
      await expect(page.locator("[data-diff-span]").first()).toBeVisible();
      await expect(page.locator('[data-slot="code-block"] span[style]').first()).toBeVisible();
    }
    await use(page);
    expect(errors).toEqual([]);
  },
});

export const pick = (page: Page, option: string) => page.getByRole("radio", { name: option, exact: true }).check({ force: true });

/** What axe finds on the page as it is now, except for problems it calls minor. */
export async function accessibilityProblems(page: Page): Promise<string[]> {
  const { violations } = await new AxeBuilder({ page }).analyze();
  return violations
    .filter(({ impact }) => impact !== "minor")
    .flatMap(({ id, impact, nodes }) => nodes.map((node) => `${impact} ${id}: ${node.html}`));
}

/**
 * The color as the browser paints it, whatever notation the computed style has. Of `boxShadow` it is the
 * color of a one pixel line drawn inside the edge, transparent when there is none.
 */
export function painted(target: Locator, property: "backgroundColor" | "color" | "borderTopColor" | "boxShadow"): Promise<Rgba> {
  return target.evaluate((element, name) => {
    const context = new OffscreenCanvas(1, 1).getContext("2d")!;
    const value = getComputedStyle(element)[name];
    context.fillStyle = name === "boxShadow" ? (/([a-z]+\([^)]*\)) 0px 0px 0px 1px inset/.exec(value)?.[1] ?? "transparent") : value;
    context.fillRect(0, 0, 1, 1);
    const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
    return [red, green, blue, alpha / 255] as const;
  }, property);
}

/** What the token tests compute for a token, to compare with `painted`. */
export function token(name: string, theme: Theme, accent?: string): Rgba {
  const src = path.join(__dirname, "..", "src");
  const values = new Map(block(read(path.join(src, "tokens", "tokens.css")), ":root").declarations);
  if (theme === "light") {
    for (const [key, value] of block(read(path.join(src, "styles.css")), 'html[data-theme="light"]').declarations) values.set(key, value);
  }
  if (accent) values.set("--aidex-color-accent", accent);
  return resolveColor(`var(--aidex-${name})`, values);
}
