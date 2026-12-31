import AxeBuilder from "@axe-core/playwright";
import type { RpcMethod } from "@aidex/client/rpc";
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

// It only says that something hangs: on a busy machine, looking at a screen takes seconds.
test.describe.configure({ timeout: 180_000 });

/** Runs a method of AiDEX Core the way another window of the same drive would. */
const elsewhere = <Result = unknown>(page: Page, method: string, params: Record<string, unknown> = {}) =>
  page.evaluate(
    ([name, value]) =>
      (window as HostWindow).__AIDEX_MOCK_HOST__!.invoke("rpc_call", { method: name, params: value }) as Promise<unknown>,
    [method, params] as const,
  ) as Promise<Result>;
/** Fails the calls of `method` from now on, or no more of them. */
const failing = (page: Page, method: RpcMethod, fails: boolean) =>
  page.evaluate(
    ([name, times]) => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail(name, { times }),
    [method, fails ? Infinity : 0] as const,
  );
/** Keeps `method` waiting for its answer until the returned function is called. */
async function hold(page: Page, method: RpcMethod): Promise<() => Promise<void>> {
  const letGo = await page.evaluateHandle((held) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    const { invoke } = host;
    let release = () => {};
    const released = new Promise<void>((resolve) => (release = resolve));
    host.invoke = async (command, args) => {
      if (args?.method === held) await released;
      return invoke(command, args);
    };
    return () => {
      host.invoke = invoke;
      release();
    };
  }, method);
  return () => letGo.evaluate((release) => release());
}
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
/** A notification. Its text is on the page once more for a while, hidden, for screen readers to say. */
const toast = (page: Page, text: string | RegExp) => page.getByRole("region", { name: "Notifications" }).getByText(text);
const tab = (page: Page, name: string) => page.getByRole("tab", { name, exact: true });
const newThreadIn = (page: Page, space: string) => main(page).getByRole("textbox", { name: `New thread in ${space}` });
/** Has every window read its lists again, as it does when a thread changes. */
const changeSomething = (page: Page) =>
  elsewhere(page, "conversation.mark_read", { id: "session_CHAT", unread: true, command_id: crypto.randomUUID() });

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
  await expect(toast(page, "Space saved")).toBeVisible();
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
  await expect(toast(page, `Moved to Graph research: ${NOTES}`)).toBeVisible();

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
  await expect(toast(page, /working or waiting for you cannot change spaces/)).toBeVisible();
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

test("the dialog that adds threads says why there are none", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: RESEARCH, tab: "threads" });
  await failing(page, "conversation.list", true);
  await changeSomething(page);
  await expect(main(page).getByText(/^The threads could not be read: /)).toBeVisible();
  await main(page).getByRole("button", { name: "Add threads" }).click();
  const dialog = page.getByRole("dialog", { name: "Add threads to Graph research" });
  await expect(dialog.getByText(/^The threads could not be read: /)).toBeVisible();
  await expect(dialog.getByText("in this space already")).toHaveCount(0);
  await failing(page, "conversation.list", false);
  await changeSomething(page);
  await expect(dialog.getByRole("checkbox", { name: NOTES })).toBeVisible();
});

