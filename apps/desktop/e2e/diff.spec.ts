import { enterWorkspace, expect, openRoute, test } from "./fixtures";

test("a request to edit a file shows its code in color", async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
  await openRoute(page, { page: "agent", id: "session_APPROVAL" });

  const main = page.getByRole("main");
  await expect(main.getByText("Loading diff…")).toHaveCount(0);
  const lines = main.locator("[data-line-type^='change-']");
  await expect(lines.first()).toBeVisible();
  // Without a working highlighter every word has the same color.
  await expect
    .poll(() =>
      lines.locator("span").evaluateAll((words) => new Set(words.map((word) => getComputedStyle(word).color)).size),
    )
    .toBeGreaterThan(2);
  await page.screenshot({ path: "dist/e2e/desktop/diff.png" });
});
