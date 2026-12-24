import { enterWorkspace, expect, openRoute, test } from "./fixtures";

test("code in a reply gets its colors", async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
  await openRoute(page, { page: "chat", id: "session_CHAT" });

  const code = page.getByRole("main").getByRole("figure", { name: "rust code" }).locator("code");
  await expect(code).toContainText("fn atomic_write");
  const text = await code.textContent();
  // Without a working highlighter all code has the same color.
  await expect
    .poll(() => code.locator("span").evaluateAll((words) => new Set(words.map((word) => getComputedStyle(word).color)).size), { timeout: 15_000 })
    .toBeGreaterThan(1);
  expect(await code.textContent()).toBe(text);
  await page.screenshot({ path: "dist/e2e/desktop/code.png" });
});