test("a new drive has no threads to add, and says so", async ({ page, open }) => {
  await open({ scenario: "empty" });
  await enterWorkspace(page);
  const { id } = await elsewhere<{ id: string }>(page, "space.create", { name: "First steps" });
  await openRoute(page, { page: "space", id, tab: "threads" });
  await main(page).getByRole("button", { name: "Add threads" }).click();
  const dialog = page.getByRole("dialog", { name: "Add threads to First steps" });
  await expect(dialog.getByText("There are no threads to add yet.")).toBeVisible();
  const { id: session_id } = await elsewhere<{ id: string }>(page, "conversation.create", {
    title: "Elsewhere",
    workspace_id: null,
    mode: "chat",
    provider_id: "anthropic",
    model_id: "claude-sonnet",
    runtime_id: null,
    permission_mode: "supervised",
  });
  await expect(dialog.getByRole("checkbox", { name: "Elsewhere" })).toBeVisible();
  await elsewhere(page, "space.add_conversation", { space_id: id, session_id });
  await expect(dialog.getByText("Every thread that is not archived is in this space already.")).toBeVisible();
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
  await main(page).getByRole("button", { name: "Restore", exact: true }).press("Enter");
  // The button is gone, and the user can go on where it was.
  await expect(newThreadIn(page, "Team offsite")).toBeFocused();
  await expect(branch(page, "Team offsite")).toBeVisible();

  // In the list of all spaces, a space goes from one list to the other, and the focus to what took its place.
  await openRoute(page, { page: "spaces" });
  const current = main(page).getByRole("list", { name: "Spaces", exact: true });
  await openMenu(page, current, "Product launch");
  await menuItem(page, "Archive").press("Enter");
  await expect(row(archived, "Product launch")).toBeVisible();
  await expect.poll(() => current.evaluate((list) => list.contains(document.activeElement))).toBe(true);
  await openMenu(page, archived, "Product launch");
  await menuItem(page, "Restore").press("Enter");
  await expect(archived).toHaveCount(0);
  await expect.poll(() => current.evaluate((list) => list.contains(document.activeElement))).toBe(true);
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

test("a thread that was deleted with its space does not stay open", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  // An archived one, which the sidebar does not list, although it is open.
  await elsewhere(page, "conversation.archive", { id: "session_RELEASE", command_id: "away" });
  await expect(row(threadsOf(page, "Product launch"), "Write release notes")).toHaveCount(0);
  await openRoute(page, { page: "agent", id: "session_RELEASE" });
  await expect(pageTitle(page)).toHaveText(/Write release notes/);
  await openMenu(page, group(page, "Spaces"), "Product launch");
  await menuItem(page, "Delete…").click();
  await alert(page).getByRole("radio", { name: /^Delete the thread too/ }).click();
  await alert(page).getByRole("button", { name: "Delete space and 1 thread" }).click();
  await expect(alert(page)).toHaveCount(0);
  // A new thread is there instead, to type into at once.
  await expect(main(page).getByRole("textbox", { name: "Message" })).toBeFocused();
  await expect(page.getByText("not found")).toHaveCount(0);
});

test("a thread that is kept when its space is deleted stays open", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await row(threadsOf(page, "Product launch"), "Write release notes").click();
  await expect(pageTitle(page)).toHaveText(/Write release notes/);
  await openMenu(page, group(page, "Spaces"), "Product launch");
  await menuItem(page, "Delete…").click();
  await alert(page).getByRole("button", { name: "Delete space", exact: true }).click();
  await expect(alert(page)).toHaveCount(0);
  await expect(pageTitle(page)).toHaveText(/Write release notes/);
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
  await main(page).getByRole("button", { name: "Keep my changes" }).click();
  await expect(name).toHaveValue("Launch day");
  await expect(instructions).toHaveValue("Be brief.");
  await main(page).getByRole("button", { name: "Save changes" }).click();
  await expect(toast(page, "Space saved")).toBeVisible();
  expect(await elsewhere(page, "space.get", { id: LAUNCH })).toMatchObject({ name: "Launch day", instructions: "Be brief." });

  await elsewhere(page, "space.delete", { id: LAUNCH });
  await expect(main(page).getByRole("heading", { name: "This space is not on the drive" })).toBeVisible();
});

