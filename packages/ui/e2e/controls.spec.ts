import path from "node:path";
import { accessibilityProblems, expect, pick, test } from "./gallery";

test.use({ section: "controls" });

test("a button takes a press from the pointer, Enter and Space, and stays ready while a promise runs", async ({ gallery }) => {
  const button = gallery.getByRole("button", { name: /^Pressed/ });
  await button.click();
  await expect(button).toHaveText("Pressed 1");
  await button.press("Enter");
  await expect(button).toHaveText("Pressed 2");
  await button.press("Space");
  await expect(button).toHaveText("Pressed 3");
  await expect(button).not.toHaveAttribute("aria-busy");
});

test("a button kept focusable while disabled ignores presses", async ({ gallery }) => {
  const waiting = gallery.getByRole("button", { name: "Waiting" });
  await waiting.focus();
  await expect(waiting).toBeFocused();
  await expect(waiting).toBeDisabled();
  await gallery.keyboard.press("Enter");
  await gallery.keyboard.press("Space");
  await waiting.click({ force: true });
  await expect(gallery.getByRole("button", { name: "Pressed 0" })).toBeVisible();
  await expect(gallery.getByRole("button", { name: "Off", exact: true })).toBeDisabled();
});

test("an error in what a button runs reaches the page", async ({ gallery }) => {
  // Noted and kept from the console, which would fail the test.
  await gallery.evaluate(() => {
    const note = (event: Event, { message }: Error) => {
      event.preventDefault();
      document.documentElement.dataset.failed = message;
    };
    window.addEventListener("error", (event) => note(event, event.error));
    window.addEventListener("unhandledrejection", (event) => note(event, event.reason));
  });
  for (const name of ["Fail", "Fail icon", "Fail base", "Fail later", "Fail base later"]) {
    await gallery.getByRole("button", { name, exact: true }).click();
    await expect(gallery.locator("html")).toHaveAttribute("data-failed", name);
  }
});

test("a long label ends in an ellipsis and keeps the shortcut in view", async ({ gallery }) => {
  const button = gallery.getByRole("button", { name: /^A label that is far too long/ });
  const [outer, hint] = await Promise.all([button.boundingBox(), button.locator("kbd").boundingBox()]);
  expect(hint!.x + hint!.width).toBeLessThanOrEqual(outer!.x + outer!.width);
  const label = button.getByText(/^A label/);
  expect(await label.evaluate((element) => element.scrollWidth > element.clientWidth)).toBe(true);
});

test("a switch and a checkbox toggle with Space and from their label", async ({ gallery }) => {
  const follow = gallery.getByRole("switch", { name: "Follow" });
  await follow.press("Space");
  await expect(follow).toBeChecked();
  await expect(gallery.getByRole("switch", { name: "Always on" })).toBeDisabled();

  const reports = gallery.getByRole("checkbox", { name: /^Send reports/ });
  await gallery.getByText("Send reports").click();
  await expect(reports).toBeChecked();
  await expect(gallery.getByText("Once a week: on.")).toBeVisible();
  await reports.press("Space");
  await expect(reports).not.toBeChecked();
  await expect(gallery.getByText("Once a week: off.")).toBeVisible();
});

test("the whole row of a checkbox list toggles, but not a disabled one", async ({ gallery }) => {
  const extras = gallery.getByRole("group", { name: "Extras" });
  await expect(extras.getByRole("checkbox", { name: /^Editor/ })).toBeChecked();
  await extras.getByText("Sample projects").click();
  await expect(extras.getByRole("checkbox", { name: "Sample projects" })).toBeChecked();
  await extras.getByText("Not available yet.").click({ force: true });
  await expect(extras.getByRole("checkbox", { name: /^Voice/ })).not.toBeChecked();
});

test("arrow keys move the choice between cards and skip a disabled one", async ({ gallery }) => {
  const backup = gallery.getByRole("radiogroup", { name: "Backup" });
  await backup.getByRole("radio", { name: /^On the drive/ }).focus();
  await gallery.keyboard.press("ArrowDown");
  await expect(backup.getByRole("radio", { name: "No backup" })).toBeChecked();
  await expect(backup.getByRole("radio", { name: "No backup" })).toBeFocused();
  await gallery.keyboard.press("ArrowDown");
  await expect(backup.getByRole("radio", { name: /^On the drive/ })).toBeChecked();
  await expect(backup.getByRole("radio", { name: /^In the cloud/ })).toBeDisabled();

  const place = gallery.getByRole("radiogroup", { name: "Install location" });
  await place.getByText("Settings stay in your home folder.").click();
  await expect(place.getByRole("radio", { name: /^This computer/ })).toBeChecked();
});

