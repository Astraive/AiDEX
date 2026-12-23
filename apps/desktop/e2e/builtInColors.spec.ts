import { fileEdit } from "@aidex/client/testing";
import type { Locator, Page } from "@playwright/test";
import { enterWorkspace, expect, openRoute, shotsDir, test, type HostWindow } from "./fixtures";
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

/** Every color of every element on a surface, also in the shadow root the diff is drawn in. */
const colorsOf = (surface: Locator): Promise<string[]> =>
  surface.evaluate((root) => {
    const all = (node: Element): Element[] => [
      node,
      ...[...(node.shadowRoot?.children ?? []), ...node.children].flatMap(all),
    ];
    return all(root).flatMap((element) =>
      [null, "::before", "::after"].map((part) => {
        const style = getComputedStyle(element, part);
        const colors = [...style].filter((name) => /color|fill|stroke|shadow|image|scheme/.test(name));
        return `${element.tagName}${part ?? ""} ${colors.map((name) => `${name}: ${style.getPropertyValue(name)}`).join("; ")}`;
      }),
    );
  });

/** Checks that nothing on `surface` changes when the theme does, while the page around it does. */
async function expectUnchanged(page: Page, surface: Locator, base: ThemeBase, name: string): Promise<void> {
  await expect(surface).toHaveCount(1);
  await page.mouse.move(0, 0);
  const before = await colorsOf(surface);
  const { tokens } = resolveTheme(hostile(base));
  const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const plain = await ground();
  await page.evaluate((entries) => {
    for (const [token, value] of entries) document.documentElement.style.setProperty(token, value);
  }, Object.entries(tokens));
  // A change takes a frame to paint, even without motion.
  await expect.poll(ground).not.toBe(plain);
  await page.screenshot({ path: `${shotsDir(1280, 720, base)}/hostile-${name}.png` });
  expect(await colorsOf(surface)).toEqual(before);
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
  });

test("a theme does not reach the passphrase", async ({ page, open }) => {
  await open({ scenario: "locked" });
  const passphrase = page.locator('input[type="password"]');
  await expect(passphrase).toBeVisible();
  await expectUnchanged(page, page.locator("[data-aidex-colors]").filter({ has: passphrase }), "dark", "unlock");
});