test("what is typed into the settings is kept until it is saved or discarded", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: RESEARCH, tab: "settings" });
  const instructions = main(page).getByRole("textbox", { name: "Instructions" });
  await instructions.fill("Cite every source.");
  await tab(page, "Threads").click();
  await tab(page, "Settings").click();
  await expect(instructions).toHaveValue("Cite every source.");
  await group(page, "Spaces").getByRole("button", { name: "New thread in Graph research" }).click();
  await expect(newThreadIn(page, "Graph research")).toBeFocused();
  await tab(page, "Settings").click();
  await expect(instructions).toHaveValue("Cite every source.");

  // The page reads the space again on every change; when that fails, it stays, and so does the focus.
  await instructions.focus();
  await failing(page, "space.get", true);
  await changeSomething(page);
  const problem = main(page).getByRole("alert").filter({ hasText: "The space could not be read again" });
  await expect(problem).toBeVisible();
  await expect(instructions).toBeFocused();
  await page.keyboard.press("End");
  await page.keyboard.type(" Twice.");
  await problem.getByRole("button", { name: "Try again" }).press("Enter");
  // A read still to come would take the button away before it is pressed.
  await settled(page);
  await expect(problem).toBeVisible();
  await failing(page, "space.get", false);
  await problem.getByRole("button", { name: "Try again" }).press("Enter");
  await expect(problem).toHaveCount(0);
  await expect(pageTitle(page)).toBeFocused();
  await expect(instructions).toHaveValue("Cite every source. Twice.");

  // Locked, the drive shows nothing of the space, and has it all again once another window unlocked it.
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await expect(main(page).getByText("what you have not sent or saved here is lost")).toBeVisible();
  await expect(instructions).toHaveCount(0);
  await elsewhere(page, "vault.unlock", { passphrase: "any" });
  await expect(instructions).toHaveValue("Cite every source. Twice.", { timeout: 30_000 });

  // Left while it is being saved, and refused: the page says so, and the text is still there.
  const letGo = await hold(page, "space.update");
  await failing(page, "space.update", true);
  await main(page).getByRole("button", { name: "Save changes" }).click();
  await tab(page, "Threads").click();
  await letGo();
  await expect(toast(page, /^Graph research was not saved: /)).toBeVisible();
  await tab(page, "Settings").click();
  await expect(instructions).toHaveValue("Cite every source. Twice.");
  await failing(page, "space.update", false);
  await main(page).getByRole("button", { name: "Save changes" }).click();
  await expect(toast(page, "Space saved")).toBeVisible();
  expect(await elsewhere(page, "space.get", { id: RESEARCH })).toMatchObject({ instructions: "Cite every source. Twice." });
});

test("the focus stays with the form while it is saved", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: LAUNCH, tab: "settings" });
  const name = main(page).getByRole("textbox", { name: "Name" });
  await name.fill("Launch");
  const letGo = await hold(page, "space.update");
  await name.press("Enter");
  await expect(name).toBeDisabled();
  await expect(name).not.toBeFocused();
  await letGo();
  await expect(toast(page, "Space saved")).toBeVisible();
  await expect(name).toBeFocused();

  // A question about the other window goes once it is answered, and leads on to saving.
  await name.fill("Launch day");
  await elsewhere(page, "space.update", { id: LAUNCH, expected_revision: 2, patch: { instructions: "Be kind." } });
  await main(page).getByRole("button", { name: "Keep my changes" }).press("Enter");
  await expect(main(page).getByRole("button", { name: "Save changes" })).toBeFocused();
  await expect(name).toHaveValue("Launch day");
  const discard = main(page).getByRole("button", { name: "Discard changes" });
  await discard.press("Enter");
  await expect(name).toHaveValue("Launch");
  await expect(discard).toBeFocused();
});

