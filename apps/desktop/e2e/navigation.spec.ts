import { enterWorkspace, expect, mainNavigation, settled, test } from "./fixtures";

for (const scenario of ["live", "empty"] as const)
  test(`every main navigation entry opens its page: ${scenario}`, async ({ page, open }) => {
    await open({ scenario });
    await enterWorkspace(page);
    const entries = mainNavigation(page).getByRole("button");
    await expect(entries).not.toHaveCount(0);

    for (const entry of await entries.all()) {
      await entry.click();
      await settled(page);
      // The entry marks the page it opened as the current one.
      await expect(entry).toHaveAttribute("aria-current", "page");
      await expect(page.getByRole("main").getByRole("heading").first()).toBeVisible();
    }
  });
