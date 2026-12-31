import path from "node:path";
import {
  enterWorkspace,
  expect,
  type HostWindow,
  mainNavigation,
  openRoute,
  settled,
  shotsDir,
  test,
} from "./fixtures";
import type { Page } from "@playwright/test";

const title = (page: Page) => page.getByRole("main").getByRole("heading", { level: 1 });
const main = (page: Page) => page.getByRole("main");

async function openSettings(page: Page, open: (o?: object) => Promise<void>, options = {}) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(options);
  await enterWorkspace(page);
}

/** Loads the page again with every call of `method` failing, or never answered, from the start. */
async function reloadWith(page: Page, method: string, how: "failing" | "unanswered") {
  await page.addInitScript(
    ({ method, how }) => {
      const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
      if (how === "failing") return host.fail(method as "settings.get", { times: 10_000 });
      const invoke = host.invoke;
      host.invoke = (command, args) =>
        args?.method === method ? new Promise(() => undefined) : invoke(command, args);
    },
    { method, how },
  );
  await page.reload();
  await enterWorkspace(page);
}

const ready = {
  state: "ready",
  model_id: "qwen-coder-7b",
  model_name: "Qwen Coder 7B Q4",
  startup_error: null,
  backend: "cpu",
  endpoint: null,
  pid: 4242,
  context_window: 2048,
  threads: 2,
  limitations: [],
} as const;

for (const how of ["failing", "unanswered"] as const)
  test(`a running local model can be stopped while the model list is ${how}`, async ({ page, open }) => {
    await openSettings(page, open);
    await reloadWith(page, "inference.catalog", how);
    await page.evaluate((status) => (window as HostWindow).__AIDEX_MOCK_HOST__!.respond("inference.status", status), {
      ...ready,
      limitations: [],
    });
    await openRoute(page, { page: "models", tab: "local" });
    await settled(page);
    await expect(main(page)).toContainText("Inference ready");
    await expect(main(page).getByRole("button", { name: "Stop inference" })).toBeVisible();
    if (how === "failing") await expect(main(page)).toContainText("Couldn't load this");
  });

test("an import that broke off can be cancelled while the model list fails", async ({ page, open }) => {
  await openSettings(page, open, { scenario: "empty" });
  await openRoute(page, { page: "models", tab: "local" });
  await settled(page);
  await page.evaluate(() => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    const invoke = host.invoke;
    host.invoke = (command, args) => {
      if (args?.method !== "inference.import") return invoke(command, args);
      host.fail("inference.catalog", { times: 10_000 });
      return Promise.reject({ code: "internal", kind: "io", message: "the connection was lost" });
    };
  });
  await main(page).getByRole("textbox", { name: "Import GGUF file" }).fill("/models/a.gguf");
  await main(page).getByRole("button", { name: "Import model" }).click();
  await expect(main(page)).toContainText("The operation may still be running in AiDEX Core.");
  await expect(main(page)).toContainText("Couldn't load this");
  await expect(main(page).getByRole("button", { name: "Cancel operation" })).toBeVisible();
});

test("the runtimes stay when the provider accounts cannot be read", async ({ page, open }) => {
  await openSettings(page, open);
  await reloadWith(page, "model.providers", "failing");
  await openRoute(page, { page: "models", tab: "providers", id: "runtime:omp" });
  await settled(page);
  await expect(main(page).getByRole("heading", { name: "Agent runtimes" })).toBeVisible();
  await expect(main(page).getByRole("switch", { name: "Enable Oh My Pi" })).toBeVisible();
  await expect(main(page).getByRole("button", { name: "Remove", exact: true })).toBeVisible();
  await expect(main(page).getByText("database disk image is malformed")).toHaveCount(1);
  await expect(main(page).getByRole("button", { name: "Try again" })).toBeVisible();
});

test("Agents says that the settings could not be read, and shows no default", async ({ page, open }) => {
  await openSettings(page, open);
  await reloadWith(page, "settings.get", "failing");
  await openRoute(page, { page: "agents" });
  await settled(page);
  await expect(main(page).getByRole("alert").filter({ hasText: "database disk image is malformed" })).toBeVisible();
  await expect(main(page).getByText("Default", { exact: true })).toHaveCount(0);
  await expect(main(page).getByRole("button", { name: "Set AiDEX Native as default" })).toBeDisabled();
});

