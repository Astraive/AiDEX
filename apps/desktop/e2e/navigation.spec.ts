import { enterWorkspace, expect, mainNavigation, openRoute, settled, test } from "./fixtures";

for (const scenario of ["live", "empty"] as const)
  test(`every entry of the sidebar opens its page: ${scenario}`, async ({ page, open }) => {
    await open({ scenario });
    await enterWorkspace(page);
    const nav = mainNavigation(page);
    // The first group: the pages of the app, before the lists of projects and threads.
    const entries = nav.getByRole("group").first().getByRole("button");
    await expect(entries).not.toHaveCount(0);

    for (const entry of await entries.all()) {
      const label = await entry.textContent();
      await entry.click();
      await settled(page);
      if (label?.startsWith("Search")) {
        // Not a page: it opens over the one shown.
        await page.keyboard.press("Escape");
        continue;
      }
      // The entry marks the page it opened as the current one.
      await expect(entry).toHaveAttribute("aria-current", "page");
      await expect(page.getByRole("main").getByRole("heading").first()).toBeVisible();
    }

    await openRoute(page, { page: "settings" });
    // Buttons with words, so not the one that hides the sidebar.
    const sections = nav.getByRole("button").filter({ hasText: /\S/, hasNotText: "Back to AiDEX" });
    await expect.poll(() => sections.count()).toBeGreaterThan(8);
    for (const section of await sections.all()) {
      await section.click();
      await settled(page);
      await expect(section).toHaveAttribute("aria-current", "page");
      await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();
    }
  });
