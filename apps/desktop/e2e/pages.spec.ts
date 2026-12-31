import path from "node:path";
import type { DesktopScenario } from "@aidex/client/testing";
import {
  enterWorkspace,
  expect,
  type HostWindow,
  mainNavigation,
  openRoute,
  settled,
  shotsDir,
  sidePanel,
  test,
} from "./fixtures";
import type { Page } from "@playwright/test";
import type { Route } from "../src/lib/routes";

/** History, the Changes tab, and the four tabs of Plugins, each in every state a drive can be in. */

const main = (page: Page) => page.getByRole("main");
const panel = (page: Page) => sidePanel(page);

type Open = (options?: { scenario?: DesktopScenario; theme?: "dark" | "light" }) => Promise<void>;

async function go(page: Page, open: Open, route: Route, scenario: DesktopScenario, theme: "dark" | "light" = "dark") {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
  await open({ scenario, theme });
  await enterWorkspace(page);
  await openRoute(page, route);
  await settled(page);
}

/** Locks the drive from outside the app, as the idle lock does. */
async function lock(page: Page) {
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await settled(page);
}

async function shoot(page: Page, name: string, theme: "dark" | "light" = "dark") {
  await settled(page);
  await page.screenshot({ path: path.join(shotsDir(1440, 900, theme), "pages", `${name}.png`), animations: "disabled" });
}

const calls = (page: Page) => page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.calls);

const respond = (page: Page, method: string, result: unknown) =>
  page.evaluate(
    ([method, result]) =>
      (window as HostWindow).__AIDEX_MOCK_HOST__!.respond(method as "web.test", result as never),
    [method as string, result] as const,
  );

const invoke = (page: Page, method: string, params: unknown) =>
  page.evaluate(
    ([method, params]) => (window as HostWindow).__AIDEX_MOCK_HOST__!.invoke("rpc_call", { method, params }),
    [method as string, params] as const,
  );

const history: Route = { page: "history" };
const changes: Route = { page: "checkpoints", id: "session_AGENT" };
const extensions = (tab: "skills" | "mcp" | "plugins" | "web"): Route => ({ page: "extensions", tab });

