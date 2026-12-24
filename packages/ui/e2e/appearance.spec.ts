import path from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";
import type { Rgba } from "../src/tokens/contrast";
import { accentPresets } from "../src/themes/accents";
import { painted, pick, test, token, type Theme } from "./gallery";

const THEMES: readonly Theme[] = ["dark", "light"];
const themeName = (theme: Theme) => (theme === "dark" ? "Dark" : "Light");

/** One control of each family in use today, and one of the vendored sources. */
const button = (page: Page) => page.getByRole("button", { name: "Save", exact: true });
const vendoredButton = (page: Page) => page.getByRole("button", { name: "Confirm", exact: true });

/** Waits for the color, since a change takes a frame to paint even without motion. */
async function expectColor(target: Locator, property: Parameters<typeof painted>[1], expected: Rgba, what: string) {
  const distance = async () => {
    const actual = await painted(target, property);
    return Math.max(...expected.map((channel, index) => Math.abs(channel - actual[index])));
  };
  // One step for rounding.
  await expect.poll(distance, { message: `${what} is not ${expected}` }).toBeLessThanOrEqual(1);
}

test("the theme reaches current and vendored components", async ({ gallery }) => {
  for (const theme of THEMES) {
    await pick(gallery, themeName(theme));
    const at = (name: string) => token(name, theme);
    await expectColor(gallery.locator("body"), "backgroundColor", at("color-bg"), `${theme} page`);
    await expectColor(gallery.locator("body"), "color", at("color-text"), `${theme} text`);
    await expectColor(gallery.locator('[data-slot="card"]').filter({ hasText: "Files stay on this drive." }).first(), "backgroundColor", at("color-surface"), `${theme} card`);
    // This button's border differs between the themes only through a `dark:` class.
    const outline = gallery.getByRole("button", { name: "Outline", exact: true });
    await expectColor(outline, "borderTopColor", at(theme === "dark" ? "color-border-strong" : "color-border"), `${theme} outline`);
  }
});

test("a diff follows the theme and shows the diff tokens as they are", async ({ gallery }) => {
  for (const theme of THEMES) {
    await pick(gallery, themeName(theme));
    for (const side of ["addition", "deletion"]) {
      const row = gallery.locator(`[data-line][data-line-type="change-${side}"]`);
      await expectColor(row, "backgroundColor", token(`color-diff-${side}-bg`, theme), `${theme} ${side}`);
      await expectColor(row.locator("[data-diff-span] span").first(), "color", token("color-text", theme), `${theme} changed word`);
    }
  }
});

test("the accent reaches current and vendored components", async ({ gallery }) => {
  for (const { value, label } of accentPresets) {
    await pick(gallery, label);
    for (const target of [button(gallery), vendoredButton(gallery)]) {
      await expectColor(target, "backgroundColor", token("color-accent", "dark", value), label);
    }
  }
});

test("accent text is the color the contrast tests measured", async ({ gallery }) => {
  for (const theme of THEMES) {
    await pick(gallery, themeName(theme));
    for (const { value, label } of accentPresets) {
      await pick(gallery, label);
      const expected = token("color-accent-text", theme, value);
      await expectColor(gallery.getByText("Accent text", { exact: true }), "color", expected, `${theme} ${label}`);
      await expectColor(gallery.getByRole("button", { name: "Link", exact: true }), "color", expected, `${theme} ${label} link`);
    }
  }
});

test("the density reaches current and vendored controls", async ({ gallery }) => {
  const controls: Record<string, Locator> = {
    button: button(gallery),
    select: gallery.getByRole("combobox", { name: "Model" }),
    "vendored button": vendoredButton(gallery),
    "vendored input": gallery.getByRole("textbox", { name: "Port" }),
    "vendored input group": gallery.locator('[data-slot="input-group"]').filter({ has: gallery.getByLabel("Search files") }),
    "vendored select": gallery.getByRole("combobox", { name: "Runtime" }),
    "vendored tabs": gallery.getByRole("tablist", { name: "Panels" }),
  };
  for (const [density, height] of [["Compact", 28], ["Spacious", 36], ["Comfortable", 32]] as const) {
    await pick(gallery, density);
    for (const [name, control] of Object.entries(controls)) {
      expect((await control.boundingBox())?.height, `${density} ${name}`).toBe(height);
    }
  }
});

test("text is readable in both themes with every accent, also under the pointer", async ({ gallery }) => {
  test.slow();
  const unreadable = async (selector: string) => {
    const { violations } = await new AxeBuilder({ page: gallery }).include(selector).withRules("color-contrast").analyze();
    return violations.flatMap(({ nodes }) => nodes.map((node) => `${node.html}: ${node.any[0]?.message}`));
  };
  for (const theme of THEMES) {
    await pick(gallery, themeName(theme));
    for (const { label } of accentPresets) {
      await pick(gallery, label);
      expect(await unreadable("main"), `${theme} ${label}`).toEqual([]);
    }
    const pressable = gallery.locator('[data-slot="button"], button[data-slot="bubble-content"]');
    for (const target of await pressable.all()) {
      await target.hover();
      await target.evaluate((element) => element.setAttribute("data-hovered", ""));
      expect(await unreadable("[data-hovered]"), `${theme} hover`).toEqual([]);
      await target.evaluate((element) => element.removeAttribute("data-hovered"));
    }
  }
});

test("both font families come from the package and nothing is fetched elsewhere", async ({ gallery, outside }) => {
  const loaded = await gallery.evaluate(async () => {
    await document.fonts.ready;
    return [...document.fonts].filter((face) => face.status === "loaded").map((face) => `${face.family.replace(/"/g, "")} ${face.style}`);
  });
  for (const face of ["Inter normal", "Inter italic", "JetBrains Mono normal"]) expect(loaded).toContain(face);
  expect(outside).toEqual([]);
});

for (const theme of THEMES) {
  for (const density of ["Comfortable", "Compact"]) {
    test(`pictures: ${theme}, ${density.toLowerCase()}`, async ({ gallery }) => {
      await pick(gallery, themeName(theme));
      await pick(gallery, density);
      await gallery.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", `gallery-${theme}-${density.toLowerCase()}.png`) });
    });
  }
}