test("a segmented control and the swatches are one tab stop with arrow keys", async ({ gallery }) => {
  const range = gallery.getByRole("radiogroup", { name: "Range", exact: true });
  await range.getByRole("radio", { name: "Week" }).focus();
  await gallery.keyboard.press("ArrowRight");
  await expect(range.getByRole("radio", { name: "Month" })).toBeChecked();
  await gallery.keyboard.press("ArrowRight");
  await expect(range.getByRole("radio", { name: "Day" })).toBeChecked();
  await gallery.keyboard.press("End");
  await expect(range.getByRole("radio", { name: "Month" })).toBeChecked();
  await expect(range.getByRole("radio", { name: "Month" })).toBeFocused();
  await gallery.keyboard.press("Home");
  await expect(range.getByRole("radio", { name: "Day" })).toBeChecked();
  await expect(range.getByRole("radio", { name: "Day" })).toBeFocused();
  await gallery.keyboard.press("Tab");
  // The disabled group is skipped.
  await expect(gallery.getByRole("switch", { name: "Follow" })).toBeFocused();

  const colors = gallery.getByRole("radiogroup", { name: "Label color" });
  await colors.getByRole("radio", { name: "Mint" }).focus();
  await gallery.keyboard.press("ArrowRight");
  await expect(colors.getByRole("radio", { name: "Amber" })).toBeChecked();
});

test("tabs follow the arrow keys, name their panel, and scroll the chosen one into view", async ({ gallery }) => {
  const list = gallery.getByRole("tablist", { name: "Project sections" });
  const tab = (name: string) => list.getByRole("tab", { name });
  const panel = gallery.getByRole("tabpanel").first();
  await tab("Overview").focus();
  await gallery.keyboard.press("ArrowRight");
  await expect(tab("Files")).toHaveAttribute("aria-selected", "true");
  await expect(panel).toHaveText("Showing files.");
  await expect(panel).toHaveAccessibleName("Files");
  await expect(tab("Files")).toHaveAttribute("aria-controls", (await panel.getAttribute("id"))!);
  // A tab that cannot be chosen is reached, so it can be read, but the panel stays.
  await gallery.keyboard.press("ArrowRight");
  await gallery.keyboard.press("ArrowRight");
  await expect(tab("Terminal")).toBeFocused();
  await expect(panel).toHaveText("Showing changes.");
  await gallery.keyboard.press("End");
  await expect(panel).toHaveText("Showing history.");
  await expect(tab("History")).toBeInViewport({ ratio: 0.99 });
  await gallery.keyboard.press("Home");
  await expect(panel).toHaveText("Showing overview.");
  await expect(tab("Overview")).toBeInViewport({ ratio: 0.99 });
});

test("a field is named by its label and described by its hint and error", async ({ gallery }) => {
  await expect(gallery.getByRole("textbox", { name: "Project name" })).toHaveAccessibleDescription("Shown in the sidebar.");
  const address = gallery.getByRole("textbox", { name: "Address" });
  await expect(address).toHaveAccessibleDescription("Enter a full address.");
  await expect(address).toHaveAttribute("aria-invalid", "true");
  await expect(gallery.getByRole("textbox", { name: "Project name" })).not.toHaveAttribute("aria-invalid");
  await expect(gallery.getByRole("textbox", { name: "Filter" })).toHaveAccessibleName("Filter");
});

