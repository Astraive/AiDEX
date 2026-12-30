import type { Page } from "@playwright/test";
import { enterWorkspace, expect, openRoute, settled, shotsDir, test } from "./fixtures";

const stopped = "Search stopped before every thread was read.";
const locked = "The drive is locked. Unlock it to search threads.";
const palette = (page: Page) => page.getByRole("dialog", { name: "Search" });
const field = (page: Page) => page.getByRole("combobox", { name: "Search threads, projects and settings" });
const title = (page: Page, name: string) => page.getByRole("heading", { level: 1, name });
const dialog = (page: Page, name: string) => page.getByRole("dialog", { name });

async function start(page: Page, open: () => Promise<void>) {
  await open();
  await enterWorkspace(page);
  await settled(page);
}

async function shortcuts(page: Page) {
  await openRoute(page, { page: "settings", tab: "shortcuts" });
  await expect(title(page, "Shortcuts")).toBeVisible();
  await settled(page);
}

const change = (page: Page, action: string) => page.getByRole("button", { name: `Change the key for ${action}`, exact: true });
const row = (page: Page, action: string) => page.getByRole("row").filter({ has: page.getByRole("rowheader", { name: action, exact: true }) });

/** From here on the message search never answers; `window.asked` records what it was asked. */
async function stallSearch(page: Page) {
  await page.evaluate(() => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (...args: unknown[]) => Promise<unknown> } })
      .__TAURI_INTERNALS__;
    const invoke = internals.invoke.bind(internals);
    const asked: string[] = [];
    (window as unknown as { asked: string[] }).asked = asked;
    internals.invoke = (...args: unknown[]) => {
      const { method, params } = (args[1] ?? {}) as { method?: string; params?: { query: string } };
      if (method !== "conversation.search") return invoke(...args);
      asked.push(params!.query);
      return new Promise(() => {});
    };
  });
}

async function rebind(page: Page, action: string, keys: string) {
  await change(page, action).click();
  const form = dialog(page, `Change the key for ${action}`);
  await page.keyboard.press(keys);
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
}

