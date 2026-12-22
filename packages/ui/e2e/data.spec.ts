import path from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { pick, test } from "./gallery";

const SHOTS = path.join(__dirname, "..", "dist", "e2e", "shots");
const section = (page: Page) => page.getByRole("region", { name: "Data, feedback and settings" });

/** Every problem axe rates serious or critical in the data, feedback and settings components. */
async function seriousProblems(page: Page) {
  const { violations } = await new AxeBuilder({ page }).include('section[aria-label="Data, feedback and settings"]').analyze();
  return violations
    .filter(({ impact }) => impact === "serious" || impact === "critical")
    .flatMap(({ id, nodes }) => nodes.map((node) => `${id}: ${node.html}`));
}

for (const theme of ["Dark", "Light"]) {
  for (const density of ["Comfortable", "Compact"]) {
    test(`data components: ${theme.toLowerCase()}, ${density.toLowerCase()}`, async ({ gallery }) => {
      await pick(gallery, theme);
      await pick(gallery, density);
      expect(await seriousProblems(gallery)).toEqual([]);
      await section(gallery).screenshot({ path: path.join(SHOTS, `data-${theme.toLowerCase()}-${density.toLowerCase()}.png`) });
    });
  }
}

test("a muted provider row stays readable and selectable", async ({ gallery }) => {
  const row = gallery.getByRole("button", { name: /^Ollama 0/ });
  for (const theme of ["Dark", "Light"]) {
    await pick(gallery, theme);
    await gallery.mouse.move(0, 0);
    // axe folds opacity into the text color, so a see-through row would fail here.
    const { violations } = await new AxeBuilder({ page: gallery }).include("li[data-disabled]").withRules("color-contrast").analyze();
    expect(violations.flatMap(({ nodes }) => nodes.map((node) => node.html))).toEqual([]);
    expect(await gallery.locator("li[data-disabled]").first().evaluate((element) => getComputedStyle(element).opacity)).toBe("1");
  }
  await row.click();
  await expect(row).toHaveAttribute("aria-pressed", "true");
});

test("at 200% zoom nothing is wider than the window", async ({ gallery }) => {
  // Half the 1280px window is what 200% zoom leaves to lay out in.
  await gallery.setViewportSize({ width: 640, height: 900 });
  const tooWide = await section(gallery).evaluate((root) => {
    const limit = root.getBoundingClientRect().right + 1;
    // A table scrolls inside its own box.
    return [...root.querySelectorAll("*")]
      .filter((element) => !element.closest("table") && element.getBoundingClientRect().right > limit)
      .map((element) => element.outerHTML.slice(0, 160));
  });
  expect(tooWide).toEqual([]);
  expect(await seriousProblems(gallery)).toEqual([]);
  await section(gallery).screenshot({ path: path.join(SHOTS, "data-zoom-200.png") });
});

test("a meter is named, and says when it is high", async ({ gallery }) => {
  const meter = (name: string) => gallery.getByRole("meter", { name });
  await expect(meter("Drive space")).toHaveAttribute("aria-valuetext", "400 GB of 1 TB");
  await expect(meter("Memory use")).toHaveAttribute("aria-valuetext", "80%, warning");
  await expect(meter("Memory use")).toHaveAttribute("aria-valuenow", "80");
});

test("resetting a setting keeps focus on its control", async ({ gallery }) => {
  const control = gallery.getByRole("switch", { name: "Install automatically" });
  await control.click();
  await gallery.getByRole("button", { name: "Reset install setting" }).press("Enter");
  await expect(control).toBeFocused();
  await expect(control).not.toBeChecked();
});

test("a narrow setting row puts its control under the text, at full width", async ({ gallery }) => {
  await gallery.setViewportSize({ width: 420, height: 900 });
  const button = gallery.getByRole("button", { name: "Choose folder" });
  const row = button.locator("xpath=ancestor::div[contains(@class,'@container')][1]");
  const description = row.locator('[data-slot="field-description"]');
  const [control, text, whole] = await Promise.all([button.boundingBox(), description.boundingBox(), row.boundingBox()]);
  expect(control!.y).toBeGreaterThanOrEqual(text!.y + text!.height);
  // The row's own padding is 4px a side.
  expect(control!.width).toBeCloseTo(whole!.width - 8, 0);
  await row.screenshot({ path: path.join(SHOTS, "data-narrow-setting.png") });
});

test("an artifact card is an article named by its file", async ({ gallery }) => {
  await expect(gallery.getByRole("article", { name: /0123456789\.md$/ })).toBeVisible();
});

for (const forcedColors of ["none", "active"] as const) {
  test(`keyboard focus draws a solid outline, forced colors ${forcedColors}`, async ({ gallery }) => {
    await gallery.emulateMedia({ forcedColors });
    const controls = {
      "list row": section(gallery).getByRole("button", { name: /^A project with a very long name.*12 files/ }),
      "provider row": section(gallery).getByRole("button", { name: /^Anthropic 1\.2\.0/ }),
      "provider tile": section(gallery).getByRole("button", { name: "Anthropic Claude models with an API key." }),
      "danger action": section(gallery).getByRole("button", { name: "Delete project" }),
    };
    for (const [name, control] of Object.entries(controls)) {
      // Away and back, so the focus comes from the keyboard.
      await control.focus();
      await gallery.keyboard.press("Tab");
      await gallery.keyboard.press("Shift+Tab");
      await expect(control, name).toBeFocused();
      await expect(control, name).toHaveCSS("outline-style", "solid");
      await expect(control, name).toHaveCSS("outline-width", "2px");
    }
  });
}

test("a whole entity card is its title's target", async ({ gallery }) => {
  const header = gallery.locator('[data-slot="card-header"]', { has: gallery.getByRole("button", { name: /^A project/ }) });
  await expect(header).toHaveCSS("container-type", "normal");
});

test("a section keeps its bottom padding around a card with a footer", async ({ gallery }) => {
  const outer = gallery.locator('[data-slot="card"]', { has: gallery.locator('[data-slot="card"] [data-slot="card-footer"]') });
  await expect(outer.first()).toHaveCSS("padding-bottom", /^[1-9]/);
});