test("a field in a narrow row gives way to the others, but never collapses", async ({ gallery }) => {
  const rows = gallery.getByRole("group", { name: "Narrow rows" });
  const width = async (name: string) =>
    (await rows.getByRole("textbox", { name }).or(rows.getByRole("searchbox", { name })).locator("..").boundingBox())!.width;
  expect(await width("Search models")).toBeGreaterThanOrEqual(80);
  expect(await width("Folder")).toBeGreaterThanOrEqual(80);
  expect(await width("Server")).toBeGreaterThan(200);
  // Buttons and segments beside it keep their whole labels.
  for (const name of ["Refresh", "Test the server", "Installed", "Available"]) {
    const label = rows.getByText(name, { exact: true });
    expect(await label.evaluate((element) => element.scrollWidth <= element.clientWidth), name).toBe(true);
  }
  // A parent narrower than the least width holds the field still.
  expect(await width("Port")).toBe(64);
  expect(await rows.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
});

test("a secret is hidden, never filled in or logged, and hides again on submit", async ({ gallery }) => {
  const logged: string[] = [];
  gallery.on("console", (message) => logged.push(message.text()));
  const field = gallery.getByLabel("Passphrase", { exact: true });
  await expect(field).toHaveAttribute("type", "password");
  await expect(field).toHaveAttribute("autocomplete", "off");
  await expect(field).toHaveAttribute("spellcheck", "false");
  await field.fill("correct horse battery");
  await field.press("Home");
  await gallery.keyboard.press("ArrowRight");

  const reveal = gallery.getByRole("button", { name: "Show password" });
  await reveal.click();
  await expect(field).toHaveAttribute("type", "text");
  await expect(reveal).toHaveAttribute("aria-pressed", "true");
  await expect(field).toBeFocused();
  expect(await field.evaluate((input: HTMLInputElement) => input.selectionStart)).toBe(1);

  await gallery.getByRole("button", { name: "Sign in" }).click();
  await expect(field).toHaveAttribute("type", "password");
  await expect(field).toHaveValue("correct horse battery");
  expect(logged).toEqual([]);
});

test("a form gets the values of its controls", async ({ gallery }) => {
  const values = () =>
    gallery.getByRole("form", { name: "Sign in" }).evaluate((form: HTMLFormElement) => Object.fromEntries(new FormData(form)));
  await gallery.getByLabel("Passphrase", { exact: true }).fill("open");
  expect(await values()).toEqual({ passphrase: "open", runtime: "stable" });
  await gallery.getByRole("checkbox", { name: /^Send reports/ }).check();
  expect(await values()).toEqual({ passphrase: "open", runtime: "stable", reports: "weekly" });
});

test("a collapsible opens from its trigger and stays findable while closed", async ({ gallery }) => {
  const trigger = gallery.getByRole("button", { name: "Raw request" });
  const text = gallery.getByText("The request as it was sent.");
  await expect(trigger).toHaveAttribute("aria-expanded", "false");
  await expect(text).not.toBeVisible();
  await expect(gallery.locator('[hidden="until-found"]').filter({ has: text })).toHaveCount(1);
  await trigger.press("Enter");
  await expect(trigger).toHaveAttribute("aria-expanded", "true");
  await expect(text).toBeVisible();
  await trigger.press("Space");
  await expect(text).not.toBeVisible();
});

test("a scroll area with nothing to focus scrolls from the keyboard", async ({ gallery }) => {
  const last = gallery.getByText("Line 20", { exact: true });
  await expect(last).not.toBeInViewport();
  await gallery.getByRole("button", { name: "Raw request" }).focus();
  await gallery.keyboard.press("Tab");
  await gallery.keyboard.press("End");
  await expect(last).toBeInViewport();
});

test("a tooltip opens on hover after a pause, and the next one at once", async ({ gallery }) => {
  const tooltip = (name: string) => gallery.getByRole("tooltip", { name });
  await gallery.getByRole("button", { name: "Icon ghost" }).hover();
  await expect(tooltip("Icon ghost")).toHaveCount(0);
  await expect(tooltip("Icon ghost")).toBeVisible();
  await gallery.getByRole("button", { name: "Icon soft" }).hover();
  await expect(tooltip("Icon soft")).toBeVisible({ timeout: 300 });
  await expect(tooltip("Icon ghost")).toHaveCount(0);
  await gallery.mouse.move(0, 0);
  await expect(gallery.getByRole("tooltip")).toHaveCount(0);
});

test("a tooltip opens when the keyboard reaches its button, and not when a script does", async ({ gallery }) => {
  const remove = gallery.getByRole("button", { name: "Delete" });
  // Without reduced motion, the one just left is still fading out.
  const tooltip = gallery.locator('[role="tooltip"][data-open]');
  await expect(remove).toHaveAccessibleDescription("Deletes the project");
  await gallery.keyboard.press("Enter");
  await remove.focus();
  await gallery.waitForTimeout(100);
  await expect(tooltip).toHaveCount(0);

  await gallery.keyboard.press("Shift+Tab");
  await gallery.keyboard.press("Tab");
  await expect(remove).toBeFocused();
  await expect(tooltip).toHaveText("Deletes the projectDel");
  await expect(remove).toHaveAccessibleDescription("Deletes the project");
  await gallery.keyboard.press("Escape");
  await expect(tooltip).toHaveCount(0);
  await expect(remove).toBeFocused();
  await expect(gallery.getByRole("button", { name: "Icon ghost" })).toHaveAccessibleDescription("");
});

for (const theme of ["Dark", "Light"]) {
  for (const density of ["Comfortable", "Compact"]) {
    test(`accessible, with pictures: ${theme.toLowerCase()}, ${density.toLowerCase()}`, async ({ gallery }) => {
      await pick(gallery, theme);
      await pick(gallery, density);
      expect(await accessibilityProblems(gallery)).toEqual([]);
      const file = `controls-${theme}-${density}.png`.toLowerCase();
      await gallery.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", file) });
    });
  }
}
