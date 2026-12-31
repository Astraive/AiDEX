import type { Page } from "@playwright/test";
import type { Route } from "../src/lib/routes";
import {
  enterWorkspace,
  expect,
  mainNavigation,
  openRoute,
  settled,
  sidePanel,
  test,
  type HostWindow,
} from "./fixtures";

const heading = (page: Page) => page.getByRole("main").getByRole("heading", { level: 1 });
const thread = (page: Page, title: string) =>
  mainNavigation(page).getByRole("button", { name: new RegExp(`^(Pinned )?${title}`) });
const messageField = (page: Page) => page.getByRole("main").getByLabel("Message", { exact: true });

/** Runs a method of AiDEX Core the way another window of the same drive would. */
const elsewhere = (page: Page, method: string, params: Record<string, unknown>) =>
  page.evaluate(
    ([name, value]) =>
      (window as HostWindow).__AIDEX_MOCK_HOST__!.invoke("rpc_call", { method: name, params: value }) as Promise<unknown>,
    [method, params] as const,
  );
/** Has the running task of a thread ask the user something, as an external runtime does. */
const askQuestion = (page: Page, runId: string) =>
  page.evaluate((id) => (window as HostWindow).__AIDEX_MOCK_HOST__!.chat.question(id, "Which branch?"), runId);
const lockFromOutside = (page: Page) =>
  page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
const calls = (page: Page) => page.evaluate(() => [...(window as HostWindow).__AIDEX_MOCK_HOST__!.calls]);

const AGENT = "Fix token refresh race in the auth middleware";

/** Every page and tab of the app before it had one sidebar, and where each leads now. */
const oldRoutes: { route: Route; title: string; tab?: string; entry?: string }[] = [
  { route: { page: "home" }, title: "New thread", entry: "New thread" },
  { route: { page: "remote" }, title: "New thread", entry: "New thread" },
  { route: { page: "remote", tab: "sessions" }, title: "New thread", entry: "New thread" },
  { route: { page: "chat" }, title: "New thread", entry: "New thread" },
  { route: { page: "chat", id: "session_CHAT" }, title: "Explain exFAT journaling trade-offs" },
  { route: { page: "agent" }, title: "New thread", entry: "New thread" },
  { route: { page: "agent", id: "session_AGENT" }, title: AGENT },
  { route: { page: "execution" }, title: "New thread", tab: "Plan and tasks" },
  { route: { page: "execution", id: "session_AGENT" }, title: AGENT, tab: "Plan and tasks" },
  { route: { page: "execution", id: "session_AGENT", tab: "graph" }, title: AGENT, tab: "Plan and tasks" },
  { route: { page: "review" }, title: "New thread", tab: "Changes" },
  { route: { page: "review", id: "session_AGENT" }, title: AGENT, tab: "Changes" },
  { route: { page: "checkpoints", id: "session_AGENT" }, title: AGENT, tab: "Changes" },
  { route: { page: "history" }, title: "All threads", entry: "All threads" },
  { route: { page: "workspaces" }, title: "Projects" },
  { route: { page: "workspace-create" }, title: "Add project" },
  ...["overview", "files", "git", "environment", "sessions", "memory"].map((tab) => ({
    route: { page: "workspace" as const, id: "wsp_01FINAPP", tab },
    title: "finapp-web",
  })),
  ...["skills", "mcp", "plugins", "web"].map((tab) => ({
    route: { page: "extensions" as const, tab },
    title: "Plugins",
    entry: "Plugins",
  })),
  { route: { page: "agents" }, title: "Agents", entry: "Agents" },
  { route: { page: "agent-config", id: "native" }, title: "AiDEX Native", entry: "Agents" },
  { route: { page: "models" }, title: "Models and providers", entry: "Models and providers" },
  { route: { page: "models", tab: "local" }, title: "Local models", entry: "Local models" },
  { route: { page: "model", id: "anthropic/claude-sonnet" }, title: "Claude Sonnet", entry: "Models and providers" },
  { route: { page: "security" }, title: "Security overview", entry: "Overview" },
  { route: { page: "security", tab: "vault" }, title: "Vault and secrets", entry: "Vault and secrets" },
  { route: { page: "security", tab: "sandbox" }, title: "Sandbox and policies", entry: "Sandbox and policies" },
  { route: { page: "security", tab: "approvals" }, title: "Approvals", entry: "Approvals" },
  { route: { page: "settings" }, title: "Appearance", entry: "Appearance" },
  { route: { page: "settings", tab: "shortcuts" }, title: "Shortcuts", entry: "Shortcuts" },
  { route: { page: "settings", tab: "updates" }, title: "Updates", entry: "Updates" },
  { route: { page: "settings", tab: "diagnostics" }, title: "Diagnostics", entry: "Diagnostics" },
  { route: { page: "settings", tab: "drive" }, title: "Storage and drive", entry: "Storage and drive" },
];