test("a space that is not saved says why where the user is looking", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: LAUNCH, tab: "settings" });
  const name = main(page).getByRole("textbox", { name: "Name" });
  const save = main(page).getByRole("button", { name: "Save changes" });
  const keep = main(page).getByRole("button", { name: "Keep my changes" });
  // The form is longer than the window: at the button, the name is out of view, and the other way round.
  await name.fill("Graph research");
  await expect(save).not.toBeInViewport();
  await save.click();
  await expect(main(page).getByText("Another space has this name. Choose a different one.")).toBeInViewport({ ratio: 1 });
  await expect(name).toBeFocused();

  // Another window changed the space, and what it is now cannot be read.
  await name.fill("Launch");
  await failing(page, "space.get", true);
  await elsewhere(page, "space.update", { id: LAUNCH, expected_revision: 1, patch: { instructions: "Be kind." } });
  await save.click();
  const changed = main(page).getByRole("alert").filter({ hasText: "changed in another window since you opened it" });
  await expect(changed).toBeInViewport({ ratio: 1 });
  await expect(save).toBeInViewport({ ratio: 1 });
  await failing(page, "space.get", false);
  await save.click();
  await expect(keep).toBeInViewport({ ratio: 1 });
  await expect(changed).toHaveCount(0);

  // Enter in the name field saves too, and leads to the question as long as that is open.
  await name.focus();
  await expect(keep).not.toBeInViewport();
  await name.press("Enter");
  await expect(keep).toBeFocused();
  await expect(keep).toBeInViewport({ ratio: 1 });
  await keep.press("Enter");
  await expect(save).toBeFocused();
  await expect(name).toHaveValue("Launch");

  await failing(page, "space.update", true);
  await name.press("Enter");
  await expect(main(page).getByRole("alert")).toBeInViewport({ ratio: 1 });
  await failing(page, "space.update", false);
  await save.click();
  await expect(toast(page, "Space saved")).toBeVisible();
  expect(await elsewhere(page, "space.get", { id: LAUNCH })).toMatchObject({ name: "Launch", instructions: "Be kind." });
});

test("what fails after the user left the page of a space is there again", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: RESEARCH });
  const composer = newThreadIn(page, "Graph research");
  const leave = async () => {
    await row(group(page, "Chats"), NOTES).click();
    await expect(pageTitle(page)).toHaveText(NOTES);
  };
  const sendMessage = await hold(page, "message.send");
  await failing(page, "message.send", true);
  await composer.fill("Compare graph stores");
  await composer.press("Enter");
  await expect(composer).toBeDisabled();
  await leave();
  await sendMessage();
  await expect(toast(page, /^The message in Graph research was not sent: /)).toBeVisible();
  await expect(pageTitle(page)).toHaveText(NOTES);
  await openRoute(page, { page: "space", id: RESEARCH });
  await expect(composer).toHaveValue("Compare graph stores");
  await expect(main(page).getByRole("alert").filter({ hasText: "The message was not sent" })).toBeVisible();

  // It goes to the thread it was tried in, and once it arrived there is nothing left of it here.
  await failing(page, "message.send", false);
  const sendAgain = await hold(page, "message.send");
  await composer.press("Enter");
  await leave();
  await openRoute(page, { page: "space", id: RESEARCH });
  await expect(composer).toBeDisabled();
  await sendAgain();
  await expect(toast(page, "Message sent to “Compare graph stores”.")).toBeVisible();
  await expect(composer).toHaveValue("");
  await expect(composer).toBeEnabled();
  expect(await threadsIn(page, RESEARCH)).toHaveLength(2);

  await tab(page, "Settings").click();
  const instructions = main(page).getByRole("textbox", { name: "Instructions" });
  await instructions.fill("Cite every source.");
  const saveSettings = await hold(page, "space.update");
  await failing(page, "space.update", true);
  await main(page).getByRole("button", { name: "Save changes" }).click();
  await expect(instructions).toBeDisabled();
  await leave();
  await saveSettings();
  await expect(toast(page, /^Graph research was not saved: /)).toBeVisible();
  await openRoute(page, { page: "space", id: RESEARCH, tab: "settings" });
  await expect(instructions).toHaveValue("Cite every source.");
});

