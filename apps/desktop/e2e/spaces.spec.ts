import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import {
  enterWorkspace,
  expect,
  mainNavigation,
  openRoute,
  settled,
  shotsDir,
  sizes,
  test,
  type HostWindow,
} from "./fixtures";

/** Runs a method of AiDEX Core the way another window of the same drive would. */
const elsewhere = <Result = unknown>(page: Page, method: string, params: Record<string, unknown> = {}) =>
  page.evaluate(
    ([name, value]) =>
      (window as HostWindow).__AIDEX_MOCK_HOST__!.invoke("rpc_call", { method: name, params: value }) as Promise<unknown>,
    [method, params] as const,
  ) as Promise<Result>;
const spoil = (page: Page, id: string) =>
  page.evaluate((space) => (window as HostWindow).__AIDEX_MOCK_HOST__!.spoilSpace(space), id);

type Listed = { sessions: { id: string; title?: string; space_id?: string }[]; total_sessions: number };
const threadsIn = async (page: Page, space_id: string) =>
  (await elsewhere<Listed>(page, "conversation.list", { space_id })).sessions.map(({ id }) => id).sort();

const LAUNCH = "spc_01LAUNCH";
const RESEARCH = "spc_01RESEARCH";
const NOTES = "Summarize sprint notes";

const main = (page: Page) => page.getByRole("main");
const group = (page: Page, name: string) => mainNavigation(page).getByRole("group", { name, exact: true });
/** A space in the sidebar; its name is followed by what its folded threads need. */
const branch = (page: Page, name: string) => group(page, "Spaces").getByRole("button", { name: new RegExp(`^${name}`) });
const threadsOf = (page: Page, space: string) => group(page, "Spaces").getByRole("list", { name: space, exact: true });
const row = (within: Locator, title: string) => within.getByRole("button", { name: new RegExp(`^${title}`) });
const pageTitle = (page: Page) => main(page).getByRole("heading", { level: 1 });
const menuItem = (page: Page, name: string) => page.getByRole("menuitem", { name, exact: true });
const alert = (page: Page) => page.getByRole("alertdialog");

/** Opens the menu of a thread or a space, also where its button only shows under the pointer. */
async function openMenu(page: Page, within: Locator, name: string): Promise<void> {
  const button = within.getByRole("button", { name: `Options for ${name}`, exact: true });
  await button.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menu").first()).toBeVisible();
}

async function moveByMenu(page: Page, within: Locator, thread: string, space: string): Promise<void> {
  await openMenu(page, within, thread);
  await menuItem(page, "Move to space").press("ArrowRight");
  await menuItem(page, space).click();
}

/** Drags a row with the pointer, step by step, so that what shows during the drag can be looked at. */
async function dragOver(page: Page, from: Locator, onto: Locator): Promise<void> {
  await from.hover();
  const start = (await from.boundingBox())!;
  await page.mouse.down();
  // The places that take the thread only show once the drag has begun, and move the rows below them.
  await page.mouse.move(start.x + 20, start.y - 12, { steps: 3 });
  await onto.hover();
  await onto.hover();
}

/** With a dialog open, only of the dialog: the page under it is out of reach, and is looked at on its own. */
async function seriousProblems(page: Page): Promise<string[]> {
  const dialog = "[role=dialog], [role=alertdialog]";
  const axe = new AxeBuilder({ page });
  if (await page.locator(dialog).count()) axe.include(dialog);
  const { violations } = await axe.analyze();
  return violations
    .filter(({ impact }) => impact === "serious" || impact === "critical")
    .flatMap(({ id, nodes }) => nodes.map(({ html }) => `${id}: ${html}`));
}