test("the emergency stop does not depend on a read", async ({ page, open }) => {
  await openSettings(page, open);
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("policy.show", { times: 10_000 }));
  await openRoute(page, { page: "security" });
  await settled(page);
  await expect(main(page)).toContainText("Could not check whether an emergency stop is on");
  await main(page).getByRole("button", { name: "Emergency stop" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Stop everything" }).click();
  await expect(main(page)).toContainText("Stopped 2 processes");
});

for (const read of ["unanswered", "failing"] as const)
  test(`a stop shows and can be resumed while the status read is ${read}`, async ({ page, open }) => {
    await openSettings(page, open);
    await openRoute(page, { page: "security" });
    await settled(page);
    // Only the connection of the long calls answers, or the status cannot be read at all.
    await page.evaluate((read) => {
      const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
      if (read === "failing") return host.fail("policy.show", { times: 10_000 });
      const invoke = host.invoke;
      host.invoke = (command, args) =>
        command === "rpc_call" && args?.method !== "emergency.resume"
          ? new Promise(() => undefined)
          : invoke(command, args);
    }, read);
    await main(page).getByRole("button", { name: "Emergency stop" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Stop everything" }).click();
    await expect(main(page)).toContainText("Emergency stop is on");
    await expect(main(page)).toContainText("Stopped 2 processes");
    await expect(main(page).getByRole("button", { name: "Emergency stop" })).toHaveCount(0);
    await main(page).getByRole("button", { name: "Resume" }).click();
    await expect(main(page)).not.toContainText("Emergency stop is on");
    await expect(main(page)).not.toContainText("Stopped 2 processes");
    await expect(main(page).getByRole("button", { name: "Emergency stop" })).toBeFocused();
  });

test("a stop lifted elsewhere takes its report with it", async ({ page, open }) => {
  await openSettings(page, open);
  await openRoute(page, { page: "security" });
  await main(page).getByRole("button", { name: "Emergency stop" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Stop everything" }).click();
  await expect(main(page)).toContainText("Emergency stop is on");
  await expect(main(page)).toContainText("Stopped 2 processes");
  await page.evaluate(() =>
    (window as HostWindow).__AIDEX_MOCK_HOST__!.invoke("rpc_call", { method: "emergency.resume" }),
  );
  // The next poll of the page sees it.
  await expect(main(page)).not.toContainText("Emergency stop is on", { timeout: 30_000 });
  await expect(main(page)).not.toContainText("Stopped 2 processes");
});

test("the settings open on Oh My Pi, in the order of the plan", async ({ page, open }) => {
  await openSettings(page, open);
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await expect(title(page)).toHaveText("Agents");
  await expect(main(page).getByRole("heading", { level: 2 }).first()).toHaveText("Oh My Pi");

  const nav = mainNavigation(page);
  const rows = await nav.getByRole("button").allTextContents();
  const order = [
    "Agents",
    "Models and providers",
    "Local models",
    "Overview",
    "Vault and secrets",
    "Sandbox and policies",
    "Approvals",
    "Appearance",
    "Shortcuts",
    "Storage and drive",
    "Updates",
    "Diagnostics",
  ];
  expect(rows.map((row) => row.trim()).filter((row) => order.some((name) => row.startsWith(name)))).toEqual(
    order.map((name) => expect.stringContaining(name)),
  );
});

test("Oh My Pi shows its source, version, account and limits", async ({ page, open }) => {
  await openSettings(page, open);
  await openRoute(page, { page: "agents" });
  await settled(page);
  const card = main(page).getByRole("region", { name: "Oh My Pi" });
  await expect(card).toContainText("Chosen in its settings");
  await expect(card).toContainText("18.8.7, tested with AiDEX");
  await expect(card).toContainText("Its sign-in is not checked");
  await expect(card).toContainText("OMP RPC");
  await expect(card).toContainText("Permissions: Supervised, Auto-accept edits, Full access");
  await expect(card).toContainText("Limitations");
  // The other agents follow it.
  await expect(main(page).getByRole("heading", { name: "Other agents" })).toBeVisible();
  await expect(main(page)).toContainText("AiDEX Native");
  await expect(main(page)).toContainText("Codex");
});

test("Oh My Pi can be added when the drive has none, and uses the one in AiDEX", async ({ page, open }) => {
  await openSettings(page, open, { scenario: "empty" });
  await openRoute(page, { page: "agents" });
  await settled(page);
  await main(page).getByRole("button", { name: "Add Oh My Pi" }).click();
  const card = main(page).getByRole("region", { name: "Oh My Pi" });
  await expect(card).toContainText("Comes with AiDEX");
  await card.getByRole("button", { name: "Configure Oh My Pi" }).click();
  await expect(main(page)).toContainText("This runtime uses the Oh My Pi that comes with AiDEX.");
  await expect(main(page)).not.toContainText("bundle:omp");
  await main(page).getByRole("button", { name: "Use another program" }).click();
  await expect(main(page).getByRole("textbox", { name: "Executable path" })).toBeVisible();
  await main(page).getByRole("button", { name: "Use the Oh My Pi that comes with AiDEX" }).click();
  await expect(main(page).getByRole("textbox", { name: "Executable path" })).toHaveCount(0);
});

test("the setup of Oh My Pi names the one in AiDEX in words", async ({ page, open }) => {
  await openSettings(page, open, { scenario: "empty" });
  await openRoute(page, { page: "models", tab: "providers" });
  await settled(page);
  await main(page).getByRole("button", { name: "Add provider" }).first().click();
  const wizard = page.getByRole("dialog");
  await wizard.getByRole("button", { name: /Oh My Pi/ }).click();
  await expect(wizard).toContainText("This runtime uses the Oh My Pi that comes with AiDEX.");
  await expect(wizard).not.toContainText("bundle:omp");
  await wizard.getByRole("button", { name: "Use another program" }).click();
  await expect(wizard.getByRole("textbox", { name: "Executable path" })).toHaveValue("");
  await wizard.getByRole("button", { name: "Use the Oh My Pi that comes with AiDEX" }).click();
  await expect(wizard.getByRole("textbox", { name: "Executable path" })).toHaveCount(0);
  await wizard.getByRole("button", { name: "Use another program" }).click();
  await wizard.getByRole("button", { name: "Add runtime" }).click();
  await expect(wizard).toContainText("Enter the program's path, or use the Oh My Pi that comes with AiDEX.");
  await wizard.getByRole("button", { name: "Use the Oh My Pi that comes with AiDEX" }).click();
  await wizard.screenshot({ path: path.join(shotsDir(1440, 900, "dark"), "settings", "wizard-omp.png") });
});

test("the search finds a setting and opens its section", async ({ page, open }) => {
  await openSettings(page, open);
  await openRoute(page, { page: "agents" });
  const search = page.getByRole("searchbox", { name: "Search settings" });
  await search.fill("passphrase");
  await mainNavigation(page).getByRole("button", { name: "Lock the vault" }).click();
  await expect(title(page)).toHaveText("Vault and secrets");
  await expect(search).toHaveValue("");

  await search.fill("density");
  await search.press("Enter");
  await expect(title(page)).toHaveText("Appearance");

  await search.fill("nothing like this");
  await expect(mainNavigation(page)).toContainText("No setting matches.");
  await search.press("Escape");
  await expect(mainNavigation(page).getByRole("button", { name: "Diagnostics" })).toBeVisible();
});

test("an emergency stop asks first, stops everything, and can be resumed", async ({ page, open }) => {
  await openSettings(page, open);
  await openRoute(page, { page: "security" });
  await settled(page);
  await main(page).getByRole("button", { name: "Emergency stop" }).click();
  const dialog = page.getByRole("dialog", { name: "Stop everything?" });
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(main(page)).not.toContainText("Emergency stop is on");

  await main(page).getByRole("button", { name: "Emergency stop" }).click();
  await dialog.getByRole("button", { name: "Stop everything" }).click();
  await expect(main(page)).toContainText(
    "Emergency stop is on. No agent or tool runs, and no model is asked, until you resume.",
  );
  await expect(main(page)).toContainText("Stopped 2 processes");
  await main(page).getByRole("button", { name: "Resume" }).click();
  await expect(main(page)).not.toContainText("Emergency stop is on");
  await expect(main(page).getByRole("button", { name: "Emergency stop" })).toBeFocused();
});

test("the default permission text says what Full access does on this drive", async ({ page, open }) => {
  await openSettings(page, open);
  await page.evaluate(() =>
    (window as HostWindow).__AIDEX_MOCK_HOST__!.respond("policy.show", {
      settings: { profile: "safe", host_trust: "known" },
      effective_profile: "safe",
    }),
  );
  await openRoute(page, { page: "security", tab: "sandbox" });
  await settled(page);
  await main(page).getByRole("combobox", { name: "Default permission for new conversations" }).click();
  await page.getByRole("option", { name: "Full access" }).click();
  await expect(main(page)).toContainText("because the drive uses the safe profile");
});

/** Each place of the settings, and what a locked drive, a failing read and a stopped Core say there. */
test("a locked vault is said, never shown as nothing there", async ({ page, open }) => {
  await openSettings(page, open, { scenario: "locked" });
  for (const [route, text] of [
    [{ page: "agents" }, "The drive is locked, so agent runtimes cannot be read."],
    [{ page: "security", tab: "vault" }, "The vault is locked"],
    [{ page: "security", tab: "approvals" }, "The vault is locked"],
    [{ page: "settings", tab: "appearance" }, "The drive is locked, so the appearance settings cannot be read."],
  ] as const)
    await test.step(JSON.stringify(route), async () => {
      await openRoute(page, route);
      await settled(page);
      await expect(main(page)).toContainText(text);
      await expect(main(page)).not.toContainText("Couldn't load this");
    });
});

test("a read that failed says so and offers to try again", async ({ page, open }) => {
  await openSettings(page, open);
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("policy.show", { times: 1 }));
  await openRoute(page, { page: "security" });
  await settled(page);
  const failed = main(page).getByRole("alert").filter({ hasText: "database disk image is malformed" });
  await expect(failed).toBeVisible();
  await failed.getByRole("button", { name: "Try again" }).click();
  await expect(main(page).getByRole("button", { name: "Emergency stop" })).toBeVisible();

  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("inference.catalog", { times: 1 }));
  await openRoute(page, { page: "models", tab: "local" });
  await settled(page);
  await expect(main(page)).toContainText("Couldn't load this");
  await expect(main(page)).not.toContainText("Import a GGUF model to use local chat.");
});

for (const scenario of ["stopped", "no-drive"] as const)
  test(`without AiDEX Core the settings say why: ${scenario}`, async ({ page, open }) => {
    await openSettings(page, open, { scenario });
    const why = scenario === "stopped" ? "AiDEX Core is not running" : "No AiDEX drive is selected";
    for (const route of [
      { page: "agents" },
      { page: "agent-config", id: "native" },
      { page: "models", tab: "providers" },
      { page: "models", tab: "local" },
      { page: "security" },
      { page: "security", tab: "vault" },
      { page: "settings", tab: "appearance" },
      { page: "settings", tab: "updates" },
    ] as const)
      await test.step(JSON.stringify(route), async () => {
        await openRoute(page, route);
        await settled(page);
        await expect(main(page)).toContainText(why);
        await expect(main(page)).not.toContainText("Loading");
        await expect(main(page).getByText(why)).toHaveCount(1);
      });
  });

for (const theme of ["dark", "light"] as const)
  test(`every settings screen looks right: ${theme}`, async ({ page, open }) => {
    test.setTimeout(120_000);
    await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
    await openSettings(page, open, { theme });
    const shots = path.join(shotsDir(1440, 900, theme), "settings");
    const shot = async (name: string) => {
      await settled(page);
      await page.screenshot({ path: path.join(shots, `${name}.png`), fullPage: true });
    };
    for (const [name, route] of [
      ["agents", { page: "agents" }],
      ["providers", { page: "models", tab: "providers", id: "runtime:omp" }],
      ["local", { page: "models", tab: "local" }],
      ["security", { page: "security" }],
      ["sandbox", { page: "security", tab: "sandbox" }],
      ["vault", { page: "security", tab: "vault" }],
      ["drive", { page: "settings", tab: "drive" }],
      ["updates", { page: "settings", tab: "updates" }],
      ["appearance", { page: "settings", tab: "appearance" }],
      ["shortcuts", { page: "settings", tab: "shortcuts" }],
      ["diagnostics", { page: "settings", tab: "diagnostics" }],
      ["approvals", { page: "security", tab: "approvals" }],
      ["agent-config", { page: "agent-config", id: "native" }],
    ] as const) {
      await openRoute(page, route);
      await shot(name);
    }
    await openRoute(page, { page: "security" });
    await main(page).getByRole("button", { name: "Emergency stop" }).click();
    await shot("emergency-confirm");
    await page.getByRole("button", { name: "Stop everything" }).click();
    await shot("emergency-stopped");
    await page.getByRole("searchbox", { name: "Search settings" }).fill("theme");
    await shot("search");
  });
