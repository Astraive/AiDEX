import path from "node:path";
import type { Locator, Page } from "@playwright/test";
import { accessibilityProblems, expect, pick, test } from "./gallery";

test.use({ section: "shell", viewport: { width: 1440, height: 900 } });

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const sidebar = (page: Page) => page.getByRole("navigation", { name: "Main navigation" });
const panel = (page: Page) => page.getByRole("complementary", { name: "Thread panel" });
const separator = (page: Page, name: string) => page.getByRole("separator", { name });
const width = async (target: Locator) => (await target.boundingBox())!.width;

/** The gallery is a `main` around the frame's own. */
const main = (page: Page) => page.locator("main main");

/** The gallery's settings come first on the page; the frame is as tall as the window. */
const showFrame = (page: Page) => page.evaluate(() => scrollTo(0, document.body.scrollHeight));

test("a row says in words what its thread is doing, and that it has news", async ({ gallery }) => {
  await expect(gallery.getByRole("button", { name: /^Fix the token refresh race.*Working for 42s$/ })).toBeVisible();
  await expect(gallery.getByRole("button", { name: /^Add rate limits.*Needs approval.*Unread$/ })).toBeVisible();
  await expect(gallery.getByRole("button", { name: /^Run the tests 1h Failed$/ })).toBeVisible();
  await expect(gallery.getByRole("button", { name: /^Pinned Explain exFAT/ })).toBeVisible();
  await expect(gallery.getByRole("alert").filter({ hasText: "Older chats could not be read." })).toBeVisible();
});

test("projects and groups fold, and the current thread is marked", async ({ gallery }) => {
  const threads = gallery.getByRole("list", { name: "finapp-web" });
  await expect(threads.locator("[aria-current=page]")).toHaveText(/^Fix the token refresh race/);
  const project = button(gallery, "finapp-web").first();
  await project.press("Enter");
  await expect(project).toHaveAttribute("aria-expanded", "false");
  await expect(threads).toHaveCount(0);
  await project.press("Enter");
  await threads.getByRole("button", { name: /^Run the tests/ }).click();
  await expect(threads.locator("[aria-current=page]")).toHaveText(/^Run the tests/);
});

test("a folded project says that a thread in it needs the user, also while its actions show", async ({ gallery }) => {
  const project = sidebar(gallery).getByRole("button", { name: /^lattice-graph/ });
  await expect(project).toHaveAttribute("aria-expanded", "false");
  await expect(project).toHaveAccessibleName("lattice-graph Needs approval");
  await expect(project.getByText("Needs approval")).toBeInViewport();
  await project.press("Enter");
  // The row of the thread says it now.
  await expect(project).toHaveAccessibleName("lattice-graph");
  await expect(gallery.getByRole("button", { name: /^Plan the graph sync Needs approval$/ })).toBeVisible();
  await project.press("Enter");
  await expect(button(gallery, "New thread in lattice-graph")).toBeVisible();
  await expect(project).toHaveAccessibleName("lattice-graph Needs approval");
});

test("a dragged thread is taken by what has a place for it, and by nothing else", async ({ gallery }) => {
  const nav = sidebar(gallery);
  const thread = nav.getByRole("button", { name: /^Run the tests/ });
  const other = nav.getByRole("listitem").filter({ has: button(gallery, "New thread in lattice-graph") });
  const drop = nav.getByRole("listitem").filter({ hasText: /^No project$/ });
  await expect(drop).toHaveCount(0);

  const dragOver = async (target: Locator) => {
    await thread.hover();
    await gallery.mouse.down();
    await target.hover();
    await target.hover();
  };
  await dragOver(other.first());
  await expect(drop).toBeVisible();
  await expect(other.first()).toHaveCSS("outline-style", "solid");
  await expect(drop).toHaveCSS("outline-style", "dashed");
  await gallery.mouse.up();
  await expect(nav.getByText("Moved Run the tests into lattice-graph")).toBeVisible();
  await expect(drop).toHaveCount(0);
  await expect(other.first()).toHaveCSS("outline-style", "none");

  await thread.dragTo(nav.getByRole("button", { name: /^old-drive/ }));
  await expect(nav.getByText("Moved Run the tests into lattice-graph")).toBeVisible();

  await thread.hover();
  await gallery.mouse.down();
  await other.first().hover();
  await drop.hover();
  await drop.hover();
  await expect(other.first()).toHaveCSS("outline-style", "dashed");
  await gallery.mouse.up();
  await expect(nav.getByText("Moved Run the tests out")).toBeVisible();
});

