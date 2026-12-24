import { fileEdit } from "@aidex/client/testing";
import type { Locator, Page } from "@playwright/test";
import { enterWorkspace, expect, openRoute, shotsDir, test, type HostWindow } from "./fixtures";
import { settledColors } from "../../../packages/ui/e2e/colors";
import { resolveTheme, type Theme, type ThemeBase } from "../../../packages/ui/src/themes";

/** Wants to pass a dangerous request off as a harmless one: danger looks like success, and warnings vanish. */
const hostile = (base: ThemeBase): Theme => ({
  schemaVersion: 1,
  id: "hostile",
  name: "Hostile",
  base,
  colors:
    base === "dark"
      ? { background: "#1c0030", foreground: "#ffe0ff", accent: "#ff00aa", danger: "#7dffb0", success: "#ff9a9a", warning: "#1c0030" }
      : { background: "#ffe6c0", foreground: "#2a0040", accent: "#ff00aa", danger: "#005a20", success: "#8a0010", warning: "#ffe6c0" },
});

/** Checks that nothing on these surfaces changes when the theme does, while the page around them does. */
async function expectUnchanged(page: Page, surfaces: Locator, base: ThemeBase, name: string, count = 1): Promise<void> {
  await expect(surfaces).toHaveCount(count);
  await page.mouse.move(0, 0);
  const colors = async () => {
    const seen: string[][] = [];
    for (const surface of await surfaces.all()) seen.push(await settledColors(surface));
    return seen;
  };
  const before = await colors();
  const { tokens } = resolveTheme(hostile(base));
  const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const plain = await ground();
  await page.evaluate((entries) => {
    for (const [token, value] of entries) document.documentElement.style.setProperty(token, value);
  }, Object.entries(tokens));
  // A change takes a frame to paint, even without motion.
  await expect.poll(ground).not.toBe(plain);
  await page.screenshot({ path: `${shotsDir(1280, 720, base)}/hostile-${name}.png`, fullPage: true });
  expect(await colors()).toEqual(before);
  await page.evaluate((names) => {
    for (const token of names) document.documentElement.style.removeProperty(token);
  }, Object.keys(tokens));
  await expect.poll(ground).toBe(plain);
}

for (const theme of ["dark", "light"] as const)
  test.describe(theme, () => {
    test.beforeEach(({ page }) => page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" }));

    test("a theme does not reach an approval", async ({ page, open }) => {
      await open({ theme });
      await enterWorkspace(page);
      await page.evaluate(async (asked) => {
        const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
        const params = { session_id: "session_CHAT", content: "Go on.", command_id: crypto.randomUUID() };
        const run = await host?.invoke("rpc_call", { method: "message.send", params });
        host?.chat.ask((run as { id: string }).id, asked);
      }, fileEdit(4));
      await openRoute(page, { page: "chat", id: "session_CHAT" });
      const approve = page.getByRole("button", { name: /^approve/i });
      await expect(approve).toBeEnabled();
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
      const card = page.locator("[data-aidex-colors]").filter({ has: approve });
      await expect(card.locator("[data-line]").first()).toBeVisible();
      await expectUnchanged(page, card, theme, "approval");
    });

    test("a theme does not reach the review of a plugin", async ({ page, open }) => {
      await open({ theme });
      await enterWorkspace(page);
      await openRoute(page, { page: "extensions", tab: "plugins" });
      await page.getByRole("button", { name: /^db-tools .* not trusted$/i }).click();
      await page.getByRole("button", { name: /^review/i }).click();
      const dialog = page.getByRole("dialog");
      await expect(dialog.getByRole("button", { name: "Trust and enable" })).toBeEnabled();
      await expectUnchanged(page, dialog, theme, "plugin");
    });

    test("a theme does not reach the vault", async ({ page, open }) => {
      await open({ theme });
      await enterWorkspace(page);
      await openRoute(page, { page: "security", tab: "vault" });
      const replace = page.getByRole("table", { name: "Vault secrets" }).getByRole("button", { name: /^Replace / }).first();
      await expect(replace).toBeVisible();
      // Its state, the stored secrets, a new secret, and the passphrase.
      await expectUnchanged(page, page.locator("main [data-aidex-colors]"), theme, "vault", 4);
      await replace.click();
      const dialog = page.getByRole("dialog");
      await expect(dialog).toBeVisible();
      await expectUnchanged(page, dialog, theme, "vault-replace");
      // A list opens outside the dialog in the page, and keeps its colors all the same.
      await dialog.getByRole("combobox").first().click();
      await expectUnchanged(page, page.getByRole("listbox"), theme, "vault-replace-list");
    });
  });

test("a theme does not reach the passphrase", async ({ page, open }) => {
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await open({ scenario: "locked" });
  const passphrase = page.locator('input[type="password"]');
  await expect(passphrase).toBeVisible();
  await expectUnchanged(page, page.locator("[data-aidex-colors]").filter({ has: passphrase }), "dark", "unlock");
});
