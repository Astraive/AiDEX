import path from "node:path";
import type { InstallerScenario } from "@aidex/client/testing";
import type { Page } from "@playwright/test";
import { commands, currentStep, expect, test } from "./fixtures";

const sizes = [
  { width: 1440, height: 900 },
  { width: 1024, height: 700 },
] as const;
const STEPS = 6;

const next = (page: Page) => page.getByRole("button", { name: /^continue/i });
const install = (page: Page) => page.getByRole("button", { name: /prepare|set up|^install$/i });
/** The message about a step or run that cannot go on. Toasts and notices both announce it. */
const alert = (page: Page) => page.getByRole("alert").filter({ hasText: /\S/ }).first();

/** Chooses a portable setup, on the drive called `drive` when there is one. */
async function choosePortable(page: Page, drive?: string): Promise<void> {
  await page.getByRole("radio", { name: /^portable/i }).first().check();
  if (drive) await page.getByRole("radio", { name: new RegExp(drive, "i") }).check();
}

/** Goes from the first step to the last, answering what each one asks. */
async function walk(page: Page, onStep: (step: number) => Promise<unknown> = async () => {}) {
  for (let step = 1; step <= STEPS; step += 1) {
    await expect(currentStep(page)).toHaveCount(1);
    await expect(currentStep(page)).toContainText(String(step));
    await expect(page.getByRole("heading").first()).toBeVisible();
    for (const field of await page.locator('input[type="password"]').all())
      await field.fill("Correct-Horse-9-Battery");
    await onStep(step);
    if (step < STEPS) await next(page).click();
  }
}

const shoot = (page: Page, name: string) => {
  const { width, height } = page.viewportSize() ?? sizes[0];
  return page.screenshot({
    path: path.resolve(__dirname, `../../../dist/e2e/installer/${width}x${height}`, `${name}.png`),
  });
};

const problems: { scenario: InstallerScenario; portable: boolean; what: string }[] = [
  { scenario: "empty", portable: true, what: "no removable drive is connected" },
  { scenario: "errors", portable: true, what: "drives cannot be listed" },
  { scenario: "errors", portable: false, what: "the standard location cannot be inspected" },
];
for (const { width, height } of sizes)
  test.describe(`${width}x${height}`, () => {
    test.use({ viewport: { width, height } });

    for (const target of ["standard", "portable"] as const)
      test(`every step leads to a prepared ${target} target`, async ({ page, open }) => {
        await open();
        if (target === "portable") await choosePortable(page, "Portable SSD");
        await walk(page, (step) => shoot(page, `${target}-step-${step}`));

        // Nothing is written before the last step is confirmed.
        expect((await commands(page)).filter((name) => name.startsWith("init_"))).toEqual([]);
        await install(page).click();
        await expect(install(page)).toBeHidden();
        await expect
          .poll(async () => (await commands(page)).slice(-3))
          .toEqual(
            target === "standard"
              ? ["inspect_normal_target", "init_normal_target", "inspect_normal_target"]
              : ["inspect_drive", "init_drive", "inspect_drive"],
          );
        await expect(alert(page)).toBeHidden();
        await shoot(page, `${target}-finished`);
      });

    for (const { scenario, portable, what } of problems)
      test(`setup stays on the first step while ${what}`, async ({ page, open }) => {
        await open({ scenario });
        if (portable) await choosePortable(page);
        await next(page).click();
        await expect(alert(page)).toBeVisible();
        await expect(currentStep(page)).toContainText("1");
        await shoot(page, `${scenario}-${portable ? "portable" : "standard"}`);
      });

    test("the system drive cannot be chosen", async ({ page, open }) => {
      await open();
      await choosePortable(page);
      await expect(page.getByRole("radio", { name: /Windows/ })).toBeDisabled();
    });

    test("a drive that is too small for the setup is not prepared", async ({ page, open }) => {
      await open();
      await choosePortable(page, "Old stick");
      await expect(alert(page)).toBeVisible();
      await alert(page).scrollIntoViewIfNeeded();
      await shoot(page, "too-small");
      await walk(page);
      await expect(install(page)).toBeDisabled();
      await shoot(page, "too-small-review");
    });

    test("a target that refuses writes can be tried again", async ({ page, open }) => {
      await open({ scenario: "read-only" });
      await walk(page);
      await install(page).click();
      await expect(alert(page)).toBeVisible();
      await shoot(page, "failed");
      await page.getByRole("button", { name: /try again/i }).click();
      await expect
        .poll(async () =>
          (await commands(page)).filter((name) => name === "init_normal_target").length,
        )
        .toBe(2);
    });

    test("the steps cannot be changed while a target is being prepared", async ({ page, open }) => {
      await open({ scenario: "slow" });
      await walk(page);
      await install(page).click();
      await expect(page.getByRole("progressbar")).toBeVisible();
      await expect(page.getByRole("navigation").getByRole("button")).toHaveCount(0);
      await expect(page.getByRole("button", { name: /^back/i })).toHaveCount(0);
      await shoot(page, "preparing");
    });
  });
