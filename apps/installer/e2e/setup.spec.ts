import path from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { InstallerOptions } from "@aidex/client/testing";
import type { Page } from "@playwright/test";
import { commands, currentStep, expect, test } from "./fixtures";

const looks = [
  { width: 1080, height: 760, theme: "dark" },
  { width: 1080, height: 760, theme: "light" },
  // The smallest window Setup allows.
  { width: 780, height: 620, theme: "dark" },
  { width: 780, height: 620, theme: "light" },
] as const;

const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name });
const next = (page: Page) => button(page, "Continue");
const title = (page: Page) => page.getByRole("heading", { level: 1 });
const alert = (page: Page) => page.getByRole("alert").filter({ hasText: /\S/ }).first();
/** The line next to the buttons, which is always in view. */
const note = (page: Page) => page.getByRole("contentinfo").getByRole("paragraph");
/** The commands that change something. */
const writes = async (page: Page) =>
  (await commands(page)).filter((name) => /^(start|cancel|launch)_/.test(name));

const chooseDrive = (page: Page, name: string) => page.getByRole("radio", { name: new RegExp(name) }).check();

/** From the first step to the review of an install on the drive called `drive`, or in the user's folder. */
async function review(page: Page, drive: string | null = "Portable SSD") {
  if (drive === null) await page.getByRole("radio", { name: /^Standard/ }).check();
  else await chooseDrive(page, drive);
  await next(page).click();
  await expect(title(page)).toHaveText("Choose the AiDEX package");
  await next(page).click();
  await expect(title(page)).toHaveText("Check before you install");
}

async function install(page: Page, options: InstallerOptions, open: (options: InstallerOptions) => Promise<void>) {
  await open(options);
  await review(page);
  await button(page, "Install").click();
}

