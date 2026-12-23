import type { Page } from "@playwright/test";
import { enterWorkspace, expect, openRoute, settled, test, type HostWindow } from "./fixtures";

const button = (page: Page) => page.getByRole("button", { name: /^Model: / });
const search = (page: Page) => page.getByRole("combobox", { name: "Search models" });
const linksOpened = (page: Page) =>
  page.evaluate(() => {
    const { calls } = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    return calls.filter((method) => method === "web.open").length;
  });

/** Finds another model in the picker of a saved conversation whose last reply has a link. */
async function find(page: Page) {
  await enterWorkspace(page);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await settled(page);
  await expect(page.getByRole("main").getByRole("link").first()).toBeVisible();
  await button(page).click();
  await expect(search(page)).toBeFocused();
  await page.keyboard.type("opus");
  await expect(page.getByRole("option").first()).toContainText("Opus");
}

// Every control beside the picker is off while the model is saved, so its button cannot take focus then.
test("Enter held on a model opens no link of the reply and leaves focus to the button", async ({
  page,
  open,
}) => {
  await open();
  await find(page);
  for (let repeat = 0; repeat < 5; repeat += 1) await page.keyboard.down("Enter");
  await expect(button(page)).toBeFocused();
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await settled(page);
  await expect(button(page)).toHaveAccessibleName(/Opus/);
  await expect(button(page)).toBeFocused();
  await expect(search(page)).toHaveCount(0);
  expect(await linksOpened(page)).toBe(0);
});

test("a model picked with the mouse leaves focus to the button", async ({ page, open }) => {
  await open();
  await find(page);
  await page.getByRole("option").first().click();
  await expect(button(page)).toHaveAccessibleName(/Opus/);
  await expect(button(page)).toBeFocused();
  expect(await linksOpened(page)).toBe(0);
});