test("the sidebar is resized with the arrow keys and by dragging, and a double-click resets it", async ({ gallery }) => {
  const handle = separator(gallery, "Resize sidebar");
  await handle.focus();
  await gallery.keyboard.press("ArrowRight");
  await gallery.keyboard.press("Shift+ArrowRight");
  await expect(handle).toHaveAttribute("aria-valuenow", "296");
  expect(await width(sidebar(gallery))).toBe(296);
  await gallery.keyboard.press("Home");
  expect(await width(sidebar(gallery))).toBe(208);
  await gallery.keyboard.press("End");
  expect(await width(sidebar(gallery))).toBe(480);

  await showFrame(gallery);
  const box = (await handle.boundingBox())!;
  await gallery.mouse.move(box.x + box.width / 2, box.y + 300);
  await gallery.mouse.down();
  await gallery.mouse.move(box.x + box.width / 2 - 100, box.y + 300, { steps: 4 });
  await gallery.mouse.up();
  await expect(handle).toHaveAttribute("aria-valuenow", "380");
  await handle.dblclick();
  await expect(handle).toHaveAttribute("aria-valuenow", "256");
});

test("the panel opens on its tabs, is resized from its left edge, and can take the whole region", async ({ gallery }) => {
  await button(gallery, "Panel").click();
  await expect(panel(gallery).getByRole("tabpanel", { name: /^Changes/ })).toHaveText("Two files changed");
  await panel(gallery).getByRole("tab", { name: /^Changes/ }).press("ArrowRight");
  await expect(panel(gallery).getByRole("tabpanel", { name: "Plan and tasks" })).toHaveText("Nothing planned");

  const handle = separator(gallery, "Resize panel");
  const before = await width(panel(gallery));
  await handle.press("ArrowLeft");
  expect(await width(panel(gallery))).toBe(before + 8);
  await handle.press("End");
  // What the thread needs beside it stays free.
  expect(await width(main(gallery))).toBe(480);

  await button(gallery, "Use the full width").click();
  await expect(main(gallery)).toBeHidden();
  await expect(handle).toHaveCount(0);
  await button(gallery, "Show beside the thread").click();
  await expect(main(gallery)).toBeVisible();
  await button(gallery, "Close panel").click();
  await expect(panel(gallery)).toHaveCount(0);
  await expect(button(gallery, "Panel")).toBeFocused();
});

test.describe("in a narrow window", () => {
  test.use({ viewport: { width: 800, height: 600 } });

  test("Escape closes what the sidebar's menu and dialog opened before the sidebar", async ({ gallery }) => {
    await button(gallery, "Show sidebar").click();
    await expect(button(gallery, "Hide sidebar")).toBeFocused();
    await expect(separator(gallery, "Resize sidebar")).toHaveCount(0);
    await gallery.keyboard.press("F2");
    await expect(gallery.getByText(/^Layers:/)).toHaveText("Layers: 1 open, page free");
    const menuButton = button(gallery, "Sidebar menu");
    await menuButton.press("Enter");
    await expect(gallery.getByRole("menu")).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("menu")).toHaveCount(0);
    await expect(menuButton).toBeFocused();

    await gallery.keyboard.press("Enter");
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByRole("dialog").getByLabel("New name")).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("dialog")).toHaveCount(0);
    await expect(menuButton).toBeFocused();

    await gallery.keyboard.press("Escape");
    await expect(menuButton).not.toBeInViewport();
    await expect(button(gallery, "Show sidebar")).toBeFocused();
  });

  test("a floating panel keeps the thread out of reach until Escape or a press beside it", async ({ gallery }) => {
    const toggle = button(gallery, "Panel");
    const message = gallery.getByRole("textbox", { name: "Message" });
    await toggle.click();
    await expect(panel(gallery).getByRole("tab", { name: /^Changes/ })).toBeFocused();
    const box = (await message.boundingBox())!;
    await gallery.mouse.click(box.x + 20, box.y + box.height / 2);
    await expect(panel(gallery)).toHaveCount(0);
    // The press only closed the panel.
    await expect(toggle).toBeFocused();
    await toggle.click();
    await gallery.keyboard.press("Escape");
    await expect(panel(gallery)).toHaveCount(0);
    await expect(toggle).toBeFocused();
    await message.fill("Reachable again");
  });
});

for (const theme of ["Dark", "Light"]) {
  test(`has no accessibility problems (${theme.toLowerCase()})`, async ({ gallery }) => {
    await pick(gallery, theme);
    await button(gallery, "Panel").click();
    await showFrame(gallery);
    expect(await accessibilityProblems(gallery, "nav", "aside", "header")).toEqual([]);
    await gallery.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", `shell-${theme.toLowerCase()}.png`) });
  });
}