test("a space is created, a thread starts in it, and it is edited", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await group(page, "Spaces").getByRole("button", { name: "New space" }).click();
  await expect(pageTitle(page)).toHaveText("New space");
  const create = main(page).getByRole("button", { name: "Create space" });
  await create.click();
  await expect(main(page).getByText("Give the space a name.")).toBeVisible();

  await main(page).getByRole("textbox", { name: "Name" }).fill("product LAUNCH");
  await create.click();
  await expect(main(page).getByText("Another space has this name. Choose a different one.")).toBeVisible();

  await main(page).getByRole("textbox", { name: "Name" }).fill("  Garden plans ");
  await main(page).getByRole("radiogroup", { name: "Icon" }).getByRole("radio", { name: "Home" }).click();
  await main(page).getByRole("radiogroup", { name: "Color" }).getByRole("radio", { name: "Teal" }).click();
  await main(page).getByRole("textbox", { name: "Instructions" }).fill("Metric units only.");
  await create.click();

  await expect(pageTitle(page)).toHaveText("Garden plans");
  await expect(branch(page, "Garden plans")).toBeVisible();
  await expect(main(page).getByText("Metric units only.")).toBeVisible();
  await expect(main(page).getByText(/gives them no access to files/)).toBeVisible();
  // The new space is there to start a thread in, so the user can type at once.
  const composer = main(page).getByRole("textbox", { name: "New thread in Garden plans" });
  await expect(composer).toBeFocused();
  await page.keyboard.type("Which beans grow in the shade?");
  await page.keyboard.press("Enter");
  await expect(pageTitle(page)).toHaveText(/Which beans grow in the shade/);
  await expect(row(threadsOf(page, "Garden plans"), "Which beans grow in the shade")).toHaveAttribute("aria-current", "page");

  // The crumb of the thread leads back to its space.
  await page.getByRole("navigation", { name: "Location" }).getByRole("button", { name: "Garden plans" }).click();
  await expect(pageTitle(page)).toBeFocused();
  await expect(row(main(page), "Which beans grow in the shade")).toBeVisible();
  await page.getByRole("tab", { name: "Settings" }).click();
  const save = main(page).getByRole("button", { name: "Save changes" });
  await expect(save).toBeDisabled();
  await main(page).getByRole("textbox", { name: "Name" }).fill("Kitchen garden");
  await main(page).getByRole("combobox", { name: "Mode" }).click();
  await page.getByRole("option", { name: "Plan", exact: true }).click();
  await main(page).getByRole("checkbox", { name: "research-notes" }).click();
  await save.click();
  await expect(page.getByText("Space saved")).toBeVisible();
  await expect(branch(page, "Kitchen garden")).toBeVisible();
  const { spaces } = await elsewhere<{ spaces: { id: string; name: string }[] }>(page, "space.list");
  const { id } = spaces.find(({ name }) => name === "Kitchen garden")!;
  expect(await elsewhere(page, "space.get", { id })).toMatchObject({
    icon: "home",
    color: "chart-3",
    instructions: "Metric units only.",
    defaults: { mode: "plan", provider_id: null },
    workspace_ids: ["wsp_01NOTES"],
    conversations: 1,
  });

  // A new thread starts with what was chosen.
  await page.getByRole("tab", { name: "Threads" }).click();
  await expect(main(page).getByRole("button", { name: "Mode: Plan" })).toBeVisible();
  await expect(main(page).getByRole("button", { name: "Project: research-notes" })).toBeVisible();
});

test("threads are moved with the menu, and that is undone", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await moveByMenu(page, group(page, "Chats"), NOTES, "Product launch");
  await expect(row(threadsOf(page, "Product launch"), NOTES)).toBeVisible();
  await expect(row(group(page, "Chats"), NOTES)).toHaveCount(0);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(row(group(page, "Chats"), NOTES)).toBeVisible();
  expect(await threadsIn(page, LAUNCH)).toEqual(["session_RELEASE"]);

  await openMenu(page, threadsOf(page, "Product launch"), "Write release notes for 0.1.0");
  await menuItem(page, "Remove from space").click();
  await expect(row(threadsOf(page, "Product launch"), "Write release notes")).toHaveCount(0);
  await expect(row(group(page, "Projects"), "Write release notes")).toBeVisible();

  // One that is under way stays where it is, and says why.
  await openMenu(page, group(page, "Projects"), "Fix token refresh race in the auth middleware");
  await expect(menuItem(page, "Move to space")).toBeDisabled();
  await expect(menuItem(page, "Move to space")).toHaveAccessibleDescription("Possible once it has stopped working.");
});

