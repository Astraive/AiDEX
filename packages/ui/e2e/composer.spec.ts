import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, pick, test, type Theme } from "./gallery";

test.use({ section: "chat" });

const composers = (page: Page) => page.getByRole("region", { name: "Composer" });
const field = (page: Page, label = "Message") => composers(page).getByRole("textbox", { name: label, exact: true });
const composer = (page: Page, label = "Message") => page.locator('[data-slot="composer"]').filter({ has: page.getByRole("textbox", { name: label, exact: true }) });
const send = (page: Page, label = "Message") => composer(page, label).getByRole("button", { name: "Send" });
const status = (page: Page) => composers(page).getByText(/^Sent:/);
const list = (page: Page, name: string) => page.getByRole("listbox", { name });
const caret = (page: Page) => field(page).evaluate((element: HTMLTextAreaElement) => element.selectionStart);

/** Drops, pastes or drags a text file, as the browser reports it. */
function transfer(page: Page, type: "paste" | "drop" | "dragenter" | "dragover", names: string[], text = "") {
  return field(page).evaluate(
    (element, { type, names, text }) => {
      const data = new DataTransfer();
      if (text) data.setData("text/plain", text);
      for (const name of names) data.items.add(new File(["content"], name, { type: "text/plain" }));
      const options = { bubbles: true, cancelable: true };
      element.dispatchEvent(
        type === "paste" ? new ClipboardEvent(type, { ...options, clipboardData: data }) : new DragEvent(type, { ...options, dataTransfer: data }),
      );
    },
    { type, names, text },
  );
}

test("Enter sends, Shift+Enter adds a line, and a blank message is not sent", async ({ gallery: page }) => {
  await field(page).focus();
  await page.keyboard.press("Enter");
  await page.keyboard.type("   ");
  await page.keyboard.press("Enter");
  await expect(status(page)).toContainText("Sent: nothing");
  await expect(send(page)).toBeDisabled();
  await field(page).fill("");
  await page.keyboard.type("first");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("second");
  await expect(status(page)).toContainText("Sent: nothing");
  await page.keyboard.press("Enter");
  await expect(status(page)).toContainText('Sent: "first\\nsecond"');
  await expect(field(page)).toHaveValue("");
  await expect(field(page)).toBeFocused();
});

test("Enter that confirms a word of an input method does not send", async ({ gallery: page }) => {
  await field(page).fill("こんにちは");
  const press = (keyCode: number) =>
    field(page).evaluate((element, code) => {
      element.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", keyCode: code, bubbles: true, cancelable: true }));
    }, keyCode);
  await press(229);
  await expect(status(page)).toContainText("Sent: nothing");
  await press(13);
  await expect(status(page)).toContainText('Sent: "こんにちは"');
});

test("the reason a message cannot be sent is shown and read out", async ({ gallery: page }) => {
  const button = send(page, "Blocked message");
  await expect(button).toHaveAccessibleDescription("Wait until the files are uploaded, or remove them.");
  await button.focus();
  await expect(button).toBeFocused();
});

test("during a run the button that stops it stays clear", async ({ gallery: page }) => {
  const stop = composer(page, "Busy message").getByRole("button", { name: "Stop" });
  await expect(stop).toBeEnabled();
  await expect(field(page, "Busy message")).toBeDisabled();
  const opacity = await stop.evaluate((element) => {
    let product = 1;
    for (let part: Element | null = element; part; part = part.parentElement) product *= Number(getComputedStyle(part).opacity);
    return product;
  });
  expect(opacity).toBe(1);
});

test("the field grows with its text and then scrolls", async ({ gallery: page }) => {
  const height = () => field(page, "Short message").evaluate((element) => element.clientHeight);
  const one = await height();
  await field(page, "Short message").fill("a\nb\nc\nd");
  const four = await height();
  expect(four).toBeGreaterThan(one * 2);
  await field(page, "Short message").fill("line\n".repeat(60));
  expect(await height()).toBeLessThanOrEqual(260);
  await expect(send(page, "Short message")).toBeInViewport();
});