test("a space that is still being created leaves the user where they went", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const createAndLeave = async (name: string) => {
    await openRoute(page, { page: "space-create" });
    const letGo = await hold(page, "space.create");
    await main(page).getByRole("textbox", { name: "Name" }).fill(name);
    await main(page).getByRole("button", { name: "Create space" }).click();
    await row(group(page, "Chats"), NOTES).click();
    await expect(pageTitle(page)).toHaveText(NOTES);
    await letGo();
  };
  await createAndLeave("Garden plans");
  await expect(toast(page, "Created: Garden plans")).toBeVisible();
  await expect(branch(page, "Garden plans")).toBeVisible();
  await expect(pageTitle(page)).toHaveText(NOTES);

  await failing(page, "space.create", true);
  await createAndLeave("Kitchen garden");
  await expect(toast(page, /^Kitchen garden was not created: /)).toBeVisible();
  await expect(pageTitle(page)).toHaveText(NOTES);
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

test("a message goes to a new thread when the one it was tried in is not for it", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: RESEARCH });
  const composer = newThreadIn(page, "Graph research");
  const problem = main(page).getByRole("alert").filter({ hasText: "The message was not sent" });
  /** Tries to send `text`, and returns the ids of the threads in the space after that failed. */
  const tryToSend = async (text: string) => {
    await failing(page, "message.send", true);
    await composer.fill(text);
    await composer.press("Enter");
    await expect(problem).toBeVisible();
    await expect(composer).toBeFocused();
    await failing(page, "message.send", false);
    return threadsIn(page, RESEARCH);
  };
  const first = await tryToSend("Compare graph stores");
  expect(first).toHaveLength(2);

  // Another text goes to the same empty thread, which takes its name.
  expect(await tryToSend("Which store is the fastest?")).toEqual(first);
  await expect(row(main(page), "Which store is the fastest")).toBeVisible();
  await expect(row(main(page), "Compare graph stores")).toHaveCount(0);

  // Moved out of the space meanwhile, it is left alone.
  const [tried] = first.filter((id) => id !== "session_STORES");
  await elsewhere(page, "space.remove_conversation", { space_id: RESEARCH, session_id: tried });
  await expect(row(main(page), "Which store is the fastest")).toHaveCount(0);
  const second = await tryToSend("Which store is the fastest?");
  expect(second).toHaveLength(2);
  expect(second).not.toContain(tried);

  // Deleted meanwhile, it does not stand in the way.
  await openMenu(page, threadsOf(page, "Graph research"), "Which store is the fastest?");
  await menuItem(page, "Delete").click();
  await alert(page).getByRole("button", { name: "Delete thread" }).click();
  await expect(alert(page)).toHaveCount(0);
  await composer.press("Enter");
  await expect(pageTitle(page)).toHaveText(/Which store is the fastest/);
  expect(await threadsIn(page, RESEARCH)).toHaveLength(2);
});

test("a message is sent once, whatever the user looks at meanwhile", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  await openRoute(page, { page: "space", id: RESEARCH });
  const composer = newThreadIn(page, "Graph research");
  const letGo = await hold(page, "conversation.create");
  await composer.fill("Only once please");
  await composer.press("Enter");
  await tab(page, "Settings").click();
  await tab(page, "Threads").click();
  await expect(composer).toHaveValue("Only once please");
  await expect(composer).toBeDisabled();
  await letGo();
  await expect(pageTitle(page)).toHaveText(/Only once please/);
  expect(await threadsIn(page, RESEARCH)).toHaveLength(2);

  // Sent while the user is still in the settings, the message does not take them away.
  await openRoute(page, { page: "space", id: RESEARCH });
  const letGoAgain = await hold(page, "conversation.create");
  await composer.fill("And another one");
  await composer.press("Enter");
  await tab(page, "Settings").click();
  await letGoAgain();
  await expect(toast(page, "Message sent to “And another one”.")).toBeVisible();
  await tab(page, "Threads").click();
  await expect(composer).toHaveValue("");
  await expect(composer).toBeEnabled();
  expect(await threadsIn(page, RESEARCH)).toHaveLength(3);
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
  // Not even while the space cannot be read for another reason.
  await failing(page, "space.get", true);
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  const problem = main(page).getByRole("alert").filter({ hasText: "The space could not be read: " });
  await expect(problem).toBeVisible();
  await expect(page.getByText("Product launch")).toHaveCount(0);
  // A read still to come would take the button away before it is pressed.
  await settled(page);
  await failing(page, "space.get", false);
  await problem.getByRole("button", { name: "Try again" }).click();
  await expect(main(page).getByText("Unlock the drive to open this space.")).toBeVisible();
  await expect(page.getByText("Product launch")).toHaveCount(0);
  await expect(group(page, "Spaces")).toHaveCount(0);
  const project = group(page, "Projects").getByRole("button", { name: "finapp-web", exact: true });
  if ((await project.getAttribute("aria-expanded")) === "false") await project.click();
  await expect(group(page, "Projects").getByRole("list", { name: "finapp-web" })).toContainText(
    "Locked until the drive is unlocked",
  );
});

