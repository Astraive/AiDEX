import { enterWorkspace, expect, openRoute, test } from "./fixtures";

test("a request to edit a file shows its code in color", async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
  await openRoute(page, { page: "agent", id: "session_APPROVAL" });

  const main = page.getByRole("main");
  await expect(main.getByText("Loading diff…")).toHaveCount(0);
  // Not the line numbers and changed words, which have a color of their own.
  const code = main.locator("[data-line][data-line-type^='change-'] span:not([data-diff-span], [data-diff-span] *)");
  await expect(code.first()).toBeVisible();
  // Without a working highlighter all code has the same color.
  await expect
    .poll(() =>
      code.evaluateAll((words) => new Set(words.map((word) => getComputedStyle(word).color)).size),
    )
    .toBeGreaterThan(1);
  await page.screenshot({ path: "dist/e2e/desktop/diff.png" });
});