test("every old route leads to its new place", async ({ page, open }) => {
  test.setTimeout(120_000);
  await page.setViewportSize({ width: 1440, height: 900 });
  await open({ scenario: "live" });
  await enterWorkspace(page);
  for (const { route, title, tab, entry } of oldRoutes)
    await test.step(JSON.stringify(route), async () => {
      await openRoute(page, route);
      await settled(page);
      await expect(heading(page)).toHaveText(title);
      if (tab) await expect(sidePanel(page).getByRole("tab", { name: tab })).toHaveAttribute("aria-selected", "true");
      if (entry) {
        const current = mainNavigation(page).locator("[aria-current=page]");
        await expect(current).toHaveCount(1);
        await expect(current).toContainText(entry);
      }
    });
});

test("the keyboard alone starts a thread, switches project, opens a panel tab and the settings", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await settled(page);

  // A new thread is ready to type in.
  await page.keyboard.press("Control+N");
  await expect(heading(page)).toHaveText("New thread");
  await expect(messageField(page)).toBeFocused();

  // Back into the sidebar, and on to the first thread of another project.
  const nav = mainNavigation(page);
  const project = nav.getByRole("button", { name: /^lattice-graph/ });
  const tabTo = async (target: ReturnType<Page["locator"]>, key: "Tab" | "Shift+Tab") => {
    for (let step = 0; step < 80; step++) {
      if (await target.evaluate((element) => element === document.activeElement)) return;
      await page.keyboard.press(key);
    }
    await expect(target).toBeFocused();
  };
  await tabTo(project, "Shift+Tab");
  await expect(project).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("Enter");
  await expect(project).toHaveAttribute("aria-expanded", "false");
  await expect(thread(page, "Plan the graph sync feature")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await tabTo(thread(page, "Plan the graph sync feature"), "Tab");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Plan the graph sync feature");
  await expect(thread(page, "Plan the graph sync feature")).toHaveAttribute("aria-current", "page");
  await settled(page);

  // The panel opens on its first tab, and the arrow keys go through the others.
  await page.keyboard.press("Control+Alt+B");
  await expect(sidePanel(page).getByRole("tab", { name: "Changes" })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  const plan = sidePanel(page).getByRole("tab", { name: "Plan and tasks" });
  await expect(plan).toBeFocused();
  await expect(plan).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Control+Alt+B");
  await expect(sidePanel(page)).toBeHidden();

  // Settings, a section of them, and back to the thread.
  await page.keyboard.press("Control+Comma");
  await expect(heading(page)).toHaveText("Agents");
  await expect(heading(page)).toBeFocused();
  await tabTo(nav.getByRole("button", { name: "Security overview" }).or(nav.getByRole("button", { name: "Overview" })), "Shift+Tab");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Security overview");
  await tabTo(nav.getByRole("button", { name: "Back to AiDEX" }), "Shift+Tab");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Plan the graph sync feature");
});

test("a new thread in a project has that project", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await mainNavigation(page).getByRole("button", { name: "New thread in lattice-graph" }).click();
  await expect(heading(page)).toHaveText("New thread");
  await expect(page.getByRole("button", { name: "Project: lattice-graph" })).toBeVisible();
  // Asked for again without one, it starts over.
  await messageField(page).fill("Something half written");
  await mainNavigation(page).getByRole("button", { name: /^New thread Ctrl/ }).click();
  await expect(messageField(page)).toHaveValue("");
  await expect(page.getByRole("button", { name: "No project context" })).toBeVisible();
});

test("the sidebar width set with the keys is saved and kept", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await settled(page);
  const nav = mainNavigation(page);
  const width = async () => Math.round((await nav.boundingBox())?.width ?? 0);
  expect(await width()).toBe(256);

  await page.getByRole("separator", { name: "Resize sidebar" }).focus();
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect.poll(width).toBe(296);
  await settled(page);
  expect(await calls(page)).toContain("appearance.set");
  expect(await elsewhere(page, "appearance.get", {})).toMatchObject({ sidebar_width: 296 });

  // The settings and every other page keep it.
  await openRoute(page, { page: "settings" });
  expect(await width()).toBe(296);

  await page.getByRole("separator", { name: "Resize sidebar" }).dblclick();
  await expect.poll(width).toBe(256);
});