test.describe("menus", () => {
  test("a slash lists commands, and a command that cannot run is neither run nor sent", async ({ gallery: page }) => {
    await field(page).focus();
    await page.keyboard.type("/");
    const commands = list(page, "Commands");
    await expect(commands.getByRole("option")).toHaveCount(3);
    await expect(field(page)).toBeFocused();
    await expect(field(page)).toHaveAttribute("aria-activedescendant", (await commands.getByRole("option").first().getAttribute("id"))!);

    await page.keyboard.type("w");
    await expect(commands.getByRole("option")).toHaveCount(1);
    for (const key of ["Enter", "Tab", "Control+Enter"]) await page.keyboard.press(key);
    await expect(field(page)).toHaveValue("/w");
    await expect(status(page)).toHaveText("Sent: nothing. Command: none.");

    await page.keyboard.press("Backspace");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(field(page)).toHaveValue("");
    await expect(status(page)).toHaveText("Sent: nothing. Command: chat.");
    await expect(commands).toHaveCount(0);
  });

  test("an at sign puts a file in the middle of the text", async ({ gallery: page }) => {
    await field(page).fill("read  please");
    await field(page).evaluate((element: HTMLTextAreaElement) => element.setSelectionRange(5, 5));
    await page.keyboard.type("@li");
    await expect(list(page, "Files").getByRole("option")).toHaveText(["src/limit.ts", "src/list.ts"]);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Tab");
    await expect(field(page)).toHaveValue("read @src/list.ts please");
    expect(await caret(page)).toBe("read @src/list.ts ".length);
    await page.keyboard.type("first ");
    await expect(field(page)).toHaveValue("read @src/list.ts first please");
  });

  test("Enter held on a file does not send the message it went into", async ({ gallery: page }) => {
    await field(page).focus();
    await page.keyboard.type("read @li");
    await expect(list(page, "Files").getByRole("option")).toHaveCount(2);
    for (let repeat = 0; repeat < 4; repeat += 1) await page.keyboard.down("Enter");
    await page.keyboard.up("Enter");
    await expect(field(page)).toHaveValue("read @src/limit.ts ");
    await expect(status(page)).toHaveText("Sent: nothing. Command: none.");
    await page.keyboard.press("Enter");
    await expect(status(page)).toContainText("Sent: \"read @src/limit.ts");
  });

  test("a dollar sign lists skills, also for a pick with the pointer", async ({ gallery: page }) => {
    await field(page).focus();
    await page.keyboard.type("use $");
    await list(page, "Skills").getByRole("option", { name: /release-notes/ }).click();
    await expect(field(page)).toHaveValue("use $release-notes ");
    await expect(field(page)).toBeFocused();
    await expect(list(page, "Skills")).toHaveCount(0);
  });

  test("the same characters inside text open nothing", async ({ gallery: page }) => {
    await field(page).focus();
    await page.keyboard.type("and/or me@example.com US$5 /");
    await expect(page.getByRole("listbox")).toHaveCount(0);
    await page.keyboard.press("Enter");
    await expect(status(page)).toContainText('Sent: "and/or me@example.com US$5 /"');
  });

  test("Escape closes the menu for this word only, and Enter then sends it", async ({ gallery: page }) => {
    await field(page).focus();
    await page.keyboard.type("$re");
    await expect(list(page, "Skills")).toBeVisible();
    await page.keyboard.press("Escape");
    await page.keyboard.type("v");
    await expect(page.getByRole("listbox")).toHaveCount(0);
    await page.keyboard.type(" $");
    await expect(list(page, "Skills")).toBeVisible();
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Enter");
    await expect(status(page)).toContainText('Sent: "$rev "');
  });

  test("selected text opens nothing", async ({ gallery: page }) => {
    await field(page).focus();
    await page.keyboard.type("$re");
    await expect(list(page, "Skills")).toBeVisible();
    await page.keyboard.press("Shift+Home");
    await expect(page.getByRole("listbox")).toHaveCount(0);
  });
});