test("a thread is moved without a pointer", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await settled(page);
  await row(group(page, "Chats"), NOTES).focus();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: `Options for ${NOTES}` })).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.type("move");
  await expect(menuItem(page, "Move to space")).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.type("graph");
  await expect(menuItem(page, "Graph research")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(row(threadsOf(page, "Graph research"), NOTES)).toBeVisible();
  expect(await threadsIn(page, RESEARCH)).toEqual(["session_NOTES", "session_STORES"]);
  // The row is gone from where the focus was, so the one that took its place has it.
  await expect
    .poll(() => group(page, "Chats").evaluate((chats) => chats.contains(document.activeElement)))
    .toBe(true);
});

test("threads are moved by dragging them onto a space and out of it", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await settled(page);
  const out = group(page, "Spaces").getByText("Remove from space");
  await dragOver(page, row(group(page, "Chats"), NOTES), branch(page, "Graph research"));
  await expect(out).toHaveCount(0);
  await page.mouse.up();
  await expect(row(threadsOf(page, "Graph research"), NOTES)).toBeVisible();
  await expect(page.getByText(`Moved to Graph research: ${NOTES}`)).toBeVisible();

  // Onto a thread in a space counts as onto the space.
  await dragOver(
    page,
    row(threadsOf(page, "Graph research"), NOTES),
    row(threadsOf(page, "Product launch"), "Write release notes"),
  );
  await expect(out).toBeVisible();
  await page.mouse.up();
  await expect(row(threadsOf(page, "Product launch"), NOTES)).toBeVisible();
  await expect(out).toHaveCount(0);

  await dragOver(page, row(threadsOf(page, "Product launch"), NOTES), out);
  await page.mouse.up();
  await expect(row(group(page, "Chats"), NOTES)).toBeVisible();
  expect(await threadsIn(page, LAUNCH)).toEqual(["session_RELEASE"]);

  // One that is under way is refused in words.
  await dragOver(page, row(group(page, "Projects"), "Pinned Fix token refresh race"), branch(page, "Graph research"));
  await page.mouse.up();
  await expect(page.getByText(/working or waiting for you cannot change spaces/)).toBeVisible();
  expect(await threadsIn(page, RESEARCH)).toEqual(["session_STORES"]);
});

test("several threads are added at once, and one leaves again", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: RESEARCH, tab: "threads" });
  await main(page).getByRole("button", { name: "Add threads" }).click();
  const dialog = page.getByRole("dialog", { name: "Add threads to Graph research" });
  await expect(dialog.getByRole("checkbox", { name: "Compare vector databases" })).toHaveCount(0);
  await expect(dialog.getByRole("checkbox", { name: "Fix token refresh race" })).toBeDisabled();
  await dialog.getByRole("checkbox", { name: NOTES }).click();
  await dialog.getByRole("searchbox", { name: "Search threads" }).fill("graph sync");
  await dialog.getByRole("checkbox", { name: "Plan the graph sync feature" }).click();
  await dialog.getByRole("button", { name: "Add 2 threads" }).click();
  await expect(dialog).toHaveCount(0);
  const list = main(page).getByRole("list", { name: "Threads in Graph research" });
  await expect(list.getByRole("listitem")).toHaveCount(3);

  await openMenu(page, list, NOTES);
  await menuItem(page, "Remove from space").click();
  await expect(list.getByRole("listitem")).toHaveCount(2);
  expect(await threadsIn(page, RESEARCH)).toEqual(["session_PLAN", "session_STORES"]);
});

test("a new space is made for a thread from its menu", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openMenu(page, group(page, "Chats"), NOTES);
  await menuItem(page, "Move to space").press("ArrowRight");
  await menuItem(page, "New space…").click();
  await expect(main(page).getByText(`“${NOTES}” moves into it.`)).toBeVisible();
  await main(page).getByRole("textbox", { name: "Name" }).fill("Sprints");
  await page.keyboard.press("Enter");
  await expect(pageTitle(page)).toHaveText("Sprints");
  await expect(row(threadsOf(page, "Sprints"), NOTES)).toBeVisible();
});