for (const { item, toast, method } of [
  { item: ["Archive"], toast: "Archived", method: "conversation.unarchive" },
  { item: ["Mark as done"], toast: "Marked as done", method: "conversation.settle" },
  { item: ["Snooze", "Until tomorrow"], toast: "Snoozed", method: "conversation.snooze" },
])
  test(`${item[0].toLowerCase()} takes a thread out of the sidebar, and can be undone for a while`, async ({ page, open }) => {
    await open({ scenario: "live" });
    await enterWorkspace(page);
    const title = "Summarize sprint notes";
    const row = thread(page, title);
    const putAside = async () => {
      await row.hover();
      await page.getByRole("button", { name: `Options for ${title}` }).click();
      for (const name of item) await page.getByRole("menuitem", { name, exact: true }).click();
      await expect(row).toHaveCount(0);
    };
    const undo = page.getByRole("button", { name: "Undo" });

    await putAside();
    await expect(page.getByText(`${toast}: ${title}`).first()).toBeVisible();
    await undo.click();
    await expect(undo).toHaveCount(0);
    await expect(row).toBeVisible();
    expect((await calls(page)).filter((name) => name === method).length).toBeGreaterThan(0);

    // Left alone, the offer ends after 5 seconds and the thread stays away.
    await putAside();
    await expect(undo).toBeVisible();
    await page.mouse.move(700, 300);
    await page.waitForTimeout(4000);
    await expect(undo).toBeVisible();
    await expect(undo).toHaveCount(0, { timeout: 5000 });
    await expect(row).toHaveCount(0);
  });

test("a thread is pinned from the sidebar and unpinned among all threads", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const title = "Summarize sprint notes";
  const pinned = mainNavigation(page).getByRole("button", { name: new RegExp(`^Pinned ${title}`) });
  await expect(thread(page, title)).toBeVisible();
  await expect(pinned).toHaveCount(0);

  await thread(page, title).hover();
  await page.getByRole("button", { name: `Options for ${title}` }).click();
  await page.getByRole("menuitem", { name: "Pin", exact: true }).click();
  await expect(pinned).toBeVisible();

  await openRoute(page, { page: "history" });
  const row = page.getByRole("main").getByRole("listitem").filter({ hasText: title });
  await row.getByRole("button", { name: "Unpin", exact: true }).click();
  await expect(row.getByRole("button", { name: "Pin", exact: true })).toBeVisible();
  await expect(pinned).toHaveCount(0);
});

for (const { size, thread: title, card } of [
  { size: { width: 1440, height: 900 }, thread: AGENT, card: false },
  { size: { width: 1024, height: 700 }, thread: AGENT, card: false },
  { size: { width: 1024, height: 700 }, thread: "Run the tests before I open", card: true },
])
  test(`the offer to undo covers no ${card ? "decision" : "Stop"} at ${size.width}x${size.height}`, async ({ page, open }) => {
    await page.setViewportSize(size);
    await open({ scenario: "live" });
    await enterWorkspace(page);
    await thread(page, title).click();
    await settled(page);
    const aside = "Summarize sprint notes";
    await thread(page, aside).hover();
    await page.getByRole("button", { name: `Options for ${aside}` }).click();
    await page.getByRole("menuitem", { name: "Archive", exact: true }).click();
    const undo = page.getByRole("button", { name: "Undo" });
    await expect(undo).toBeInViewport();
    // Playwright presses what is shown at the middle of a button, and gives up when that is something else.
    for (const name of card ? [/^Approve/, /^Deny/] : [/^Stop$/])
      await page.getByRole("main").getByRole("button", { name }).last().click({ trial: true, timeout: 2000 });
    await expect(undo).toBeVisible();
  });

