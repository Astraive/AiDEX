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
    await expect.poll(() => calls(page)).toContain("message.send");
    await expect(button(page, "Mode: Agent")).toBeVisible();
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
  await page.getByRole("button", { name: "Continue setup" }).click();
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

/** Answers these calls with these from the start of the next load. */
async function answers(page: Page, replies: Record<string, unknown>) {
  await page.addInitScript((given) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    for (const [method, reply] of Object.entries(given)) host.respond(method as never, reply as never);
  }, replies);
  await page.reload();
}

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const state = (page: Page, name: string) => main(page).getByRole("heading", { name, exact: true });
const nothingReady = "No model is ready yet";

/** From the first step of an empty drive: Oh My Pi, no model, one project. */
async function ompAndProject(page: Page) {
  await button(page, "Add Oh My Pi").click();
  await expect(heading(page)).toHaveText("Add a model");
  await button(page, "Skip this step").click();
  await page.getByRole("textbox", { name: "Project name" }).fill("notes");
  await button(page, "Add project").click();
  await expect(heading(page)).toHaveText("Start your first thread");
}

async function chooseFirstModel(page: Page) {
  await page.getByRole("button", { name: /^Model:/ }).click();
  await page.getByRole("option").first().click();
}

test("a drive left without a vault says so instead of ticking the passphrase", async ({ page, open }) => {
  await open({ scenario: "setup", persist: true });
  await button(page, "Continue without a vault").click();
  await expect(heading(page)).toHaveText("Create your passphrase");
  await expect(main(page)).toContainText("Step 2 of 6");
  await expect(main(page)).toContainText("This drive has no vault yet");
  await expect(button(page, "Add Oh My Pi")).toHaveCount(0);
  await expect(button(page, "Skip this step")).toHaveCount(0);
  await shoot(page, "no-vault");

  await button(page, "Skip setup").click();
  await expect(state(page, "This drive has no vault yet")).toBeVisible();
  await expect(state(page, nothingReady)).toHaveCount(0);
  await button(page, "Continue setup").click();
  await button(page, "Create a passphrase").click();
  await expect(button(page, "Create vault")).toBeVisible();
});

test("a vault that cannot be used is named in the heading", async ({ page, open }) => {
  await open({ scenario: "live" });
  await answers(page, {
    "vault.status": { state: "unavailable", reason: "vault_corrupt", message: "the vault file cannot be read" },
  });
  await expect(heading(page)).toHaveText("Your drive's vault cannot be used");
  await expect(main(page)).not.toContainText("Checking the vault");
});

test("a drive with only Oh My Pi can send with it", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await ompAndProject(page);
  await expect(main(page)).not.toContainText("Add a model first");

  await button(page, "Skip setup").click();
  await expect(state(page, "What would you like to work on?")).toBeVisible();
  await expect(state(page, nothingReady)).toHaveCount(0);
  await expect(main(page)).toContainText("Choose a model below to start.");
  await expect(main(page)).not.toContainText("Choose a model to start chatting");
  await main(page).getByRole("list", { name: "Projects" }).getByRole("button", { name: /^notes/ }).click();
  await chooseFirstModel(page);
  await page.getByRole("textbox", { name: "Message" }).fill("Hi");
  await expect(button(page, "Send")).toBeEnabled();

  await button(page, "Continue setup").click();
  await button(page, "Skip this step").click();
  await page.getByRole("textbox", { name: "Message" }).fill("Hi");
  await button(page, "Send").click();
  await expect.poll(() => calls(page)).toContain("message.send");
  await expect(button(page, "Mode: Agent")).toBeVisible();
});

for (const [kind, title] of [
  ["offline_refused", "AiDEX is offline, so Anthropic cannot list its models"],
  ["unavailable", "Anthropic could not list its models"],
] as const)
  test(`a provider with a key that is ${kind} is not reported as missing`, async ({ page, open }) => {
    await open({ scenario: "live" });
    await answers(page, {
      "model.list": {
        models: [],
        failures: [{ provider_id: "anthropic", kind, message: "no answer" }],
        default_model: { provider_id: "anthropic", model_id: "claude-sonnet" },
        network: "online",
      },
      "runtime.list": { runtimes: [] },
    });
    await expect(state(page, title)).toBeVisible();
    await expect(state(page, nothingReady)).toHaveCount(0);
    await expect(button(page, "Try again")).toBeVisible();
    await shoot(page, `home-${kind}`);
  });

test("setup says why a provider lists nothing", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await answers(page, {
    "model.list": {
      models: [],
      failures: [{ provider_id: "anthropic", kind: "unavailable", message: "no answer" }],
      default_model: null,
      network: "online",
    },
  });
  await button(page, "Skip this step").click();
  await expect(main(page)).toContainText("anthropic could not list its models.");
});