test.describe("files", () => {
  const cards = (page: Page) => composer(page).getByRole("group", { name: "Attachments" }).getByRole("listitem");

  test("pasted and dropped files are attached, and pasted text stays text", async ({ gallery: page }) => {
    await expect(cards(page)).toHaveCount(4);
    await transfer(page, "paste", ["pasted.txt"]);
    await expect(cards(page).last()).toContainText("pasted.txt");
    await transfer(page, "paste", ["picture-of-the-cells.txt"], "a\tb");
    await expect(cards(page)).toHaveCount(5);
    await transfer(page, "dragenter", ["dropped.txt"]);
    await transfer(page, "dragover", ["dropped.txt"]);
    await expect(composer(page)).toContainText("Drop files to attach");
    await transfer(page, "drop", ["dropped.txt"]);
    await expect(cards(page).last()).toContainText("dropped.txt");
    await expect(composer(page)).not.toContainText("Drop files to attach");
  });

  test("the attach button leads to the file chooser", async ({ gallery: page }) => {
    await composer(page).getByRole("button", { name: "Attach files" }).click();
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("menuitem", { name: "Upload from computer" }).click();
    await (await chooser).setFiles({ name: "chosen.txt", mimeType: "text/plain", buffer: Buffer.from("content") });
    await expect(cards(page).last()).toContainText("chosen.txt");
  });

  test("a card shows how its upload goes, and a failed one can be sent again or removed", async ({ gallery: page }) => {
    await expect(composer(page).getByRole("progressbar", { name: /a report/ })).toHaveAttribute("aria-valuenow", "42");
    await expect(composer(page).getByRole("status")).toHaveText("Upload failed for limits.csv.");
    const retry = composer(page).getByRole("button", { name: "Retry upload for limits.csv" });
    await expect(retry).toHaveAccessibleDescription("The file is larger than 32 KB");
    await retry.click();
    await expect(retry).toHaveCount(0);
    await composer(page).getByRole("button", { name: "Remove limits.csv" }).click();
    await expect(cards(page)).toHaveCount(3);
  });

  test("a picture opens large", async ({ gallery: page }) => {
    await composer(page).getByRole("button", { name: "Preview sketch.svg" }).click();
    await expect(page.getByRole("dialog")).toContainText("sketch.svg");
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
});

test.describe("model picker", () => {
  const trigger = (page: Page) => composer(page).getByRole("button", { name: /^Model:/ });
  const picker = (page: Page) => page.getByRole("dialog", { name: "Choose a model" });
  const options = (page: Page) => picker(page).getByRole("option");

  test("it opens at the search and picks with the keyboard", async ({ gallery: page }) => {
    await expect(trigger(page)).toHaveAccessibleName(/^Model: Small ?, North$/);
    await trigger(page).click();
    await expect(picker(page).getByRole("combobox")).toBeFocused();
    // The rail is one key to the left, and the arrows move through it.
    await page.keyboard.press("ArrowLeft");
    await expect(picker(page).getByRole("button", { name: "Favorites", exact: true })).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(picker(page).getByRole("button", { name: "North" })).toHaveAttribute("aria-pressed", "true");
    await expect(picker(page).getByRole("combobox")).toBeFocused();
    await expect(options(page).filter({ hasText: "Small" })).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("Enter");
    await expect(picker(page)).toHaveCount(0);
    await expect(trigger(page)).toHaveAccessibleName(/^Model: Large ?, North$/);
    await expect(trigger(page)).toBeFocused();
  });

  test("the rail tells how each provider is doing, and one that is off cannot be chosen", async ({ gallery: page }) => {
    await trigger(page).click();
    const rail = picker(page).getByRole("toolbar", { name: "Providers" });
    await rail.getByRole("button", { name: /^South/ }).click();
    await expect(picker(page)).toContainText("South answers slowly at the moment.");
    await expect(options(page)).toHaveCount(1);
    await rail.getByRole("button", { name: /^This computer/ }).click();
    await expect(picker(page)).toContainText("No local models yet.");
    await expect(picker(page).getByRole("button", { name: "Open provider setup" })).toBeVisible();
    const off = rail.getByRole("button", { name: /^Old account/ });
    await expect(off).toHaveAttribute("aria-disabled", "true");
    await off.click({ force: true });
    await expect(picker(page)).toContainText("No local models yet.");
  });

  test("a search goes through all providers, and a closed model cannot be picked", async ({ gallery: page }) => {
    await trigger(page).click();
    await page.keyboard.type("fast");
    await expect(options(page)).toHaveCount(1);
    await picker(page).getByRole("combobox").fill("closed");
    await expect(options(page)).toHaveAttribute("aria-disabled", "true");
    await page.keyboard.press("Enter");
    await options(page).click({ force: true });
    await expect(picker(page)).toBeVisible();
    await expect(trigger(page)).toHaveAccessibleName(/^Model: Small ?, North$/);
  });

  test("a model gets into the favorites with its star and out of them with the keyboard", async ({ gallery: page }) => {
    await trigger(page).click();
    await picker(page).getByRole("button", { name: "North" }).click();
    await options(page).filter({ hasText: "Small" }).locator('[data-slot="favorite"]').click();
    await expect(options(page).filter({ hasText: "Small" })).toHaveAccessibleName(/Favorite$/);
    await expect(picker(page)).toBeVisible();
    await picker(page).getByRole("button", { name: "Favorites", exact: true }).click();
    await expect(options(page)).toHaveCount(2);
    await expect(picker(page).getByRole("combobox")).toBeFocused();
    const button = picker(page).getByRole("button", { name: "Remove Small from favorites" });
    await expect(button).toHaveCSS("width", "1px");
    await page.keyboard.press("Tab");
    await expect(button).toBeFocused();
    await expect(button).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Enter");
    await expect(options(page)).toHaveCount(1);
    await expect(picker(page).getByRole("combobox")).toBeFocused();
  });
});

/** What axe finds in the composer and the picker; the menu itself is checked with the other overlays. */
async function accessibilityProblems(page: Page): Promise<string[]> {
  const axe = new AxeBuilder({ page }).include('[data-slot="composer"]');
  if ((await page.locator("[data-model-picker-content]").count()) > 0) axe.include("[data-model-picker-content]");
  const { violations } = await axe.analyze();
  return violations.flatMap(({ id, impact, nodes }) =>
    nodes
      // Two letters in place of a logo are a picture, not a label that the name has to repeat.
      .filter((node) => id !== "label-content-name-mismatch" || !node.html.includes("group/provider"))
      .map((node) => `${impact} ${id}: ${node.html}`),
  );
}

for (const theme of ["dark", "light"] satisfies Theme[]) {
  test(`pictures of the composer and its menus: ${theme}`, async ({ gallery: page }) => {
    await pick(page, theme === "dark" ? "Dark" : "Light");
    const shot = async (name: string) => {
      await page.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => {}))));
      expect(await accessibilityProblems(page), name).toEqual([]);
      await page.screenshot({ path: `dist/e2e/shots/composer-${name}-${theme}.png` });
    };
    await field(page).scrollIntoViewIfNeeded();
    await field(page).focus();
    for (const [character, name] of [["/", "commands"], ["@s", "files"], ["$", "skills"]]) {
      await field(page).fill("");
      await page.keyboard.type(character);
      await expect(page.getByRole("listbox")).toBeVisible();
      await shot(name);
    }
    await field(page).fill("");
    await composer(page).getByRole("button", { name: /^Model:/ }).click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.getByRole("dialog").getByRole("button", { name: "North" }).click();
    await shot("models");
    await page.getByRole("dialog").getByRole("button", { name: /^South/ }).click();
    await shot("provider");
    await page.keyboard.press("Escape");
    await transfer(page, "dragenter", ["dropped.txt"]);
    await transfer(page, "dragover", ["dropped.txt"]);
    await expect(composer(page)).toContainText("Drop files to attach");
    await shot("drop");
  });
}