test("a thread that works or waits is not put aside, and its menu says why", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  for (const { title, reason } of [
    { title: AGENT, reason: "Possible once it has stopped working." },
    { title: "Run the tests before I open", reason: "Possible once you have answered its request." },
    { title: "Summarize sprint notes", reason: undefined },
  ]) {
    await thread(page, title).first().hover();
    await page.getByRole("button", { name: new RegExp(`^Options for ${title}`) }).click();
    for (const name of ["Mark as done", "Archive", "Delete"]) {
      const item = page.getByRole("menuitem", { name, exact: true });
      if (reason) {
        await expect(item).toBeDisabled();
        await expect(item).toHaveAccessibleDescription(reason);
      } else await expect(item).toBeEnabled();
    }
    // One that works can be snoozed: it comes back once it needs an answer.
    const snooze = page.getByRole("menuitem", { name: "Snooze", exact: true });
    if (reason?.includes("answered")) await expect(snooze).toBeDisabled();
    else await expect(snooze).toBeEnabled();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toHaveCount(0);
  }
});

test("a thread put aside comes back once its run needs the user", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const row = thread(page, AGENT);
  const putAside = async (method: string, more: Record<string, unknown> = {}) => {
    await expect(row).toBeVisible();
    await elsewhere(page, method, { id: "session_AGENT", command_id: method, ...more });
    await expect(row).toHaveCount(0);
  };
  await putAside("conversation.snooze", { until: Date.now() + 3_600_000 });
  await askQuestion(page, "run_AGENT");
  await expect(row).toHaveAccessibleName(/Working.* Unread$/);

  await putAside("conversation.archive");
  await page.evaluate(() =>
    (window as HostWindow).__AIDEX_MOCK_HOST__!.chat.ask("run_AGENT", {
      tool_name: "shell",
      arguments: { command: "bun test" },
      preview: null,
    }),
  );
  await expect(row).toHaveAccessibleName(/Needs approval.* Unread$/);
});

test("a folded project says that a thread in it needs approval or has news", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const nav = mainNavigation(page);
  const project = nav.getByRole("button", { name: /^finapp-web/ });
  await expect(project).toHaveAccessibleName("finapp-web");
  await expect(thread(page, "Run the tests before I open")).toContainText("Needs approval");
  await project.click();
  await expect(project).toHaveAttribute("aria-expanded", "false");
  await expect(project).toHaveAccessibleName("finapp-web Needs approval");

  const space = (await elsewhere(page, "space.create", { name: "Client work" })) as { id: string };
  await elsewhere(page, "space.add_conversation", { space_id: space.id, session_id: "session_CHAT" });
  await elsewhere(page, "conversation.mark_read", { id: "session_CHAT", unread: true, command_id: "news" });
  const folded = nav.getByRole("button", { name: /^Client work/ });
  await folded.click();
  await expect(folded).toHaveAccessibleName("Client work Unread");
});

test("the settings say how many requests wait for approval", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "settings" });
  const { total_approvals } = (await elsewhere(page, "approval.list", { status: "pending", limit: 1 })) as {
    total_approvals: number;
  };
  expect(total_approvals).toBeGreaterThan(0);
  const row = mainNavigation(page).getByRole("button", { name: /^Approvals/ });
  await expect(row).toHaveAccessibleName(`Approvals ${total_approvals} waiting`);
  await page.evaluate(() =>
    (window as HostWindow).__AIDEX_MOCK_HOST__!.chat.ask("run_AGENT", {
      tool_name: "shell",
      arguments: { command: "bun test" },
      preview: null,
    }),
  );
  await expect(row).toHaveAccessibleName(`Approvals ${total_approvals + 1} waiting`);
});

test("the details of a model open from its provider and lead back there", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "models", tab: "providers", id: "provider:anthropic" });
  await settled(page);
  await page.getByRole("button", { name: "Details of Claude Sonnet", exact: true }).click();
  await expect(heading(page)).toHaveText("Claude Sonnet");
  await expect(page.getByText("Context window")).toBeVisible();
  const current = mainNavigation(page).locator("[aria-current=page]");
  await expect(current).toHaveText("Models and providers");
  await page.getByRole("main").getByRole("button", { name: "Models and providers" }).click();
  await expect(heading(page)).toHaveText("Models and providers");
  await expect(page.getByRole("button", { name: "Details of Claude Sonnet", exact: true })).toBeVisible();
});

test("a thread put aside is found and brought back in All threads", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await elsewhere(page, "conversation.archive", { id: "session_CHAT", command_id: "elsewhere-1" });
  const row = thread(page, "Explain exFAT journaling trade-offs");
  await expect(row).toHaveCount(0);

  await mainNavigation(page).getByRole("button", { name: "All threads" }).click();
  await page.getByRole("radio", { name: "Archived" }).click();
  await expect(page.getByRole("main").getByRole("listitem")).toHaveCount(1);
  await page.getByRole("button", { name: "Unarchive" }).click();
  await expect(page.getByText("No archived threads.")).toBeVisible();
  await expect(row).toBeVisible();
});

