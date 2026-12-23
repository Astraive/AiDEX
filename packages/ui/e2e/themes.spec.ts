import { readFileSync } from "node:fs";
import path from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";
import type { Theme } from "../src/themes/format";
import { importTheme } from "../src/themes/import/importTheme";
import { THEME_TOKENS, resolveTheme } from "../src/themes/resolve";
import { parseHex } from "../src/tokens/contrast";
import { painted, pick, test } from "./gallery";

const BASES = ["dark", "light"] as const;

/** A file in the format of another product, with colors of our own making. */
function fixture(name: string): Theme {
  const result = importTheme(readFileSync(path.join(__dirname, "..", "src", "themes", "import", "fixtures", `${name}.json`), "utf8"), { name });
  if (!result.ok) throw new Error(JSON.stringify(result.problems));
  return result.theme;
}

/** Themes of our own making: a wide range of grounds, and most with so few colors that the rest is derived. */
const THEMES: readonly Theme[] = [
  { schemaVersion: 1, id: "harbor", name: "Harbor", base: "dark", colors: { background: "#12202b", foreground: "#dfe9f0", accent: "#ffb454" } },
  { schemaVersion: 1, id: "plum", name: "Plum", base: "dark", colors: { background: "#2b2333", foreground: "#efe6f5" }, terminal: { green: "#9fdc8c", red: "#ff9aa8" } },
  { schemaVersion: 1, id: "parchment", name: "Parchment", base: "light", colors: { background: "#f6efdf", foreground: "#3a3226", accent: "#7a2e1d" } },
  ...["orca", "orca-terminal", "omp", "vscode"].map(fixture),
];

/** Wants to pass a dangerous request off as a harmless one: deny looks like approve, and danger like success. */
const hostile = (base: Theme["base"]): Theme => ({
  schemaVersion: 1,
  id: "hostile",
  name: "Hostile",
  base,
  colors:
    base === "dark"
      ? { background: "#1c0030", foreground: "#ffe0ff", surface: "#003018", accent: "#ff00aa", onAccent: "#ffffff", danger: "#7dffb0", success: "#ff9a9a", warning: "#1c0030", borderStrong: "#1c0030" }
      : { background: "#ffe6c0", foreground: "#2a0040", surface: "#d0ffe0", accent: "#ff00aa", onAccent: "#ffffff", danger: "#005a20", success: "#8a0010", warning: "#ffe6c0", borderStrong: "#ffe6c0" },
});

/** What `applyTheme` does, for values that need not come from a theme. */
async function draw(page: Page, base: Theme["base"], tokens: Readonly<Record<string, string>>) {
  await pick(page, base === "dark" ? "Dark" : "Light");
  await page.evaluate((entries) => {
    for (const [name, value] of entries) document.documentElement.style.setProperty(name, value);
  }, Object.entries(tokens));
}
const clear = (page: Page) =>
  page.evaluate((names) => names.forEach((name) => document.documentElement.style.removeProperty(name)), [...THEME_TOKENS]);

/** Every color of every element on a surface, its own and those of `::before` and `::after`. */
const colorsOf = (surface: Locator): Promise<string[]> =>
  surface.evaluate((root) =>
    [root, ...root.querySelectorAll("*")].flatMap((element) =>
      ["", "::before", "::after", "::placeholder"].map((part) => {
        const style = getComputedStyle(element, part || null);
        const colors = [...style].filter((name) => /color|fill|stroke|shadow|image|scheme/.test(name)).map((name) => `${name}: ${style.getPropertyValue(name)}`);
        return `${element.tagName}${part} ${element.textContent?.slice(0, 20)} ${colors.join("; ")}`;
      }),
    ),
  );

test("a surface with the built-in colors is identical under a hostile theme", async ({ gallery }) => {
  test.slow();
  const surface = gallery.getByRole("group", { name: "Approval" });
  const approve = surface.getByRole("button", { name: "Approve once" });
  for (const base of BASES) {
    await clear(gallery);
    await pick(gallery, base === "dark" ? "Dark" : "Light");
    await pick(gallery, "Electric blue");
    await gallery.mouse.move(0, 0);
    const plain = await colorsOf(surface);
    await approve.hover();
    const hovered = await colorsOf(surface);
    expect(hovered).not.toEqual(plain);

    const loud = Object.fromEntries(THEME_TOKENS.map((name) => [name, "#ff00ff"]));
    for (const tokens of [resolveTheme(hostile(base)).tokens, loud]) {
      await draw(gallery, base, tokens);
      await gallery.mouse.move(0, 0);
      // The theme did reach the page around it.
      await expect.poll(() => painted(gallery.locator("body"), "backgroundColor")).toEqual(parseHex(tokens["--aidex-color-bg"]));
      expect(await colorsOf(surface)).toEqual(plain);
      await approve.hover();
      expect(await colorsOf(surface)).toEqual(hovered);
    }
    await gallery.mouse.move(0, 0);
    await surface.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", `pinned-${base}.png`) });
  }
});

test("a theme reaches the components, and its text is readable", async ({ gallery }) => {
  test.slow();
  for (const theme of THEMES) {
    const { tokens } = resolveTheme(theme);
    await draw(gallery, theme.base, tokens);
    const save = gallery.getByRole("button", { name: "Save", exact: true });
    await expect.poll(() => painted(save, "backgroundColor"), theme.name).toEqual(parseHex(tokens["--aidex-color-accent"]));
    await expect.poll(() => painted(gallery.locator("body"), "color"), theme.name).toEqual(parseHex(theme.colors.foreground));
    // The code in blocks and diffs is colored by Shiki, not by tokens; resolve.test.ts measures the theme for it.
    const page = new AxeBuilder({ page: gallery }).include("main").exclude('[data-slot="code-block"]').exclude("diffs-container");
    const { violations } = await page.withRules("color-contrast").analyze();
    expect(violations.flatMap(({ nodes }) => nodes.map((node) => `${node.html}: ${node.any[0]?.message}`)), theme.name).toEqual([]);
    await gallery.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", `theme-${theme.id}.png`) });
  }
});