test("an action is run from the palette, given a key, and runs by it also after a reload", async ({ page, open }) => {
  await start(page, open);
  await page.keyboard.press("Control+K");
  await expect(field(page)).toBeFocused();
  await page.keyboard.type(">all proj");
  await expect(palette(page).getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(palette(page)).toHaveCount(0);
  await settled(page);
  await expect(title(page, "Projects")).toBeFocused();

  await shortcuts(page);
  await expect(row(page, "All projects")).toContainText("No key");
  await rebind(page, "All projects", "Control+Shift+L");
  await expect(row(page, "All projects")).toContainText("Ctrl");

  await page.reload();
  await enterWorkspace(page);
  await settled(page);
  await expect(title(page, "Projects")).toHaveCount(0);
  await page.keyboard.press("Control+Shift+L");
  await expect(title(page, "Projects")).toBeVisible();

  // The palette says the key beside the action.
  await page.keyboard.press("Control+K");
  await page.keyboard.type(">all proj");
  await expect(palette(page).getByRole("option")).toContainText("Ctrl+Shift+L");
});

test("the palette's own key can be changed, and reset", async ({ page, open }) => {
  await start(page, open);
  await shortcuts(page);
  await rebind(page, "Search and commands", "Control+J");
  await page.keyboard.press("Control+K");
  await expect(palette(page)).toHaveCount(0);
  await page.keyboard.press("Control+J");
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Reset the key for Search and commands" }).click();
  await page.keyboard.press("Control+K");
  await expect(field(page)).toBeFocused();
});

test("a key taken twice is shown, the newer rule wins, and resetting all clears it", async ({ page, open }) => {
  await start(page, open);
  await shortcuts(page);
  await change(page, "Plugins").click();
  const form = dialog(page, "Change the key for Plugins");
  await page.keyboard.press("Control+N");
  await expect(form).toContainText("New thread uses this key too. Plugins will take it.");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(row(page, "New thread")).toContainText("Also used by Plugins. Plugins wins.");
  await expect(row(page, "Plugins")).toContainText("Also used by New thread. Plugins wins.");
  await page.keyboard.press("Control+N");
  await expect(title(page, "Plugins")).toBeVisible();

  await shortcuts(page);
  await page.getByRole("button", { name: "Reset all" }).click();
  await expect(page.getByText(/Also used by/)).toHaveCount(0);
  await page.keyboard.press("Control+N");
  await expect(title(page, "New thread")).toBeVisible();
});

test("a key that typing or editing uses is refused, and a command can be left without one", async ({ page, open }) => {
  await start(page, open);
  await shortcuts(page);
  await change(page, "New thread").click();
  const form = dialog(page, "Change the key for New thread");
  await page.keyboard.press("Control+C");
  await expect(form).toContainText("already used for editing or zoom");
  await expect(form.getByRole("button", { name: "Save" })).toBeDisabled();
  await form.getByRole("button", { name: "Remove key" }).click();
  await expect(row(page, "New thread")).toContainText("No key");
  await page.keyboard.press("Control+N");
  await expect(title(page, "Shortcuts")).toBeVisible();
});

test("keys do nothing in a passphrase field, also while it is shown", async ({ page, open }) => {
  await start(page, open);
  await openRoute(page, { page: "security", tab: "vault" });
  await settled(page);
  const secret = page.getByRole("textbox", { name: "Current passphrase" }).or(page.locator("input[type=password]").first()).first();
  await secret.click();
  await page.keyboard.press("Control+K");
  await page.keyboard.press("Control+N");
  await expect(palette(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Show current passphrase" }).click();
  await page.getByLabel("Current passphrase", { exact: true }).click();
  await page.keyboard.press("Control+K");
  await expect(palette(page)).toHaveCount(0);
  await expect(page.getByLabel("Current passphrase", { exact: true })).toBeFocused();
});

test("threads are also found by what was said in them", async ({ page, open }) => {
  await start(page, open);
  await page.keyboard.press("Control+K");
  await page.keyboard.type("rollback journal");
  const found = palette(page).getByRole("group", { name: "Found in messages" }).getByRole("option");
  await expect(found.first()).toContainText("rollback journal");
  await page.keyboard.press("Enter");
  await expect(palette(page)).toHaveCount(0);
  await settled(page);
  await expect(page.getByRole("main")).toContainText("rollback journal");
});

test("a slow message search shows that it runs, can be stopped, and never holds typing back", async ({ page, open }) => {
  await start(page, open);
  await stallSearch(page);
  const asked = () => page.evaluate(() => (window as unknown as { asked: string[] }).asked);
  await page.keyboard.press("Control+K");
  await page.keyboard.type("aide");
  await expect(palette(page).getByText("Searching messages…")).toBeVisible();
  await expect.poll(asked).toEqual(["aide"]);
  await page.keyboard.type("x");
  await expect(field(page)).toHaveValue("aidex");
  await expect(palette(page).getByRole("option").first()).toContainText("aidex");
  // One page at a time: the next search waits for the one under way.
  await page.waitForTimeout(800);
  expect(await asked()).toEqual(["aide"]);
  await palette(page).getByRole("button", { name: "Stop" }).click();
  await expect(palette(page).getByText("Searching messages…")).toHaveCount(0);
  await expect(palette(page).getByText(stopped).first()).toBeVisible();
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(palette(page)).toHaveCount(0);
});

test("a search stopped with nothing found does not say there is nothing", async ({ page, open }) => {
  await start(page, open);
  await stallSearch(page);
  await page.keyboard.press("Control+K");
  await page.keyboard.type("qqqq");
  await palette(page).getByRole("button", { name: "Stop" }).click();
  await expect(palette(page).getByText(stopped).first()).toBeVisible();
  await expect(palette(page).getByRole("option")).toHaveCount(0);
  await expect(palette(page).getByText("No results.")).toHaveCount(0);
});

for (const needle of ["rollback journal", "journal"])
  test(`what was found by "${needle}" leaves the screen when the vault locks`, async ({ page, open }) => {
    await start(page, open);
    await page.keyboard.press("Control+K");
    await page.keyboard.type(needle);
    await expect(palette(page).getByRole("option").first()).toBeVisible();
    await expect(palette(page).getByText("Searching messages…")).toHaveCount(0);
    if (needle === "rollback journal")
      await expect(palette(page).getByRole("group", { name: "Found in messages" })).toBeVisible();
    await page.evaluate(() => (window as unknown as { __AIDEX_MOCK_HOST__: { lockVault: () => void } }).__AIDEX_MOCK_HOST__.lockVault());
    await expect(palette(page).getByText(locked).first()).toBeVisible();
    await expect(palette(page).getByRole("group", { name: "Found in messages" })).toHaveCount(0);
    await expect(palette(page).getByRole("group", { name: "Threads" })).toHaveCount(0);
  });

test("a locked drive says that messages were not searched", async ({ page, open }) => {
  await start(page, () => open({ scenario: "locked" }));
  await page.keyboard.press("Control+K");
  await page.keyboard.type("rollback journal");
  await expect(palette(page).getByText(locked).first()).toBeVisible();
  await expect(palette(page).getByText("No results.")).toHaveCount(0);
});

for (const width of [1440, 800])
  test(`an empty space picked on a settings page is shown in the sidebar (${width}px)`, async ({ page, open }) => {
    await start(page, open);
    const elsewhere = (method: string, params: Record<string, unknown>) =>
      page.evaluate(
        ([name, value]) =>
          (window as unknown as { __AIDEX_MOCK_HOST__: { invoke: (c: string, a: unknown) => Promise<unknown> } }).__AIDEX_MOCK_HOST__.invoke(
            "rpc_call",
            { method: name, params: value },
          ),
        [method, params] as const,
      );
    await elsewhere("space.create", { name: "Garden plans" });
    // A change to a thread has the app read its lists again.
    await openRoute(page, { page: "chat", id: "session_CHAT" });
    await elsewhere("conversation.mark_read", { id: "session_CHAT", unread: true, command_id: "news" });
    await settled(page);
    await shortcuts(page);
    // Narrower, the sidebar lies over the page and closes as pages change.
    await page.setViewportSize({ width, height: 800 });
    await settled(page);
    await page.keyboard.press("Control+K");
    await page.keyboard.type("garden");
    await expect(palette(page).getByRole("option", { name: /Garden plans/ })).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(palette(page)).toHaveCount(0);
    await settled(page);
    await expect(page.getByRole("button", { name: /^Garden plans/ }).first()).toBeVisible();
    await expect(title(page, "Shortcuts")).toHaveCount(0);
  });

test("the palette toggles the panel of a thread", async ({ page, open }) => {
  await start(page, open);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await settled(page);
  await page.keyboard.press("Control+K");
  await page.keyboard.type(">panel");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("complementary", { name: "Panel" })).toBeVisible();
  await settled(page);
  expect(
    await page.getByRole("complementary", { name: "Panel" }).evaluate((panel) => panel.contains(document.activeElement)),
  ).toBe(true);
});

for (const theme of ["dark", "light"] as const)
  test(`palette and shortcuts look right (${theme})`, async ({ page, open }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await start(page, () => open({ theme }));
    const shot = async (name: string) => {
      await settled(page);
      await page.screenshot({ path: `${shotsDir(1440, 900, theme)}/${name}.png` });
    };
    await page.keyboard.press("Control+K");
    await expect(palette(page).getByRole("option").first()).toBeVisible();
    await shot("palette");
    await page.keyboard.type("rollback");
    await expect(palette(page).getByRole("group", { name: "Found in messages" })).toBeVisible();
    await shot("palette-search");
    await field(page).fill(">");
    await shot("palette-actions");
    await stallSearch(page);
    await field(page).fill("aidex");
    await expect(palette(page).getByRole("button", { name: "Stop" })).toBeVisible();
    await shot("palette-searching");
    await page.keyboard.press("Escape");
    await shortcuts(page);
    await shot("shortcuts");
    await change(page, "Plugins").click();
    await page.keyboard.press("Control+N");
    await shot("shortcuts-dialog");
    await dialog(page, "Change the key for Plugins").getByRole("button", { name: "Save" }).click();
    await shot("shortcuts-conflict");
    await page.setViewportSize({ width: 1024, height: 700 });
    await settled(page);
    await page.screenshot({ path: `${shotsDir(1024, 700, theme)}/shortcuts-conflict.png` });
    await page.keyboard.press("Control+K");
    await expect(field(page)).toBeFocused();
    await page.screenshot({ path: `${shotsDir(1024, 700, theme)}/palette.png` });
  });
