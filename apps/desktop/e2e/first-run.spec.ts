import path from "node:path";
import type { Page } from "@playwright/test";
import {
  expect,
  mainNavigation,
  settled,
  shotsDir,
  sizes,
  test,
  type HostWindow,
} from "./fixtures";

const passwords = 'input[type="password"]';
const heading = (page: Page) => page.getByRole("heading", { level: 1 });
const main = (page: Page) => page.getByRole("main");
const calls = (page: Page) => page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.calls);

const shoot = async (page: Page, name: string, theme = "dark") => {
  await settled(page);
  const { width, height } = page.viewportSize()!;
  await page.screenshot({ path: path.join(shotsDir(width, height, theme), "first-run", `${name}.png`) });
};

/** Loads the page again, as a restarted window does, and expects the same step. */
async function reloadKeeps(page: Page, title: string) {
  await page.reload();
  await expect(heading(page)).toHaveText(title);
}

async function createPassphrase(page: Page) {
  await page.locator(passwords).nth(0).fill("a new passphrase");
  await page.locator(passwords).nth(1).fill("a new passphrase");
  await page.getByRole("button", { name: "Create vault" }).click();
}

async function addProviderKey(page: Page) {
  await page.getByRole("button", { name: "Add a provider key" }).click();
  const dialog = page.getByRole("dialog", { name: "Add provider" });
  await dialog.getByRole("button", { name: /^Anthropic/ }).click();
  await dialog.getByLabel("API key", { exact: true }).fill("sk-test-key");
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await dialog.getByRole("button", { name: "Done" }).click();
}

for (const [size, theme] of sizes.flatMap((size) => [[size, "dark"], [size, "light"]] as const))
  test(`a new drive is guided to its first thread, reloading at every step, ${size.width}x${size.height}, ${theme}`, async ({
    page,
    open,
  }) => {
    test.setTimeout(120_000);
    await page.setViewportSize(size);
    await open({ scenario: "setup", persist: true, theme });

    await expect(heading(page)).toHaveText("Create your passphrase");
    await expect(main(page)).toContainText("Step 2 of 6");
    await shoot(page, "1-passphrase", theme);
    await reloadKeeps(page, "Create your passphrase");
    await createPassphrase(page);

    await expect(heading(page)).toHaveText("Save your recovery key");
    await expect(page.getByText(/^MOCK(-\w{4})+$/)).toBeVisible();
    await shoot(page, "2-recovery-key", theme);
    const go = page.getByRole("button", { name: "Continue", exact: true });
    await expect(go).toBeDisabled();
    await page.getByRole("checkbox", { name: "I saved this key somewhere safe" }).click();
    await go.click();

    await expect(heading(page)).toHaveText("Check Oh My Pi");
    await shoot(page, "3-agent", theme);
    await reloadKeeps(page, "Check Oh My Pi");
    await page.getByRole("button", { name: "Add Oh My Pi" }).click();

    await expect(heading(page)).toHaveText("Add a model");
    await expect(page.getByRole("list", { name: "Setup steps" })).toContainText("Version 18.8.7, tested with AiDEX");
    await shoot(page, "4-model", theme);
    await reloadKeeps(page, "Add a model");
    await addProviderKey(page);

    await expect(heading(page)).toHaveText("Open a project");
    await shoot(page, "5-project", theme);
    await reloadKeeps(page, "Open a project");
    await page.getByRole("textbox", { name: "Project name" }).fill("notes");
    await page.getByRole("button", { name: "Add project" }).click();

    await expect(heading(page)).toHaveText("Start your first thread");
    await reloadKeeps(page, "Start your first thread");
    await expect(page.getByRole("combobox", { name: "Project" })).toContainText("notes");
    // Nothing is chosen for the user, so there is nothing to send with yet.
    const message = page.getByRole("textbox", { name: "Message" });
    await message.fill("List the files of this project");
    await expect(page.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: /^Model:/ }).click();
    await page.getByRole("option", { name: /Claude Sonnet/ }).click();
    await shoot(page, "6-thread", theme);
    await page.getByRole("button", { name: "Send", exact: true }).click();

    await expect(mainNavigation(page)).toBeVisible();
    await expect(main(page).getByRole("log")).toContainText("List the files of this project");
    await expect.poll(() => calls(page)).toContain("agent.start");
    // The drive has a thread now, so a reload opens the workspace and not the guide.
    await page.reload();
    await expect(mainNavigation(page)).toBeVisible();
    await expect(main(page).getByRole("heading", { name: "What would you like to work on?" })).toBeVisible();
    await expect(mainNavigation(page)).toContainText("List the files of this project");
  });