test("a space is archived, its threads stay in reach, and it is restored", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openMenu(page, group(page, "Spaces"), "Product launch");
  await menuItem(page, "Archive").click();
  await expect(branch(page, "Product launch")).toHaveCount(0);
  await expect(row(group(page, "Projects"), "Write release notes")).toBeVisible();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(row(threadsOf(page, "Product launch"), "Write release notes")).toBeVisible();

  await group(page, "Spaces").getByRole("button", { name: "All spaces" }).click();
  const archived = main(page).getByRole("list", { name: "Archived spaces" });
  await expect(archived.getByRole("listitem")).toHaveCount(1);
  await row(archived, "Team offsite").click();
  await expect(main(page).getByText("This space is archived. Restore it to start threads in it.")).toBeVisible();
  await expect(main(page).getByRole("textbox")).toHaveCount(0);
  await expect(main(page).getByRole("button", { name: "Add threads" })).toHaveCount(0);
  await main(page).getByRole("button", { name: "Restore", exact: true }).click();
  await expect(main(page).getByRole("textbox", { name: "New thread in Team offsite" })).toBeVisible();
  await expect(branch(page, "Team offsite")).toBeVisible();
});

test("deleting a space keeps its threads unless the user asks for more, and says so", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await elsewhere(page, "space.add_conversation", { space_id: RESEARCH, session_id: "session_NOTES" });
  await expect(row(threadsOf(page, "Graph research"), NOTES)).toBeVisible();

  await openMenu(page, group(page, "Spaces"), "Graph research");
  await menuItem(page, "Delete…").click();
  await expect(alert(page)).toHaveAccessibleName("Delete Graph research?");
  await expect(alert(page)).toContainText(
    "The space, its instructions and its settings are deleted for good. Projects and their files are kept.",
  );
  await expect(alert(page).getByRole("radio", { name: /^Keep the 2 threads/ })).toBeChecked();
  await expect(alert(page).getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(alert(page)).toHaveCount(0);
  await expect(branch(page, "Graph research")).toBeVisible();

  await openMenu(page, group(page, "Spaces"), "Graph research");
  await menuItem(page, "Delete…").click();
  await alert(page).getByRole("button", { name: "Delete space", exact: true }).click();
  await expect(branch(page, "Graph research")).toHaveCount(0);
  await expect(row(group(page, "Chats"), NOTES)).toBeVisible();
  await expect(row(group(page, "Chats"), "Compare vector databases")).toBeVisible();
  // The space that took its place in the list has the focus.
  await expect(branch(page, "Product launch")).toBeFocused();
});

test("deleting the threads too needs an answer about exactly these threads", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: LAUNCH, tab: "settings" });
  const ask = main(page).getByRole("button", { name: "Delete space…" });
  await ask.click();
  await alert(page).getByRole("radio", { name: /^Delete the thread too/ }).click();
  // Another window adds a thread while the question is open.
  await elsewhere(page, "space.add_conversation", { space_id: LAUNCH, session_id: "session_NOTES" });
  await alert(page).getByRole("button", { name: "Delete space and 1 thread" }).click();
  await expect(alert(page)).toContainText("The threads in this space changed. Check again before you delete them.");
  await expect(alert(page).getByRole("radio", { name: /^Keep the 2 threads/ })).toBeChecked();
  expect(await threadsIn(page, LAUNCH)).toHaveLength(2);

  await alert(page).getByRole("radio", { name: /^Delete the 2 threads too/ }).click();
  await alert(page).getByRole("button", { name: "Delete space and 2 threads" }).click();
  await expect(alert(page)).toHaveCount(0);
  await expect(pageTitle(page)).toHaveText("Spaces");
  const { sessions } = await elsewhere<Listed>(page, "conversation.list");
  expect(sessions.map(({ id }) => id)).not.toContain("session_NOTES");
  expect(sessions.map(({ id }) => id)).not.toContain("session_RELEASE");
});