test("home says models could not be read rather than that none is set up", async ({ page, open, problems }) => {
  await open({ scenario: "errors" });
  await expect(state(page, "Your models could not be read")).toBeVisible();
  await expect(state(page, nothingReady)).toHaveCount(0);
  await expect(button(page, "Try again")).toBeVisible();
  problems.length = 0;
});

test("setup left at the project step can be continued from home", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await button(page, "Add Oh My Pi").click();
  await addProviderKey(page);
  await expect(heading(page)).toHaveText("Open a project");
  await button(page, "Skip setup").click();
  await expect(main(page)).toContainText("No projects yet.");
  await page.reload();
  await button(page, "Continue setup").click();
  await expect(heading(page)).toHaveText("Open a project");
});

test("following a link of the guide comes back to it", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await answers(page, {
    "model.list": {
      models: [],
      failures: [{ provider_id: "anthropic", kind: "unauthorized", message: "401" }],
      default_model: null,
      network: "online",
    },
  });
  await button(page, "Add Oh My Pi").click();
  const link = page.getByRole("button", { name: "Open anthropic settings" });
  await link.click();
  await expect(mainNavigation(page)).toHaveAccessibleName("Settings");
  await button(page, "Back to AiDEX").click();
  await expect(heading(page)).toHaveText("Add a model");
  await link.click();
  await expect(mainNavigation(page)).toHaveAccessibleName("Settings");
  await reloadKeeps(page, "Add a model");
});

test("a first message that could not be sent leaves setup unfinished", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await ompAndProject(page);
  await chooseFirstModel(page);
  await page.getByRole("textbox", { name: "Message" }).fill("Hi there");
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("conversation.create", { times: 5 }));
  await button(page, "Send").click();
  await expect(main(page).getByRole("alert")).toBeVisible();
  await expect(button(page, "Continue setup")).toBeVisible();
  await reloadKeeps(page, "Start your first thread");
});

test("a project that was created but not selected is not asked for again", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await button(page, "Skip this step").click();
  await button(page, "Skip this step").click();
  await expect(heading(page)).toHaveText("Open a project");
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("workspace.select"));
  await page.getByRole("textbox", { name: "Project name" }).fill("notes");
  await button(page, "Add project").click();
  await expect(heading(page)).toHaveText("Start your first thread");
  await expect(page.getByRole("combobox", { name: "Project" })).toContainText("notes");
});

test("a drive that does not list its threads still opens", async ({ page, open }) => {
  await open({ scenario: "live" });
  await page.addInitScript(() => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    const invoke = host.invoke.bind(host);
    host.invoke = (command, args) =>
      args?.method === "conversation.list" ? new Promise(() => undefined) : invoke(command, args);
  });
  await page.reload();
  await expect(mainNavigation(page)).toBeVisible({ timeout: 30_000 });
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

/** What a check of Oh My Pi returns. */
const ompCheck = (status: string, installed = true) => ({
  id: "omp",
  installed,
  protocol_ready: false,
  authenticated: false,
  status,
  executable_source: "bundle",
  version: null,
  compatibility: null,
  tested_version: null,
  problem: null,
  limitations: [],
});

for (const [status, installed] of [
  ["integrity_failed", true],
  ["binary_missing", false],
  ["auth_required", true],
] as const)
  test(`a chosen agent that reports ${status} is not treated as ready`, async ({ page, open }) => {
    await open({ scenario: "empty", persist: true });
    await ompAndProject(page);
    await answers(page, { "runtime.health": ompCheck(status, installed) });
    await button(page, "Skip this step").click();
    await expect(heading(page)).toHaveText("Start your first thread");

    await chooseFirstModel(page);
    await page.getByRole("textbox", { name: "Message" }).fill("Hi");
    await expect(button(page, "Send")).toBeDisabled();
    await expect(main(page)).toContainText("Oh My Pi cannot run yet.");

    await button(page, "Skip setup").click();
    await expect(state(page, "Oh My Pi cannot run yet")).toBeVisible();
    await expect(state(page, "What would you like to work on?")).toHaveCount(0);
    await page.getByRole("textbox", { name: "Message" }).fill("Hi");
    await expect(button(page, "Send")).toBeDisabled();
    await shoot(page, `home-chosen-${status}`);
    expect(await calls(page)).not.toContain("conversation.create");
  });

test("the Oh My Pi step says it did not answer, and names offline", async ({ page, open }) => {
  await open({ scenario: "empty", persist: true });
  await button(page, "Add Oh My Pi").click();
  await expect(heading(page)).toHaveText("Add a model");
  await answers(page, { "runtime.health": ompCheck("installed_auth_unverified") });
  await expect(heading(page)).toHaveText("Check Oh My Pi");
  await expect(main(page)).toContainText("Oh My Pi did not answer the check.");
  await answers(page, {
    "runtime.health": ompCheck("installed_auth_unverified"),
    "network.status": { network: "offline", offline: true },
  });
  await expect(main(page)).toContainText("AiDEX is offline, so Oh My Pi could not be checked.");
});