for (const { width, height, theme } of looks)
  test.describe(`${width}x${height} ${theme}`, () => {
    test.use({ viewport: { width, height }, colorScheme: theme });

    /** A picture of the screen, which must be readable and fit the window. */
    const look = async (page: Page, name: string) => {
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
      await page.screenshot({
        path: path.resolve(__dirname, `../../../dist/e2e/installer/${width}x${height}-${theme}`, `${name}.png`),
        animations: "disabled",
      });
      const { violations } = await new AxeBuilder({ page }).analyze();
      expect(
        violations.flatMap(({ id, nodes }) => nodes.map((node) => `${id}: ${node.html}`)),
        name,
      ).toEqual([]);
      const wide = await page.evaluate(() => {
        const main = document.querySelector("main") ?? document.body;
        return main.scrollWidth - main.clientWidth;
      });
      expect(wide, `${name} scrolls sideways`).toBeLessThanOrEqual(0);
    };

    test("AiDEX is installed on a USB drive and opened", async ({ page, open }) => {
      await open();
      // Portable is what Setup offers first, and it picks no drive on its own.
      await expect(page.getByRole("radio", { name: /^Portable On/ })).toBeChecked();
      await expect(currentStep(page)).toContainText("Location");
      await expect(page.getByRole("radio", { name: /Windows/ })).toBeDisabled();
      await look(page, "1-location");
      await next(page).click();
      await expect(note(page)).toHaveText("Choose a drive first.");
      await look(page, "1-no-drive-chosen");

      await chooseDrive(page, "Portable SSD");
      await expect(note(page)).toBeEmpty();
      await next(page).click();
      await expect(page.getByText("aidex-release")).toBeVisible();
      await look(page, "2-package");
      await next(page).click();
      await expect(button(page, "Install")).toBeEnabled();
      await expect(title(page)).toBeFocused();
      await look(page, "3-review");
      expect(await writes(page), "nothing is written before the install").toEqual([]);

      await button(page, "Install").click();
      await expect(page.getByRole("progressbar")).toBeVisible();
      await expect(title(page)).toHaveText("AiDEX 0.2.0 is installed");
      await expect(page.getByText("F:\\AiDEX.exe")).toBeVisible();
      await look(page, "4-finished");
      await button(page, "Open AiDEX").click();
      await expect(page.getByRole("status")).toContainText("AiDEX was started");
      expect(await writes(page)).toEqual(["start_install", "launch_installed"]);
      await look(page, "4-opened");
    });

    test("AiDEX is installed for the user of this computer", async ({ page, open }) => {
      await open({ scenario: "empty" });
      await expect(page.getByText("No USB drive found")).toBeVisible();
      await expect(note(page)).toHaveText("Setup found no USB drive.");
      await look(page, "no-drives");
      await next(page).click();
      await expect(note(page)).toHaveText("Choose a drive first.");
      await button(page, "Look for drives again").click();
      await expect(note(page)).toHaveText("Setup found no USB drive.");
      await page.getByRole("radio", { name: /^Standard/ }).check();
      await expect(page.getByText(/AppData\\Local\\AiDEX/)).toBeVisible();
      await look(page, "standard-location");
      await review(page, null);
      await button(page, "Install").click();
      await expect(title(page)).toHaveText("AiDEX 0.2.0 is installed");
      await button(page, "Install somewhere else").click();
      await expect(page.getByText("AiDEX 0.2.0 is installed in")).toBeVisible();
    });

    test("an upgrade says which version stays as the way back", async ({ page, open }) => {
      await open();
      await chooseDrive(page, "AIDEX");
      await expect(note(page)).toHaveText("AiDEX 0.1.0 is installed there.");
      await expect(page.getByText(/AiDEX 0\.1\.0 is installed on E:/)).toBeVisible();
      await look(page, "location-with-aidex");
      await review(page, "AIDEX");
      await button(page, "Upgrade").click();
      await expect(title(page)).toHaveText("AiDEX was upgraded to 0.2.0");
      await expect(page.getByText("AiDEX 0.1.0 stays installed")).toBeVisible();

      await button(page, "Install somewhere else").click();
      await review(page, "AIDEX");
      await button(page, "Check and repair").click();
      await expect(title(page)).toHaveText("AiDEX 0.2.0 is complete");
    });

    test("AiDEX that is open is asked to reopen only for a new version", async ({ page, open }) => {
      await open({ running: true });
      await review(page, "AIDEX");
      await button(page, "Upgrade").click();
      await expect(title(page)).toHaveText("AiDEX was upgraded to 0.2.0");
      const reopen = page.getByText("AiDEX is open already.");
      await expect(reopen).toBeVisible();

      await button(page, "Install somewhere else").click();
      await review(page, "AIDEX");
      await button(page, "Check and repair").click();
      await expect(title(page)).toHaveText("AiDEX 0.2.0 is complete");
      await expect(reopen).toHaveCount(0);
    });

    test("an install that was interrupted is put in order", async ({ page, open }) => {
      await open();
      await chooseDrive(page, "Travel");
      await expect(note(page)).toHaveText("An earlier installation there did not finish.");
      await expect(page.getByText("AiDEX 0.1.0 still works")).toBeVisible();
      await look(page, "location-unfinished");
      await review(page, "Travel");
      // Its own copy has taken the room, which the next install gets back.
      await expect(page.getByText("922 MB · needs 676 MB")).toBeVisible();
      await look(page, "review-unfinished");
      await button(page, "Upgrade").click();
      await expect(title(page)).toHaveText("AiDEX was upgraded to 0.2.0");
      await button(page, "Install somewhere else").click();
      await expect(note(page)).toHaveText("AiDEX 0.2.0 is installed there.");
    });

    test("an install can be cancelled and started again", async ({ page, open }) => {
      await install(page, { job: "waits" }, open);
      await expect(page.getByRole("progressbar")).toHaveAttribute("aria-valuenow", /^3\d$/);
      await expect(page.getByRole("navigation").getByRole("button")).toHaveCount(0);
      await look(page, "4-installing");
      await button(page, "Cancel").click();
      await expect(title(page)).toHaveText("The installation was cancelled");
      await expect(page.getByText("AiDEX is not installed on F:\\ yet.")).toBeVisible();
      await look(page, "4-cancelled");
      await button(page, "Install again").click();
      await expect(page.getByRole("progressbar")).toBeVisible();
      await button(page, "Cancel").click();
      await button(page, "Back to review").click();
      await expect(button(page, "Install")).toBeEnabled();
    });

    test("a switch to the new version cannot be cancelled", async ({ page, open }) => {
      await install(page, { job: "activates" }, open);
      await expect(page.getByText("Switch to the new version (in progress)")).toBeVisible();
      await expect(button(page, "Cancel")).toBeDisabled();
      expect(await writes(page)).toEqual(["start_install"]);
    });

    test("an install that fails says why, what is left, and can be tried again", async ({ page, open }) => {
      await install(page, { job: "drive_removed" }, open);
      await expect(title(page)).toHaveText("The installation did not finish");
      await expect(alert(page)).toContainText("The drive was removed");
      // What is there cannot be known until the drive is back.
      await expect(page.getByText("Setup cannot look at the drive now.")).toBeVisible();
      await button(page, "Technical details").click();
      await expect(page.getByText("os error 21")).toBeVisible();
      await look(page, "4-failed");
      await button(page, "Check again").click();
      await expect(page.getByText("AiDEX is not installed on F:\\ yet.")).toBeVisible();
      await expect(button(page, "Check again")).toHaveCount(0);
      await look(page, "4-failed-checked");
      await button(page, "Try again").click();
      await expect(page.getByRole("progressbar")).toBeVisible();
      await expect(alert(page)).toBeVisible();
      expect(await writes(page)).toEqual(["start_install", "start_install"]);
    });

    test("the version on a full drive can still be checked", async ({ page, open }) => {
      await open({ installed: "0.2.0", full: true });
      await review(page, "AIDEX");
      await expect(page.getByText("205 MB · a repair needs 676 MB")).toBeVisible();
      await expect(page.getByText("not enough free space to replace damaged files")).toBeVisible();
      await look(page, "review-same-version-full");
      await button(page, "Check and repair").click();
      await expect(title(page)).toHaveText("AiDEX 0.2.0 is complete");
    });

    test("a damaged version on a full drive says what a repair needs", async ({ page, open }) => {
      await open({ installed: "0.2.0", full: true, job: "low_space" });
      await review(page, "AIDEX");
      await button(page, "Check and repair").click();
      await expect(title(page)).toHaveText("The installation did not finish");
      await expect(alert(page)).toContainText("It needs 676 MB, but 205 MB is free.");
      await expect(page.getByText("AiDEX 0.2.0 is installed on E:\\, but it is damaged.")).toBeVisible();
      await look(page, "4-failed-damaged");
      await expect(button(page, "Check again")).toHaveCount(0);
    });

    test("another build of the version that is there leads to another package", async ({ page, open }) => {
      await open({ installed: "0.2.0", package: "rebuilt" });
      await review(page, "AIDEX");
      await expect(page.getByText("another build of the version that is installed")).toBeVisible();
      await look(page, "review-other-build");
      await button(page, "Check and repair").click();
      await expect(title(page)).toHaveText("Nothing had to be installed");
      await expect(page.getByRole("status")).toContainText("Another build of this version is installed already");
      await expect(button(page, "Try again")).toHaveCount(0);
      await look(page, "4-not-needed");
      await button(page, "Choose another package").click();
      await expect(title(page)).toHaveText("Choose the AiDEX package");
    });

    const blocked: { what: string; drive: string; options?: InstallerOptions; says: RegExp }[] = [
      { what: "low-space", drive: "Old stick", says: /not have enough free space\. It needs 676 MB, but 307 MB is free/ },
      { what: "read-only", drive: "Portable SSD", options: { scenario: "read-only" }, says: /cannot write to this drive/ },
      { what: "older", drive: "AIDEX", options: { installed: "0.3.0" }, says: /0\.3\.0 is already there, which is newer/ },
    ];
    for (const { what, drive, options, says } of blocked)
      test(`nothing is installed when the review finds a problem: ${what}`, async ({ page, open }) => {
        await open(options);
        await review(page, drive);
        await expect(alert(page)).toContainText(says);
        await expect(button(page, "Install")).toBeDisabled();
        await look(page, `review-${what}`);
        await button(page, /^Choose another/).click();
        await expect(title(page)).toHaveText(
          what === "older" ? "Choose the AiDEX package" : "Where do you want to install AiDEX?",
        );
        expect(await writes(page)).toEqual([]);
      });

    test("a package that is refused or missing keeps Setup on its step", async ({ page, open }) => {
      await open({ package: "unsigned" });
      await chooseDrive(page, "Portable SSD");
      await next(page).click();
      await expect(alert(page)).toContainText("This package is not signed");
      await look(page, "package-unsigned");
      await next(page).click();
      await expect(note(page)).toHaveText("Choose a package that Setup can install.");
      await button(page, "Choose another file").click();
      await expect(alert(page)).toBeHidden();
      await next(page).click();
      await expect(title(page)).toHaveText("Check before you install");
    });

    test("without a package next to it Setup asks for one", async ({ page, open }) => {
      await open({ package: "none" });
      await chooseDrive(page, "Portable SSD");
      await next(page).click();
      await expect(page.getByText("Setup found no package next to it.")).toBeVisible();
      await look(page, "package-none");
      await button(page, "Choose a file").click();
      await expect(page.getByText("aidex-release")).toBeVisible();
    });

    test("a drive that went away is not chosen when a drive comes back in its place", async ({ page, open }) => {
      await open({ away: true });
      const drive = page.getByRole("radio", { name: /Portable SSD/ });
      const again = button(page, "Look for drives again");
      await drive.check();
      await again.click();
      await expect(drive).toHaveCount(0);
      await again.click();
      await expect(drive).toBeVisible();
      await expect(drive).not.toBeChecked();
      await next(page).click();
      await expect(note(page)).toHaveText("Choose a drive first.");
    });

    test("drives and folders that cannot be read are an error, not a choice", async ({ page, open }) => {
      await open({ scenario: "errors" });
      await expect(alert(page)).toContainText("could not read the drives");
      await look(page, "location-errors");
      await page.getByRole("radio", { name: /^Standard/ }).check();
      await expect(alert(page)).toContainText("could not read your user folder");
      await next(page).click();
      await expect(currentStep(page)).toContainText("Location");
    });

    test("AiDEX that does not start says so", async ({ page, open }) => {
      await install(page, { launches: false }, open);
      await button(page, "Open AiDEX").click();
      await expect(alert(page)).toContainText("F:\\AiDEX.exe yourself");
      await expect(button(page, "Open AiDEX")).toBeEnabled();
      await look(page, "4-not-opened");
    });
  });