test("a space that another window changes is up to date here", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const { id } = await elsewhere<{ id: string }>(page, "space.create", { name: "Client work" });
  await expect(branch(page, "Client work")).toBeVisible();
  await elsewhere(page, "space.update", { id, expected_revision: 1, patch: { name: "Client projects" } });
  await expect(branch(page, "Client projects")).toBeVisible();
  await elsewhere(page, "space.archive", { id });
  await expect(branch(page, "Client projects")).toHaveCount(0);

  await openRoute(page, { page: "space", id: LAUNCH, tab: "settings" });
  const name = main(page).getByRole("textbox", { name: "Name" });
  const instructions = main(page).getByRole("textbox", { name: "Instructions" });
  await elsewhere(page, "space.update", { id: LAUNCH, expected_revision: 1, patch: { name: "Launch" } });
  await expect(name).toHaveValue("Launch");

  // What was typed is not lost, nor does it undo what the other window saved.
  await instructions.fill("Be brief.");
  await elsewhere(page, "space.update", { id: LAUNCH, expected_revision: 2, patch: { name: "Launch day" } });
  await expect(main(page).getByText("The space was changed in another window.")).toBeVisible();
  await expect(main(page).getByRole("button", { name: "Save changes" })).toBeDisabled();
  await main(page).getByRole("button", { name: "Keep my changes" }).click();
  await expect(name).toHaveValue("Launch day");
  await expect(instructions).toHaveValue("Be brief.");
  await main(page).getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("Space saved")).toBeVisible();
  expect(await elsewhere(page, "space.get", { id: LAUNCH })).toMatchObject({ name: "Launch day", instructions: "Be brief." });

  await elsewhere(page, "space.delete", { id: LAUNCH });
  await expect(main(page).getByRole("heading", { name: "This space is not on the drive" })).toBeVisible();
});

test("a message that could not be sent is tried again in the same thread", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const { total_sessions } = await elsewhere<Listed>(page, "conversation.list");
  await group(page, "Spaces").getByRole("button", { name: "New thread in Graph research" }).click();
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("message.send"));
  const composer = main(page).getByRole("textbox", { name: "New thread in Graph research" });
  await expect(composer).toBeFocused();
  await page.keyboard.type("Compare graph stores");
  await page.keyboard.press("Enter");
  await expect(main(page).getByRole("alert").filter({ hasText: "The message was not sent" })).toBeVisible();
  // A look at the settings loses neither the text nor the thread.
  await page.getByRole("tab", { name: "Settings" }).click();
  await page.getByRole("tab", { name: "Threads" }).click();
  await expect(composer).toHaveValue("Compare graph stores");
  await composer.press("Enter");
  await expect(pageTitle(page)).toHaveText(/Compare graph stores/);
  expect((await elsewhere<Listed>(page, "conversation.list")).total_sessions).toBe(total_sessions + 1);
  expect(await threadsIn(page, RESEARCH)).toHaveLength(2);
});

test("a plan or an agent waits for a project", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const { id } = await elsewhere<{ id: string }>(page, "space.create", { name: "Loose ends", defaults: { mode: "agent" } });
  await openRoute(page, { page: "space", id });
  await main(page).getByRole("textbox", { name: "New thread in Loose ends" }).fill("Tidy up");
  await expect(main(page).getByText("Choose a project. An agent works in one.")).toBeVisible();
  await expect(main(page).getByText(/^Permission: /)).toBeVisible();
  await main(page).getByRole("button", { name: "No project" }).click();
  await page.getByRole("menuitemradio", { name: "research-notes" }).click();
  await expect(main(page).getByText("Choose a project.")).toHaveCount(0);
  await main(page).getByRole("button", { name: "Start thread" }).click();
  await expect(row(threadsOf(page, "Loose ends"), "Tidy up")).toBeVisible();
  const { sessions } = await elsewhere<{ sessions: { mode: string; workspace_id: string }[] }>(page, "conversation.list", {
    space_id: id,
  });
  expect(sessions).toMatchObject([{ mode: "agent", workspace_id: "wsp_01NOTES" }]);
});

