import type { Page } from "@playwright/test";
import { enterWorkspace, expect, mainNavigation, openRoute, settled, test, type HostWindow } from "./fixtures";

const opener = (page: Page) => mainNavigation(page).getByRole("button", { name: /^Search/ });
const field = (page: Page) => page.getByRole("combobox", { name: "Search threads, projects and settings" });
const title = (page: Page, name: string) => page.getByRole("heading", { level: 1, name });

/** Finds `query` from a saved conversation; the first result is the one Enter opens. */
async function find(page: Page, query: string, result: string) {
  await enterWorkspace(page);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await settled(page);
  await opener(page).click();
  await expect(field(page)).toBeFocused();
  await page.keyboard.type(query);
  await expect(page.getByRole("option").first()).toContainText(result);
}

for (const pick of ["Enter", "the mouse"])
  test(`a project opened with ${pick} is announced: its title has focus`, async ({ page, open }) => {
    await open();
    await find(page, "aidex", "aidex");
    if (pick === "Enter") await page.keyboard.press("Enter");
    else await page.getByRole("option").first().click();
    await expect(field(page)).toHaveCount(0);
    await settled(page);
    await expect(title(page, "aidex")).toBeFocused();
    await page.keyboard.press("Tab");
    expect(await page.getByRole("main").evaluate((main) => main.contains(document.activeElement))).toBe(true);
  });

test("Escape in the search gives focus back to its button", async ({ page, open }) => {
  await open();
  await find(page, "aidex", "aidex");
  await page.keyboard.press("Escape");
  await expect(field(page)).toHaveCount(0);
  await expect(opener(page)).toBeFocused();
});

// The button that stops the run takes focus as its conversation opens.
test("Enter held on a running conversation opens it and does not stop its run", async ({ page, open }) => {
  await open();
  await find(page, "add rate", "Add rate limiting to the public API");
  await page.keyboard.down("Enter");
  await expect(field(page)).toHaveCount(0);
  for (let repeat = 0; repeat < 10; repeat += 1) {
    await page.keyboard.down("Enter");
    await page.waitForTimeout(50);
  }
  await page.keyboard.up("Enter");
  await settled(page);
  await expect(title(page, "Add rate limiting to the public API")).toBeVisible();
  const stopped = await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.calls.filter((method) => method === "run.cancel").length);
  expect(stopped).toBe(0);
});