test("what another window changes shows without asking again and again", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await settled(page);
  await elsewhere(page, "conversation.rename", { id: "session_CHAT", title: "Renamed elsewhere", command_id: "elsewhere-1" });
  await expect(thread(page, "Renamed elsewhere")).toBeVisible();
  await elsewhere(page, "conversation.mark_read", { id: "session_CHAT", unread: true, command_id: "elsewhere-2" });
  await expect(mainNavigation(page).getByRole("button", { name: /^Renamed elsewhere.* Unread$/ })).toBeVisible();

  const reads = async () => (await calls(page)).filter((name) => name === "conversation.list").length;
  await settled(page);
  const before = await reads();
  await page.waitForTimeout(3000);
  expect(await reads()).toBe(before);
});

test("rows say what a thread is doing", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await expect(thread(page, AGENT)).toContainText(/Working for \d+m/);
  await expect(thread(page, "Run the tests before I open")).toContainText("Needs approval");
  await expect(thread(page, "Upgrade Tauri")).toContainText("Failed");
  await expect(thread(page, "Summarize sprint notes")).not.toContainText(/Working|Needs|Failed|Finished|Paused/);
});

test("what has no feature yet is absent, and spaces show once there is one", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const nav = mainNavigation(page);
  await settled(page);
  await expect(nav.getByRole("group", { name: "Projects" })).toBeVisible();
  await expect(nav.getByRole("group", { name: "Chats" })).toBeVisible();
  for (const name of [/automations/i, /usage/i, /remote/i, /notifications/i, /coming soon/i])
    await expect(page.getByText(name)).toHaveCount(0);

  await openRoute(page, { page: "settings" });
  for (const name of [/themes/i, /notifications/i, /coming soon/i])
    await expect(nav.getByRole("button", { name })).toHaveCount(0);

  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await expect(nav.getByRole("group", { name: "Spaces" })).toHaveCount(0);
  const space = (await elsewhere(page, "space.create", { name: "Client work" })) as { id: string };
  await elsewhere(page, "space.add_conversation", { space_id: space.id, session_id: "session_CHAT" });
  await expect(nav.getByRole("group", { name: "Spaces" }).getByRole("button", { name: "Client work", exact: true })).toBeVisible();
  // Its thread is listed there and no longer among the chats.
  await expect(thread(page, "Explain exFAT journaling trade-offs")).toHaveCount(1);
  await expect(nav.getByRole("list", { name: "Client work" })).toContainText("Explain exFAT journaling trade-offs");
});

test("the drive is locked from the sidebar at once while nothing runs", async ({ page, open }) => {
  await open({ scenario: "empty" });
  await enterWorkspace(page);
  await settled(page);
  await mainNavigation(page).getByRole("button", { name: "Lock drive" }).click();
  await expect(mainNavigation(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: /continue/i })).toBeVisible();
});

test("locking the drive asks before it stops threads", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await settled(page);
  await expect(mainNavigation(page).getByRole("button", { name: /AIDEX Connected/ })).toBeVisible();
  const lock = mainNavigation(page).getByRole("button", { name: "Lock drive" });
  const question = page.getByRole("alertdialog", { name: "Lock the drive?" });
  await lock.click();
  await expect(question).toHaveAccessibleDescription(/^\d+ threads are working or wait for approval\. Locking the drive stops them\./);
  await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(question).toHaveCount(0);
  await expect(lock).toBeFocused();
  expect(await calls(page)).not.toContain("vault.lock");

  await lock.click();
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("vault.lock"));
  await question.getByRole("button", { name: "Lock drive" }).click();
  await expect(question.getByRole("alert")).toContainText("The drive could not be locked: ");
  await question.getByRole("button", { name: "Lock drive" }).click();
  // The app starts over, so nothing it had read stays.
  await expect(mainNavigation(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: /continue/i })).toBeVisible();
});

test("a locked drive says so in the sidebar, and is unlocked from there", async ({ page, open }) => {
  await open({ scenario: "locked" });
  await enterWorkspace(page);
  await settled(page);
  await expect(mainNavigation(page).getByText("Locked until the drive is unlocked")).toBeVisible();
  await mainNavigation(page).getByRole("button", { name: "Unlock drive" }).click();
  await expect(mainNavigation(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: /continue/i })).toBeVisible();
});