for (const theme of ["dark", "light"] as const) {
  test(`all threads lists, finds and manages every thread, ${theme}`, async ({ page, open }) => {
    await go(page, open, history, "live", theme);
    await expect(main(page)).toContainText("Explain exFAT journaling trade-offs");
    await shoot(page, "history-live", theme);

    await page.getByRole("searchbox", { name: "Search all threads" }).fill("journaling");
    await expect(main(page).getByRole("status")).toContainText("found");
    await expect(main(page).getByRole("listitem").first()).toContainText("exFAT");
    expect(await calls(page)).toContain("conversation.search");
    await shoot(page, "history-search", theme);
    await page.getByRole("searchbox", { name: "Search all threads" }).fill("zzz-nothing");
    await expect(main(page)).toContainText("No threads match this search");

    await page.getByRole("searchbox", { name: "Search all threads" }).fill("");
    const options = page.getByRole("button", { name: "Options for Explain exFAT journaling trade-offs" }).last();
    await options.click();
    await page.getByRole("menuitem", { name: "Rename" }).click();
    await page.getByRole("dialog", { name: "Rename thread" }).getByRole("textbox").fill("exFAT notes");
    await page.getByRole("button", { name: "Rename", exact: true }).click();
    await expect(main(page)).toContainText("exFAT notes");

    await main(page).getByRole("button", { name: "Options for exFAT notes" }).click();
    await page.getByRole("menuitem", { name: "Archive" }).click();
    await expect(main(page).getByRole("button", { name: "Unarchive" })).toBeVisible();
    await page.getByRole("radio", { name: "Archived" }).click();
    await expect(main(page).getByRole("listitem")).toHaveCount(1);
    await expect(main(page)).toContainText("exFAT notes");

    await main(page).getByRole("button", { name: "Options for exFAT notes" }).click();
    await page.getByRole("menuitem", { name: "Delete" }).click();
    const question = page.getByRole("alertdialog", { name: "Delete this thread?" });
    await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
    await shoot(page, "history-delete", theme);
    await question.getByRole("button", { name: "Delete thread" }).click();
    await expect(main(page)).toContainText("No archived threads");
  });

  test(`a checkpoint shows what changed and what restoring overwrites, ${theme}`, async ({ page, open }) => {
    await go(page, open, changes, "live", theme);
    const row = panel(page).getByRole("button", { name: /src\/middleware\/auth\.ts/ });
    await expect(row).toBeVisible();
    await shoot(page, "changes-live", theme);
    await row.click();
    await expect(panel(page).getByRole("button", { name: "All checkpoints" })).toBeFocused();
    const diff = panel(page).getByRole("region", { name: "Changes to src/middleware/auth.ts" });
    await expect(diff.locator("[data-line]").first()).toBeVisible();
    await expect(panel(page)).toContainText(/Restoring overwrites the current file with the saved copy: \d+ lines?/);
    await shoot(page, "changes-diff", theme);

    await panel(page).getByRole("button", { name: "Restore file" }).click();
    const question = page.getByRole("alertdialog", { name: "Restore this file?" });
    await expect(question).toContainText("src/middleware/auth.ts");
    await expect(question).toContainText("Restoring overwrites");
    await shoot(page, "changes-restore", theme);
    await page.keyboard.press("Escape");
    await expect(question).toBeHidden();
    await panel(page).getByRole("button", { name: "All checkpoints" }).click();
    await expect(row).toBeFocused();
    await row.click();
    await panel(page).getByRole("button", { name: "Restore file" }).click();
    // The run of this thread is still at work, which Core refuses; the dialog says so.
    await question.getByRole("button", { name: "Restore file" }).click();
    await expect(question.getByRole("alert")).toBeVisible();
  });
}

test("a file that changed since cannot be restored over", async ({ page, open }) => {
  await go(page, open, changes, "live");
  const checkpoint = await invoke(page, "checkpoint.list", { session_id: "session_AGENT" });
  const [first] = (checkpoint as { checkpoints: unknown[] }).checkpoints;
  await respond(page, "checkpoint.compare", { checkpoint: first, current_digest: "changed", conflict: true });
  await panel(page).getByRole("button", { name: /auth\.ts/ }).click();
  await expect(panel(page)).toContainText("changed after this checkpoint");
  await expect(panel(page).getByRole("button", { name: "Restore file" })).toBeDisabled();
  await shoot(page, "changes-conflict");
});

test("a file the agent created is deleted by a restore, and the words say so", async ({ page, open }) => {
  await go(page, open, changes, "live");
  const listed = (await invoke(page, "checkpoint.list", { session_id: "session_AGENT" })) as {
    checkpoints: object[];
  };
  const created = { ...listed.checkpoints[0], before_present: false, before_bytes: null };
  await respond(page, "checkpoint.list", { ...listed, checkpoints: [created] });
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await openRoute(page, changes);
  await panel(page).getByRole("button", { name: /auth\.ts.*Created/ }).click();
  await expect(panel(page)).toContainText("Restoring deletes this file");
});

test("all threads and changes with nothing to show", async ({ page, open }) => {
  await go(page, open, history, "empty");
  await expect(main(page)).toContainText("No threads yet");
  await shoot(page, "history-empty");

  const thread = (await invoke(page, "conversation.create", {
    title: "Fresh",
    provider_id: "fixture",
    model_id: "small",
  })) as { id: string };
  await openRoute(page, { page: "checkpoints", id: thread.id });
  await expect(panel(page)).toContainText("No files changed yet");
  await shoot(page, "changes-empty");
});