test("a space that cannot be read says so and can only be deleted", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await spoil(page, LAUNCH);
  await elsewhere(page, "conversation.mark_read", { id: "session_CHAT", unread: true, command_id: "news" });
  const damaged = group(page, "Spaces").getByRole("button", { name: "Space that cannot be read" });
  await expect(damaged).toBeVisible();
  await expect(row(group(page, "Projects"), "Write release notes")).toBeVisible();
  await damaged.click();
  await expect(main(page).getByRole("heading", { name: "This space cannot be read" })).toBeVisible();
  await main(page).getByRole("button", { name: "Delete space…" }).click();
  await expect(alert(page)).toContainText("Its thread is kept, under Projects or Chats.");
  await alert(page).getByRole("button", { name: "Delete space", exact: true }).click();
  await expect(damaged).toHaveCount(0);
  await expect(row(group(page, "Projects"), "Write release notes")).toBeVisible();
});

test("a locked drive shows no space, and says why a project shows no threads", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: LAUNCH, tab: "threads" });
  await expect(pageTitle(page)).toHaveText("Product launch");
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await expect(main(page).getByText("Unlock the drive to open this space.")).toBeVisible();
  await expect(page.getByText("Product launch")).toHaveCount(0);
  await expect(group(page, "Spaces")).toHaveCount(0);
  const project = group(page, "Projects").getByRole("button", { name: "finapp-web", exact: true });
  if ((await project.getAttribute("aria-expanded")) === "false") await project.click();
  await expect(group(page, "Projects").getByRole("list", { name: "finapp-web" })).toContainText(
    "Locked until the drive is unlocked",
  );
});

for (const { width, height } of sizes)
  for (const theme of ["dark", "light"] as const)
    test(`the screens of the spaces look right and have no serious problem (${width}x${height}, ${theme})`, async ({
      page,
      open,
    }) => {
      test.setTimeout(120_000);
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
      await open({ scenario: "live", theme });
      await enterWorkspace(page);
      const check = async (name: string) => {
        await settled(page);
        await page.screenshot({ path: `${shotsDir(width, height, theme)}/${name}.png` });
        expect(await seriousProblems(page), name).toEqual([]);
      };
      await openRoute(page, { page: "space", id: LAUNCH, tab: "threads" });
      await check("space");
      await main(page).getByRole("button", { name: "Project: aidex" }).click();
      await check("space-project-menu");
      await page.keyboard.press("Escape");
      await main(page).getByRole("button", { name: "Add threads" }).click();
      await page.getByRole("dialog").getByRole("checkbox", { name: NOTES }).click();
      await check("space-add-threads");
      await page.keyboard.press("Escape");
      await openRoute(page, { page: "space", id: LAUNCH, tab: "settings" });
      await check("space-settings");
      await main(page).getByRole("textbox", { name: "Instructions" }).fill("Be brief.");
      const save = main(page).getByRole("button", { name: "Save changes" });
      await save.scrollIntoViewIfNeeded();
      await main(page).getByRole("button", { name: "Delete space…" }).scrollIntoViewIfNeeded();
      await check("space-settings-end");
      await main(page).getByRole("button", { name: "Delete space…" }).click();
      await check("space-delete");
      await page.keyboard.press("Escape");
      await openRoute(page, { page: "spaces" });
      await check("spaces");
      await openRoute(page, { page: "space-create", id: "session_NOTES" });
      await check("space-create");
      await openRoute(page, { page: "space", id: "spc_01OFFSITE", tab: "threads" });
      await check("space-archived");
      if (width < 1100) return;
      await openMenu(page, group(page, "Chats"), NOTES);
      await menuItem(page, "Move to space").press("ArrowRight");
      await check("space-move-menu");
      await page.keyboard.press("Escape");
      await page.keyboard.press("Escape");
      await dragOver(page, row(threadsOf(page, "Product launch"), "Write release notes"), branch(page, "Graph research"));
      await check("space-drag");
      await page.mouse.up();
    });