test("a reload before the recovery key is confirmed says it cannot be shown again", async ({ page, open }) => {
  await open({ scenario: "setup", persist: true });
  await createPassphrase(page);
  await expect(heading(page)).toHaveText("Save your recovery key");
  await reloadKeeps(page, "Your recovery key was not saved");
  await expect(page.getByText(/^MOCK(-\w{4})+$/)).toHaveCount(0);
  await shoot(page, "recovery-not-saved");
  await page.getByRole("button", { name: "I understand, continue" }).click();
  await expect(heading(page)).toHaveText("Check Oh My Pi");
  await reloadKeeps(page, "Check Oh My Pi");
});

test("a step left for later stays left, and setup can be left and resumed", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await expect(heading(page)).toHaveText("Check Oh My Pi");
  await page.getByRole("button", { name: "Skip this step" }).click();
  await expect(heading(page)).toHaveText("Add a model");
  await reloadKeeps(page, "Add a model");
  await expect(page.getByRole("list", { name: "Setup steps" })).toContainText("Skipped for now");
  await page.getByRole("button", { name: "Skip setup" }).click();

  await expect(mainNavigation(page)).toBeVisible();
  await expect(main(page).getByRole("heading", { name: "No model is ready yet" })).toBeVisible();
  await expect(main(page).getByText("What would you like to work on?")).toHaveCount(0);
  await shoot(page, "home-no-model");
  await page.reload();
  await expect(main(page).getByRole("heading", { name: "No model is ready yet" })).toBeVisible();
  await page.getByRole("button", { name: "Set up step by step" }).click();
  await expect(heading(page)).toHaveText("Check Oh My Pi");
});

test("a locked drive asks only for its passphrase, then goes on to the workspace", async ({ page, open }) => {
  await open({ scenario: "locked", persist: true });
  await expect(heading(page)).toHaveText("Unlock your drive");
  await shoot(page, "locked");
  await reloadKeeps(page, "Unlock your drive");
  await page.locator(passwords).fill("the right passphrase");
  await page.locator(passwords).press("Enter");
  await expect(mainNavigation(page)).toBeVisible();
  await page.reload();
  await expect(mainNavigation(page)).toBeVisible();
});

test("a drive that locks during setup says so and leads back to its passphrase", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await expect(heading(page)).toHaveText("Check Oh My Pi");
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await expect(main(page)).toContainText("The drive is locked.");
  await expect(page.getByRole("button", { name: "Add Oh My Pi" })).toHaveCount(0);
});

test("without a drive the path starts by choosing one", async ({ page, open }) => {
  await open({ scenario: "no-drive", persist: true });
  await expect(heading(page)).toHaveText("Choose your AiDEX drive");
  await shoot(page, "no-drive");
  const folder = page.getByRole("textbox", { name: "Drive folder" });
  await folder.fill("D:\\Photos");
  await folder.press("Enter");
  await expect(folder).toHaveAttribute("aria-invalid", "true");
  await reloadKeeps(page, "Choose your AiDEX drive");
  await folder.fill("E:\\");
  await folder.press("Enter");
  await expect(mainNavigation(page)).toBeVisible();
  await page.reload();
  await expect(mainNavigation(page)).toBeVisible();
});

for (const theme of ["dark", "light"] as const)
  test(`home says the provider key is missing instead of looking ready, ${theme}`, async ({ page, open }) => {
    await page.setViewportSize(sizes[0]);
    await open({ scenario: "no-provider", theme });
    await expect(mainNavigation(page)).toBeVisible();
    await expect(main(page).getByRole("heading", { name: "The API key for Anthropic is missing" })).toBeVisible();
    await expect(main(page).getByText("What would you like to work on?")).toHaveCount(0);
    await page.getByRole("textbox", { name: "Message" }).fill("Hello");
    await expect(page.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
    await shoot(page, "home-key-missing", theme);
    await main(page).getByRole("button", { name: "Add the key" }).click();
    await expect(main(page)).toContainText("Anthropic");
    await expect(mainNavigation(page)).toHaveAccessibleName("Settings");
  });

for (const { width, height } of sizes)
  for (const theme of ["dark", "light"] as const)
    test(`home shows recent threads and projects, ${width}x${height}, ${theme}`, async ({ page, open }) => {
      await page.setViewportSize({ width, height });
      await open({ theme });
      await expect(main(page).getByRole("heading", { name: "What would you like to work on?" })).toBeVisible();
      const threads = main(page).getByRole("list", { name: "Recent threads" });
      await expect(threads.getByRole("listitem")).toHaveCount(4);
      const projects = main(page).getByRole("list", { name: "Projects" });
      await expect(projects).toContainText("aidex");
      await shoot(page, "home", theme);

      // Picking a project puts the next thread in it.
      await projects.getByRole("button", { name: /^lattice-graph/ }).click();
      await expect(page.getByRole("button", { name: "Project: lattice-graph" })).toBeVisible();
      const first = threads.getByRole("button").first();
      await first.click();
      await expect(main(page).getByRole("log")).toBeVisible();
    });