for (const theme of ["dark", "light"] as const)
  test(`a locked drive shows no threads and no file contents, ${theme}`, async ({ page, open }) => {
    await go(page, open, changes, "live", theme);
    await panel(page).getByRole("button", { name: /auth\.ts/ }).click();
    await expect(panel(page).locator("diffs-container")).toBeVisible();
    await lock(page);
    await expect(panel(page)).toContainText("The drive is locked, so checkpoints cannot be read.");
    await expect(panel(page).locator("diffs-container")).toHaveCount(0);
    await shoot(page, "changes-locked", theme);

    await openRoute(page, history);
    await expect(main(page)).toContainText("The drive is locked, so your threads cannot be read.");
    await expect(main(page)).not.toContainText("exFAT");
    await shoot(page, "history-locked", theme);
    await page.getByRole("searchbox", { name: "Search all threads" }).fill("exFAT");
    await expect(main(page)).toContainText("The drive is locked");
    await expect(main(page)).not.toContainText("No threads match");
  });

for (const theme of ["dark", "light"] as const)
  test(`a failed read is not shown as empty, and Try again reads again, ${theme}`, async ({ page, open }) => {
    await go(page, open, history, "errors", theme);
    await expect(main(page).getByRole("alert")).toContainText("Couldn't load this");
    await expect(main(page)).not.toContainText("No threads");
    await shoot(page, "history-error", theme);

    await openRoute(page, changes);
    await expect(panel(page).getByRole("alert")).toContainText("Couldn't load this");
    await expect(panel(page)).not.toContainText("No files changed");
    await shoot(page, "changes-error", theme);

    for (const [tab, emptiness] of [
      ["skills", "No skills"],
      ["mcp", "No MCP servers"],
      ["plugins", "No plugins"],
      ["web", "Test search"],
    ] as const) {
      await openRoute(page, extensions(tab));
      await settled(page);
      await expect(main(page).getByRole("alert").first()).toContainText("Couldn't load this");
      await expect(main(page)).not.toContainText(emptiness);
      await shoot(page, `${tab}-error`, theme);
    }
  });

for (const [method, route, shown] of [
  ["conversation.list", history, "exFAT"],
  ["skill.list", extensions("skills"), "Code review"],
  ["mcp.list", extensions("mcp"), "GitHub"],
  ["plugin.list", extensions("plugins"), "design-kit"],
  ["web.settings.get", extensions("web"), "Search provider"],
] as const)
  test(`Try again after a failed ${method} shows the list and keeps the keyboard there`, async ({ page, open }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await open();
    await enterWorkspace(page);
    await settled(page);
    // The sidebar may read the same list, so it fails until the page has said so.
    const fail = (options: { times: number; answered?: number }) =>
      page.evaluate(
        ([method, options]) => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail(method as "skill.list", options),
        [method as string, options] as const,
      );
    await fail({ times: 10_000 });
    await openRoute(page, route);
    await expect(main(page).getByRole("alert")).toContainText("Couldn't load this");
    await fail({ times: 1, answered: 1_000_000 });
    const retry = main(page).getByRole("button", { name: "Try again" });
    await retry.focus();
    await page.keyboard.press("Enter");
    await expect(main(page)).toContainText(shown);
    await expect(retry).toHaveCount(0);
    await expect(main(page).locator("span:focus")).toHaveText("Loaded");
  });

