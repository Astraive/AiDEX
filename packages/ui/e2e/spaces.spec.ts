import path from "node:path";
import { accessibilityProblems, expect, painted, pick, test, token } from "./gallery";

test.use({ section: "spaces" });

test("the icon and the color of a space are picked with the keyboard and shown at once", async ({ gallery }) => {
  const icons = gallery.getByRole("radiogroup", { name: "Icon" });
  const colors = gallery.getByRole("radiogroup", { name: "Color" });
  await expect(icons.getByRole("radio", { name: "Layers" })).toBeChecked();
  await icons.getByRole("radio", { name: "Layers" }).focus();
  await gallery.keyboard.press("ArrowRight");
  await expect(icons.getByRole("radio", { name: "Folder" })).toBeChecked();
  await gallery.keyboard.press("Tab");
  await gallery.keyboard.press("ArrowRight");
  await gallery.keyboard.press("ArrowRight");
  await expect(colors.getByRole("radio", { name: "Orange" })).toBeChecked();
  const icon = gallery.getByRole("banner").or(gallery.locator("header")).locator("svg").first();
  expect(await painted(icon, "color")).toEqual(token("chart-2", "dark"));
});

test("the colors of the spaces are the ones of the theme, and an unknown icon is still drawn", async ({ gallery }) => {
  const row = (name: string) => gallery.getByRole("listitem").filter({ hasText: name }).locator("svg");
  for (const theme of ["dark", "light"] as const) {
    await pick(gallery, theme === "dark" ? "Dark" : "Light");
    const series = [1, 2, 3, 4, 5, 6].map((number) => [`chart-${number}`, `chart-${number}`] as const);
    for (const [name, expected] of [["accent", "color-accent-text"] as const, ...series])
      expect((await painted(row(name), "color")).map(Math.round)).toEqual(token(expected, theme).map(Math.round));
  }
});

for (const theme of ["dark", "light"] as const)
  test(`the parts of a space are readable and have names (${theme})`, async ({ gallery }) => {
    await pick(gallery, theme === "dark" ? "Dark" : "Light");
    await expect(gallery.getByRole("heading", { level: 1, name: "Product launch" })).toBeVisible();
    expect(await accessibilityProblems(gallery, "[data-section=spaces]")).toEqual([]);
    await gallery.screenshot({ path: path.join(__dirname, `../dist/e2e/shots/spaces-${theme}.png`), fullPage: true });
  });