test("a page says that it is loading only while it is", async ({ page, open }) => {
  await open({ scenario: "live" });
  await enterWorkspace(page);
  const letGo = await hold(page, "conversation.list");
  await openRoute(page, { page: "space", id: RESEARCH, tab: "threads" });
  await expect(main(page).getByText("Loading…")).toBeVisible();
  await letGo();
  await expect(main(page).getByRole("list", { name: "Threads in Graph research" })).toBeVisible();
  await expect(main(page).getByText("Loading…")).toHaveCount(0);

  // More threads than a page has: the buttons stay in place, and the focus on them.
  await page.evaluate(async (space_id) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    for (let count = 1; count <= 60; count += 1) {
      const params = {
        title: `Reading list ${count}`,
        workspace_id: null,
        mode: "chat",
        provider_id: "anthropic",
        model_id: "claude-sonnet",
        permission_mode: "supervised",
        space_id,
      };
      await host.invoke("rpc_call", { method: "conversation.create", params });
    }
  }, RESEARCH);
  await expect(main(page).getByText("1–50 of 61")).toBeVisible();
  const letGoOfPage = await hold(page, "conversation.list");
  const next = main(page).getByRole("button", { name: "Next page" });
  await next.press("Enter");
  await expect(main(page).getByText("Loading…")).toBeVisible();
  await letGoOfPage();
  await expect(main(page).getByText("51–61 of 61")).toBeVisible();
  await expect(next).toBeFocused();
});

for (const scenario of ["stopped", "no-drive"] as const)
  test(`without AiDEX Core a space does not pretend to load (${scenario})`, async ({ page, open }) => {
    await open({ scenario });
    await enterWorkspace(page);
    for (const route of [{ page: "space", id: LAUNCH }, { page: "spaces" }] as const) {
      await openRoute(page, route);
      await settled(page);
      await expect(main(page).getByText(/^(AiDEX Core is not running|No AiDEX drive is selected)/)).toBeVisible();
      await expect(main(page).getByText("Loading…")).toHaveCount(0);
    }
  });

for (const theme of ["dark", "light"] as const)
  test(`a space that cannot be shown or read again has no serious problem either (${theme})`, async ({ page, open }) => {
    const [{ width, height }] = sizes;
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
    await open({ scenario: "live", theme });
    await enterWorkspace(page);
    const check = async (name: string) => {
      await settled(page);
      await page.screenshot({ path: `${shotsDir(width, height, theme)}/${name}.png` });
      expect(await seriousProblems(page), name).toEqual([]);
    };
    await spoil(page, LAUNCH);
    await changeSomething(page);
    await openRoute(page, { page: "spaces" });
    await expect(main(page).getByRole("list", { name: "Spaces that cannot be read" })).toBeVisible();
    await check("spaces-unreadable");
    await openRoute(page, { page: "space", id: LAUNCH });
    await expect(main(page).getByRole("heading", { name: "This space cannot be read" })).toBeVisible();
    await check("space-unreadable");
    await openRoute(page, { page: "space", id: RESEARCH, tab: "settings" });
    await main(page).getByRole("textbox", { name: "Instructions" }).fill("Cite every source.");
    await failing(page, "space.get", true);
    await changeSomething(page);
    await expect(main(page).getByText("could not be read again")).toBeVisible();
    await check("space-stale");
    await failing(page, "space.get", false);
    await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
    await expect(main(page).getByText("Unlock the drive to open this space.")).toBeVisible();
    await check("space-locked");
  });

for (const { width, height } of sizes)
  for (const theme of ["dark", "light"] as const)
    test(`the screens of the spaces look right and have no serious problem (${width}x${height}, ${theme})`, async ({
      page,
      open,
    }) => {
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