for (const theme of ["dark", "light"] as const) {
  test(`skills, MCP servers, plugins and web search with a filled drive, ${theme}`, async ({ page, open }) => {
    await go(page, open, extensions("skills"), "live", theme);
    await expect(main(page)).toContainText("Code review");
    await shoot(page, "skills-live", theme);

    await main(page).getByRole("button", { name: /^Delete$/ }).click();
    const question = page.getByRole("alertdialog", { name: /^Delete / });
    await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
    await shoot(page, "skills-delete", theme);
    await question.getByRole("button", { name: "Delete skill" }).click();
    await expect(question).toBeHidden();

    await openRoute(page, extensions("mcp"));
    await expect(main(page)).toContainText("search_issues");
    await expect(main(page)).not.toContainText(/workspace/i);
    await shoot(page, "mcp-live", theme);
    await main(page).getByRole("button", { name: "Remove" }).click();
    const remove = page.getByRole("alertdialog", { name: "Remove GitHub?" });
    await shoot(page, "mcp-remove", theme);
    await remove.getByRole("button", { name: "Remove server" }).click();
    await expect(remove).toBeHidden();
    await expect(main(page).getByRole("switch", { name: "Enable GitHub" })).toHaveCount(0);

    await openRoute(page, extensions("plugins"));
    await expect(main(page)).toContainText("design-kit");
    await shoot(page, "plugins-live", theme);
    await main(page).getByRole("button", { name: "Uninstall" }).click();
    const uninstall = page.getByRole("alertdialog", { name: "Uninstall design-kit?" });
    await shoot(page, "plugins-uninstall", theme);
    await uninstall.getByRole("button", { name: "Uninstall" }).click();
    await expect(uninstall).toBeHidden();
    await expect(main(page).getByRole("switch", { name: "Enable design-kit" })).toHaveCount(0);

    await openRoute(page, extensions("web"));
    await expect(main(page)).toContainText("Search provider");
    await shoot(page, "web-live", theme);
  });

  test(`skills, MCP servers, plugins and web search on an empty drive, ${theme}`, async ({ page, open }) => {
    await go(page, open, extensions("skills"), "empty", theme);
    await expect(main(page)).toContainText("No skills yet");
    await shoot(page, "skills-empty", theme);
    await openRoute(page, extensions("mcp"));
    await expect(main(page)).toContainText("No MCP servers yet");
    await shoot(page, "mcp-empty", theme);
    await openRoute(page, extensions("plugins"));
    await expect(main(page)).toContainText("No plugins installed");
    await shoot(page, "plugins-empty", theme);
    await openRoute(page, extensions("web"));
    await respond(page, "web.test", { query: "x", provider: "brave", results: [], elapsed_ms: 12 });
    await settled(page);
    await main(page).getByRole("textbox", { name: "Query" }).fill("x");
    const run = main(page).getByRole("button", { name: "Test search" });
    await run.click();
    const nothing = main(page).getByText("The provider returned no results");
    await expect(nothing).toBeVisible();
    await nothing.scrollIntoViewIfNeeded();
    await shoot(page, "web-empty", theme);
  });

  test(`Plugins on a locked drive keeps what is not secret and says what is, ${theme}`, async ({ page, open }) => {
    await go(page, open, extensions("mcp"), "live", theme);
    await lock(page);
    await expect(main(page)).toContainText("Unlock the drive vault to check and store this server's secrets.");
    await expect(main(page).getByRole("textbox", { name: /^Value for/ })).toHaveCount(0);
    await shoot(page, "mcp-locked", theme);
    for (const [tab, shown] of [
      ["skills", "Code review"],
      ["plugins", "design-kit"],
      ["web", "Search provider"],
    ] as const) {
      await openRoute(page, extensions(tab));
      await expect(main(page)).toContainText(shown);
      await shoot(page, `${tab}-locked`, theme);
    }
  });
}

test("Changes and All threads fit a small window", async ({ page, open }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  await open();
  await enterWorkspace(page);
  for (const [name, route] of [
    ["history", history],
    ["skills", extensions("skills")],
    ["mcp", extensions("mcp")],
    ["plugins", extensions("plugins")],
    ["web", extensions("web")],
  ] as const) {
    await openRoute(page, route);
    await settled(page);
    await page.screenshot({ path: path.join(shotsDir(1024, 700, "dark"), "pages", `${name}.png`) });
  }
  await openRoute(page, changes);
  await panel(page).getByRole("button", { name: /auth\.ts/ }).click();
  await settled(page);
  await page.screenshot({ path: path.join(shotsDir(1024, 700, "dark"), "pages", "changes-diff.png") });
  await expect(mainNavigation(page)).toBeAttached();
});
