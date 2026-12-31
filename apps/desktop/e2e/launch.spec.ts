import path from "node:path";
import {
  enterWorkspace,
  expect,
  mainNavigation,
  settled,
  shotsDir,
  sizes,
  test,
} from "./fixtures";

const passwords = 'input[type="password"]';

// Dark only: the saved theme takes effect in the workspace.
for (const { width, height } of sizes)
  for (const scenario of ["locked", "setup", "no-drive", "stopped"] as const)
    test(`the launch screen loads: ${scenario}, ${width}x${height}`, async ({ page, open }) => {
      await page.setViewportSize({ width, height });
      await open({ scenario });
      await settled(page);
      await expect(mainNavigation(page)).toBeHidden();
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await page.screenshot({
        path: path.join(shotsDir(width, height, "dark"), "launch", `${scenario}.png`),
      });
    });

test("an unlocked drive needs nothing from the user", async ({ page, open }) => {
  await open({ scenario: "live" });
  await expect(mainNavigation(page)).toBeVisible();
});

test("a locked drive opens with its passphrase and not with a wrong one", async ({
  page,
  open,
}) => {
  await open({ scenario: "locked" });
  const passphrase = page.locator(passwords);
  await passphrase.fill("wrong passphrase");
  await passphrase.press("Enter");
  await expect(passphrase).toHaveAttribute("aria-invalid", "true");

  await passphrase.fill("the right passphrase");
  await passphrase.press("Enter");
  await expect(passphrase).toBeHidden();
  await enterWorkspace(page);
});

test("a new drive gets a vault, and its recovery key is shown before the workspace", async ({
  page,
  open,
}) => {
  await open({ scenario: "setup" });
  await page.locator(passwords).nth(0).fill("a new passphrase");
  await page.locator(passwords).nth(1).fill("a new passphrase");
  await page.locator(passwords).nth(1).press("Enter");
  await expect(page.getByText(/^MOCK(-\w{4})+$/)).toBeVisible();
  await expect(mainNavigation(page)).toBeHidden();
  await page.getByRole("checkbox", { name: "I saved this key somewhere safe" }).click();
  await enterWorkspace(page);
});

test("a folder that is not a drive is refused and the choice stays open", async ({
  page,
  open,
}) => {
  await open({ scenario: "no-drive" });
  const folder = page.getByRole("textbox");
  await folder.fill("D:\\Photos");
  await folder.press("Enter");
  await expect(folder).toHaveAttribute("aria-invalid", "true");
  await expect(mainNavigation(page)).toBeHidden();
});

test("a drive whose daemon does not start can still be entered", async ({ page, open }) => {
  await open({ scenario: "stopped" });
  await enterWorkspace(page);
  await settled(page);
  await expect(page.getByRole("main")).toBeVisible();
});