test("on a locked drive the page says so, and leads to the screen that unlocks it", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await thread(page, "Explain exFAT journaling trade-offs").click();
  await settled(page);
  const main = page.getByRole("main");
  await lockFromOutside(page);
  await expect(heading(page)).toHaveText("Locked thread");
  await expect(main.getByRole("heading", { name: "The drive is locked" })).toBeVisible();
  await expect(main.getByText("Unlock it to read this thread.")).toBeVisible();
  await expect(main.getByRole("alert")).toHaveCount(0);

  await page.keyboard.press("Control+N");
  await expect(heading(page)).toHaveText("New thread");
  await expect(main.getByText("Unlock it to start a thread.")).toBeVisible();
  await messageField(page).fill("Hello");
  await expect(main.getByText("Unlock the drive to send a message.")).toBeVisible();
  await main.getByRole("button", { name: "Go to unlock" }).click();
  await expect(mainNavigation(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: /continue/i })).toBeVisible();
});

test("during an emergency stop a message stays in its field, and sends once it is lifted", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await thread(page, "Explain exFAT journaling trade-offs").click();
  await settled(page);
  await elsewhere(page, "emergency.stop", {});
  const main = page.getByRole("main");
  await messageField(page).fill("And with a cache?");
  await messageField(page).press("Enter");
  await expect(main.getByText(/an emergency stop is in effect/i)).toBeInViewport();
  await expect(messageField(page)).toHaveValue("And with a cache?");

  await elsewhere(page, "emergency.resume", {});
  await messageField(page).press("Enter");
  await expect(messageField(page)).toHaveValue("");
  await expect(main.getByText("And with a cache?")).toBeVisible();
  await expect(main.getByText(/an emergency stop is in effect/i)).toHaveCount(0);
});

test("without AiDEX Core the start screen offers to start it", async ({ page, open }) => {
  await open({ scenario: "stopped" });
  await enterWorkspace(page);
  await settled(page);
  await expect(page.getByRole("main").getByRole("button", { name: "Start AiDEX Core" })).toBeVisible();
  await expect(page.getByRole("main").getByText(/Connect a provider/)).toHaveCount(0);
  await expect(mainNavigation(page).getByRole("button", { name: "Lock drive" })).toHaveCount(0);
});

for (const { name, width, height } of [
  { name: "1024x700", width: 1024, height: 700 },
  // 1440x900 and 1024x700 as the page sees them when it is zoomed to 200%.
  { name: "1440x900 at 200% zoom", width: 720, height: 450 },
  { name: "1024x700 at 200% zoom", width: 512, height: 350 },
])
  test(`sidebar, thread and panel all work at ${name}`, async ({ page, open }) => {
    await page.setViewportSize({ width, height });
    await open({ scenario: "live" });
    const show = page.getByRole("button", { name: "Show sidebar" });
    const docked = width >= 980;
    if (docked) await enterWorkspace(page);
    else {
      const next = page.getByRole("button", { name: /continue/i }).and(page.locator(":enabled"));
      await expect(async () => {
        if (await show.isVisible()) return;
        await next.first().click({ timeout: 500 });
        await expect(show).toBeVisible({ timeout: 1000 });
      }).toPass({ timeout: 20_000 });
      await show.click();
    }
    const nav = mainNavigation(page);
    await expect(nav).toBeVisible();
    // Everything is reached by scrolling the list, also in a short window.
    await thread(page, "Compare vector databases").click();
    await expect(heading(page)).toHaveText(/Compare vector databases/);
    if (!docked) await expect(nav).toBeHidden();

    // Chosen while it is shown already, a page also comes out from under the sidebar.
    await page.keyboard.press("Control+N");
    await expect(messageField(page)).toBeFocused();
    if (!docked) await show.click();
    await nav.getByRole("button", { name: /^New thread Ctrl/ }).click();
    if (!docked) await expect(nav).toBeHidden();
    await expect(messageField(page)).toBeFocused();

    const toggle = page.getByRole("button", { name: "Panel", exact: true });
    await toggle.click();
    await expect(sidePanel(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(sidePanel(page)).toBeHidden();
    await expect(toggle).toBeFocused();

    // Nothing is wider than the window.
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await expect(messageField(page)).toBeInViewport();
  });
