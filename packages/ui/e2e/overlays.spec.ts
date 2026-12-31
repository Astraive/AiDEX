import path from "node:path";
import type { Locator, Page } from "@playwright/test";
import { contrastRatio } from "../src/tokens/contrast";
import { accessibilityProblems, expect, painted, pick, test, token, type Theme } from "./gallery";

test.use({ section: "overlays" });

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** The notifications on screen; what was announced stays in a hidden text for screen readers. */
const notices = (page: Page) => page.locator('[data-slot="toast"]');

/** Presses the middle of what the page shows at a button, whatever lies over it. */
async function pressAt(page: Page, name: string) {
  const box = await button(page, name).boundingBox();
  await page.mouse.click(box!.x + box!.width / 2, box!.y + box!.height / 2);
}

test.describe("menu", () => {
  test("opens from the keyboard, moves with arrows, letters, Home and End, and gives focus back", async ({ gallery }) => {
    const trigger = button(gallery, "Actions");
    await trigger.focus();
    await gallery.keyboard.press("ArrowDown");
    const menu = gallery.getByRole("menu", { name: "Actions" });
    await expect(menu.getByRole("menuitem", { name: /^New file/ })).toBeFocused();
    await gallery.keyboard.press("End");
    await expect(menu.getByRole("menuitem", { name: "Delete" })).toBeFocused();
    await gallery.keyboard.press("Home");
    await gallery.keyboard.press("w");
    await expect(menu.getByRole("menuitemcheckbox", { name: "Wrap lines" })).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(trigger).toBeFocused();
  });

  test("runs the picked item once, from Enter and from a press", async ({ gallery }) => {
    await button(gallery, "Actions").press("Enter");
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText(/^Last: new file/)).toBeVisible();
    await expect(button(gallery, "Actions")).toBeFocused();
    await button(gallery, "Actions").click();
    await gallery.getByRole("menuitem", { name: "Delete" }).click();
    await expect(gallery.getByText(/^Last: delete/)).toBeVisible();
    await expect(gallery.getByRole("menu")).toHaveCount(0);
  });

  test("a disabled item can be reached and says why, but never runs", async ({ gallery }) => {
    await button(gallery, "Actions").press("ArrowDown");
    const duplicate = gallery.getByRole("menuitem", { name: "Duplicate" });
    await gallery.keyboard.press("ArrowDown");
    await expect(duplicate).toBeFocused();
    await expect(duplicate).toBeDisabled();
    await expect(duplicate).toHaveAccessibleDescription("Choose a folder first.");
    await expect(gallery.getByRole("tooltip")).toBeVisible();
    await gallery.keyboard.press("Enter");
    await duplicate.click({ force: true });
    await expect(duplicate).toBeVisible();
    await expect(gallery.getByText(/^Last: nothing/)).toBeVisible();
  });

  test("checks and choices stay open and show their state", async ({ gallery }) => {
    await button(gallery, "Actions").click();
    await gallery.getByRole("menuitemcheckbox", { name: "Wrap lines" }).click();
    await expect(gallery.getByRole("menuitemcheckbox", { name: "Wrap lines" })).not.toBeChecked();
    await gallery.getByRole("menuitemradio", { name: "Date" }).click();
    await expect(gallery.getByRole("menuitemradio", { name: "Date" })).toBeChecked();
    await expect(gallery.getByText("Last: nothing, wrap off, by date")).toBeVisible();
  });

  test("a submenu opens with ArrowRight and closes before its menu", async ({ gallery }) => {
    await button(gallery, "Actions").press("ArrowDown");
    await gallery.keyboard.press("m");
    const move = gallery.getByRole("menuitem", { name: "Move to" });
    await expect(move).toBeFocused();
    await gallery.keyboard.press("ArrowRight");
    await expect(gallery.getByRole("menuitem", { name: "Archive" })).toBeFocused();
    await gallery.keyboard.press("ArrowLeft");
    await expect(gallery.getByRole("menuitem", { name: "Archive" })).toHaveCount(0);
    await expect(move).toBeFocused();
    await gallery.keyboard.press("Enter");
    await gallery.keyboard.press("ArrowDown");
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText(/^Last: drafts/)).toBeVisible();
    await expect(gallery.getByRole("menu")).toHaveCount(0);
  });

  test("a press outside only closes it", async ({ gallery }) => {
    await button(gallery, "Actions").click();
    await expect(gallery.getByRole("menu")).toBeVisible();
    await pressAt(gallery, "Beside the menu");
    await expect(gallery.getByRole("menu")).toHaveCount(0);
    await expect(gallery.getByText(/^Last: nothing/)).toBeVisible();
    await pressAt(gallery, "Beside the menu");
    await expect(gallery.getByText(/^Last: beside the menu/)).toBeVisible();
  });
});

test.describe("select", () => {
  test("picks with the keyboard, skips a disabled option and submits with its form", async ({ gallery }) => {
    const model = gallery.getByRole("combobox", { name: "Model", exact: true });
    await expect(model).toHaveText("Small");
    await expect(model).toHaveAccessibleDescription("Used for new chats.");
    await model.focus();
    await gallery.keyboard.press("ArrowDown");
    await expect(gallery.getByRole("listbox", { name: "Model" })).toBeVisible();
    await expect(gallery.getByRole("option", { name: "Small" })).toHaveAttribute("aria-selected", "true");
    await gallery.keyboard.press("ArrowDown");
    await gallery.keyboard.press("ArrowDown");
    await gallery.keyboard.press("Enter");
    await expect(model).toHaveText("Local, runs on this computer");
    await expect(model).toBeFocused();
    await button(gallery, "Send").click();
    await expect(gallery.getByText("Sent: model=local&choice=30")).toBeVisible();
  });

  test("opens at the chosen option, finds by typing, and Escape keeps the choice", async ({ gallery }) => {
    const choice = gallery.getByRole("combobox", { name: "Choice" });
    await choice.click();
    await expect(gallery.getByRole("option", { name: "Choice 31" })).toBeInViewport();
    await gallery.keyboard.type("choice 7");
    await expect(gallery.getByRole("option", { name: "Choice 7" })).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("listbox")).toHaveCount(0);
    await expect(choice).toHaveText("Choice 31");
    await expect(choice).toBeFocused();
  });

  test("leaves the button beside it room for its whole label", async ({ gallery }) => {
    const label = button(gallery, "Send").getByText("Send");
    expect(await label.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    const around = gallery.locator("form", { has: button(gallery, "Send") });
    const [outer, form] = await Promise.all([button(gallery, "Send").boundingBox(), around.boundingBox()]);
    expect(outer!.x + outer!.width).toBeLessThanOrEqual(form!.x + form!.width + 1);
  });

  test("a press on its label focuses it without opening, and a disabled one stays shut", async ({ gallery }) => {
    await gallery.getByText("Model", { exact: true }).click();
    await expect(gallery.getByRole("combobox", { name: "Model", exact: true })).toBeFocused();
    await expect(gallery.getByRole("listbox")).toHaveCount(0);
    await expect(gallery.getByRole("combobox", { name: "Locked" })).toBeDisabled();
  });
});

test.describe("popover", () => {
  test("takes focus, and Escape gives it back to the button", async ({ gallery }) => {
    const anchor = button(gallery, "Details");
    await anchor.press("Enter");
    const details = gallery.getByRole("dialog", { name: "Details of the file" });
    await expect(details.getByLabel("File name")).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(details).toHaveCount(0);
    await expect(anchor).toBeFocused();
  });

  test("its button toggles it, and a press elsewhere closes it and counts", async ({ gallery }) => {
    const details = gallery.getByRole("dialog", { name: "Details of the file" });
    await button(gallery, "Details").click();
    await expect(details).toBeVisible();
    await button(gallery, "Details").click();
    await expect(details).toHaveCount(0);
    await button(gallery, "Details").click();
    await expect(details).toBeVisible();
    await pressAt(gallery, "Beside the menu");
    await expect(details).toHaveCount(0);
    await expect(gallery.getByText(/^Last: beside the menu/)).toBeVisible();
  });

  test("Tab past its end closes it and moves on from the button", async ({ gallery }) => {
    await button(gallery, "Details").press("Enter");
    const details = gallery.getByRole("dialog", { name: "Details of the file" });
    await expect(details.getByLabel("File name")).toBeFocused();
    await gallery.keyboard.press("Shift+Tab");
    await expect(button(gallery, "Details")).toBeFocused();
    await expect(details).toBeVisible();
    await gallery.keyboard.press("Tab");
    await expect(details.getByLabel("File name")).toBeFocused();
    for (let step = 0; step < 3; step += 1) await gallery.keyboard.press("Tab");
    await expect(button(gallery, "After details")).toBeFocused();
    await expect(details).toHaveCount(0);
  });

  test("Tab leaves it from its button, wherever focus was when it opened", async ({ gallery }) => {
    const details = gallery.getByRole("dialog", { name: "Details of the file" });
    await gallery.getByLabel("Message").focus();
    // Opened without a press, as a shortcut does, so focus was never on the button.
    await button(gallery, "Details").evaluate((element: HTMLElement) => element.click());
    await expect(details.getByLabel("File name")).toBeFocused();
    await gallery.keyboard.press("Shift+Tab");
    await expect(button(gallery, "Details")).toBeFocused();
    for (let step = 0; step < 4; step += 1) await gallery.keyboard.press("Tab");
    await expect(button(gallery, "After details")).toBeFocused();
    await expect(details).toHaveCount(0);
  });

  test("Tab past its end returns to its button when nothing follows that one", async ({ gallery }) => {
    const more = gallery.getByRole("dialog", { name: "More about the file" });
    await button(gallery, "Details").press("Enter");
    await button(gallery, "More").press("Enter");
    await expect(more.getByRole("button", { name: "Show in folder" })).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(more).toHaveCount(0);
    await expect(button(gallery, "More")).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(button(gallery, "After details")).toBeFocused();
    await expect(gallery.getByRole("dialog")).toHaveCount(0);
  });

  test("follows its button as a list scrolls, and hides while the button is out of view", async ({ gallery }) => {
    const anchor = button(gallery, "Row actions");
    const popover = gallery.getByRole("group", { name: "Actions for the row" });
    const scroller = gallery.getByRole("region", { name: "Scrolled files" });
    const gap = async () => (await popover.boundingBox())!.y - (await anchor.boundingBox())!.y;
    await anchor.click();
    await expect(popover).toBeVisible();
    const [start, before] = [(await anchor.boundingBox())!.y, await gap()];
    await scroller.evaluate((element) => element.scrollBy(0, 30));
    await expect.poll(async () => (await anchor.boundingBox())!.y).toBeCloseTo(start - 30, 0);
    await expect.poll(gap).toBeCloseTo(before, 0);
    await scroller.evaluate((element) => element.scrollBy(0, 200));
    await expect(popover).toBeHidden();
    await scroller.evaluate((element) => element.scrollTo(0, 0));
    await expect(popover).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(popover).toHaveCount(0);
    await expect(anchor).toBeFocused();
  });

  test("what opens inside closes first, one per Escape", async ({ gallery }) => {
    await button(gallery, "Details").press("Enter");
    const details = gallery.getByRole("dialog", { name: "Details of the file" });
    const more = gallery.getByRole("dialog", { name: "More about the file" });

    await details.getByRole("combobox", { name: "Format" }).click();
    await expect(gallery.getByRole("listbox")).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("listbox")).toHaveCount(0);
    await expect(details).toBeVisible();

    await button(gallery, "More").click();
    await expect(more.getByRole("button", { name: "Show in folder" })).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(more).toHaveCount(0);
    await expect(button(gallery, "More")).toBeFocused();
    await expect(details).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(details).toHaveCount(0);
  });

  test("a press inside a nested one keeps both, and one outside closes both", async ({ gallery }) => {
    await button(gallery, "Details").click();
    await button(gallery, "More").click();
    const more = gallery.getByRole("dialog", { name: "More about the file" });
    await more.getByRole("button", { name: "Show in folder" }).click();
    await expect(more).toBeVisible();
    await pressAt(gallery, "Send");
    await expect(gallery.getByRole("dialog")).toHaveCount(0);
  });

  test("a dialog that opens over it closes it", async ({ gallery }) => {
    await button(gallery, "Details").click();
    await expect(gallery.getByRole("dialog", { name: "Details of the file" })).toBeVisible();
    // Opened without a press, as a shortcut does.
    await button(gallery, "Read terms").evaluate((element: HTMLElement) => element.click());
    await expect(gallery.getByRole("dialog", { name: "Terms" })).toBeVisible();
    await expect(gallery.getByRole("dialog", { name: "Details of the file" })).toHaveCount(0);

    await gallery.keyboard.press("Escape");
    await gallery.getByLabel("Message").pressSequentially("/");
    await expect(gallery.getByRole("listbox", { name: "Suggestions" })).toBeVisible();
    await button(gallery, "Read terms").evaluate((element: HTMLElement) => element.click());
    await expect(gallery.getByRole("dialog", { name: "Terms" })).toBeVisible();
    await expect(gallery.getByRole("listbox")).toHaveCount(0);
  });
});

test.describe("model picker in a message form", () => {
  const search = (page: Page) => page.getByRole("combobox", { name: "Search models" });
  const trigger = (page: Page) => page.getByRole("button", { name: /^Model: / }).first();

  /**
   * Presses Enter as a real key does: it carries a carriage return whatever is held with it, which is
   * what submits a form. `keyboard.press` sends none with Control, Alt or Meta.
   */
  async function pressEnter(page: Page, modifiers: number) {
    const session = await page.context().newCDPSession(page);
    const key = { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, modifiers };
    await session.send("Input.dispatchKeyEvent", { type: "keyDown", ...key, text: "\r", unmodifiedText: "\r" });
    await session.send("Input.dispatchKeyEvent", { type: "keyUp", ...key });
    await session.detach();
  }

  test("the Enter of an input method does not choose a model", async ({ gallery }) => {
    await trigger(gallery).click();
    await expect(search(gallery)).toBeFocused();
    for (const [keyCode, open] of [[229, 1], [13, 0]] as const) {
      await search(gallery).evaluate((element, code) => {
        element.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", keyCode: code, bubbles: true, cancelable: true }));
      }, keyCode);
      await expect(search(gallery)).toHaveCount(open);
    }
  });

  for (const [name, modifiers] of Object.entries({ Alt: 1, Control: 2, Meta: 4 })) {
    test(`Enter held with ${name} in its search keeps the draft`, async ({ gallery }) => {
      const prompt = gallery.getByLabel("Prompt");
      await prompt.fill("Half a thought");
      await trigger(gallery).click();
      await expect(search(gallery)).toBeFocused();
      await pressEnter(gallery, modifiers);
      await gallery.keyboard.press("Escape");
      await expect(gallery.getByText("Asked: nothing")).toBeVisible();
      await expect(prompt).toHaveValue("Half a thought");
    });
  }

  test("Enter picks the first match and keeps the draft", async ({ gallery }) => {
    const prompt = gallery.getByLabel("Prompt");
    await prompt.fill("Half a thought");
    await trigger(gallery).click();
    await search(gallery).pressSequentially("pock");
    await pressEnter(gallery, 0);
    await expect(search(gallery)).toHaveCount(0);
    await expect(trigger(gallery)).toHaveAccessibleName(/Pocket/);
    await expect(trigger(gallery)).toBeFocused();
    await expect(gallery.getByText("Asked: nothing")).toBeVisible();
    await expect(prompt).toHaveValue("Half a thought");
  });

  test("Escape closes it, with and without a search, and returns to its button", async ({ gallery }) => {
    for (const text of ["", "st"]) {
      await trigger(gallery).press("Enter");
      await expect(search(gallery)).toBeFocused();
      await gallery.keyboard.type(text);
      await gallery.keyboard.press("Escape");
      await expect(search(gallery)).toHaveCount(0);
      await expect(trigger(gallery)).toBeFocused();
    }
  });

  test("opened from the draft, Tab goes through it and on from its button", async ({ gallery }) => {
    const picker = gallery.getByRole("dialog", { name: "Choose a model" });
    await gallery.getByLabel("Prompt").fill("Half a thought");
    await gallery.keyboard.press("F4");
    await expect(search(gallery)).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(button(gallery, "Add Swift to favorites")).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(button(gallery, "Ask")).toBeFocused();
    await expect(picker).toHaveCount(0);
  });

  test("opens beside its button without scrolling the page", async ({ gallery }) => {
    await gallery.setViewportSize({ width: 1280, height: 400 });
    await trigger(gallery).evaluate((element) => element.scrollIntoView({ block: "end" }));
    const scrolled = () => gallery.evaluate(() => window.scrollY);
    const before = await scrolled();
    await trigger(gallery).click();
    await expect(search(gallery)).toBeInViewport();
    expect(await scrolled()).toBe(before);
  });

  test("Tab leaves its search when nothing else in it takes focus", async ({ gallery }) => {
    await trigger(gallery).press("Enter");
    await search(gallery).fill("no such model");
    await gallery.keyboard.press("Tab");
    await expect(search(gallery)).toHaveCount(0);
    await expect(button(gallery, "Notify")).toBeFocused();
  });
});

test.describe("while the choice is saved, with every control off", () => {
  const source = (page: Page) => button(page, "Source of the reply");
  const model = (page: Page) => page.getByRole("button", { name: /^Model: / }).last();
  const saved = (page: Page) => page.evaluate(() => void window.dispatchEvent(new Event("saved")));
  const openPopups = (page: Page) => page.locator(':is([role="dialog"], [role="alertdialog"], [role="menu"])');

  /** Opens each popup from its control and gets focus to what Enter then picks. */
  const popups: Record<string, { control: (page: Page) => Locator; open: (page: Page) => Promise<void> }> = {
    "model picker": {
      control: model,
      open: async (page) => {
        await model(page).click();
        await expect(page.getByRole("combobox", { name: "Search models" })).toBeFocused();
        await page.keyboard.press("ArrowDown");
      },
    },
    menu: {
      control: (page) => button(page, "Saved actions"),
      open: async (page) => {
        await button(page, "Saved actions").press("ArrowDown");
        await expect(page.getByRole("menuitem", { name: "Save now" })).toBeFocused();
      },
    },
    dialog: {
      control: (page) => button(page, "Rename saved"),
      open: async (page) => {
        await button(page, "Rename saved").click();
        await expect(page.getByLabel("Saved name")).toBeFocused();
      },
    },
    "dialog that closes with a popover inside": {
      control: (page) => button(page, "Rename saved"),
      open: async (page) => {
        await popups.dialog!.open(page);
        await button(page, "Saved folder").press("Enter");
        await expect(button(page, "Drafts folder")).toBeFocused();
        await page.keyboard.press("Tab");
      },
    },
    "menu that opened a dialog": {
      control: (page) => button(page, "Saved actions"),
      open: async (page) => {
        await button(page, "Saved actions").click();
        await page.getByRole("menuitem", { name: "Rename from menu" }).click();
        await expect(page.getByLabel("Saved name")).toBeFocused();
      },
    },
    "alert dialog": {
      control: (page) => button(page, "Reset saved"),
      open: async (page) => {
        await button(page, "Reset saved").click();
        await expect(button(page, "Cancel")).toBeFocused();
        await page.keyboard.press("Tab");
      },
    },
  };

  for (const [name, { control, open }] of Object.entries(popups)) {
    test(`focus waits for the button of the ${name}, and Enter held from the pick does nothing more`, async ({ gallery }) => {
      const hold = async () => {
        for (let repeat = 0; repeat < 3; repeat += 1) await gallery.keyboard.down("Enter");
      };
      await open(gallery);
      await gallery.keyboard.down("Enter");
      await expect(openPopups(gallery)).toHaveCount(0);
      await expect(control(gallery)).toBeDisabled();
      await hold();
      await expect(source(gallery)).not.toBeFocused();
      await expect(gallery.getByText("Followed: 0, saving")).toBeVisible();

      await saved(gallery);
      await expect(control(gallery)).toBeFocused();
      await hold();
      await gallery.keyboard.up("Enter");
      await expect(openPopups(gallery)).toHaveCount(0);
      await expect(gallery.getByText("Followed: 0, saved")).toBeVisible();

      await gallery.keyboard.press("Enter");
      await expect(openPopups(gallery)).toHaveCount(1);
    });
  }

  test("focus in a popover waits for the button of the dialog around it when the page closes that", async ({ gallery }) => {
    await popups.dialog!.open(gallery);
    await button(gallery, "Saved folder").press("Enter");
    await expect(button(gallery, "Drafts folder")).toBeFocused();
    await gallery.evaluate(() => void window.dispatchEvent(new Event("save")));
    await expect(openPopups(gallery)).toHaveCount(0);
    await expect(source(gallery)).not.toBeFocused();
    await saved(gallery);
    await expect(button(gallery, "Rename saved")).toBeFocused();
  });

  test("a model picked with the mouse leaves focus to its button too", async ({ gallery }) => {
    await model(gallery).click();
    await gallery.getByRole("option", { name: /^Steady/ }).click();
    await expect(model(gallery)).toBeDisabled();
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText("Followed: 0, saving")).toBeVisible();
    await saved(gallery);
    await expect(model(gallery)).toBeFocused();
  });

  test("focus that has moved on meanwhile stays where it is", async ({ gallery }) => {
    await popups["model picker"].open(gallery);
    await gallery.keyboard.press("Enter");
    await expect(model(gallery)).toBeDisabled();
    await gallery.getByLabel("Prompt").click();
    await saved(gallery);
    await expect(model(gallery)).toBeEnabled();
    await expect(gallery.getByLabel("Prompt")).toBeFocused();
  });

  test("inside a dialog, focus waits in the dialog", async ({ gallery }) => {
    await popups.dialog.open(gallery);
    const dialog = gallery.getByRole("dialog", { name: "Rename the saved file" });
    await button(gallery, "Saved folder").press("Enter");
    await expect(button(gallery, "Drafts folder")).toBeFocused();
    await gallery.keyboard.press("Enter");
    await expect(button(gallery, "Saved folder")).toBeDisabled();
    await expect(dialog).toBeFocused();
    await saved(gallery);
    await expect(button(gallery, "Saved folder")).toBeFocused();
  });
});

test.describe("a pick that opens another page, which takes focus", () => {
  const page = (visits: number, presses: number) => `Page ${visits}, pressed ${presses}`;
  const popups = (gallery: Page) => gallery.locator(':is([role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"])[data-open]');
  const press = (name: string, ...keys: string[]) => async (gallery: Page) => {
    await button(gallery, name).press("Enter");
    await expect(popups(gallery).first()).toBeVisible();
    for (const key of keys) await gallery.keyboard.press(key);
  };

  /** Opens each popup and gets to what Enter then picks. */
  const ways: Record<string, (gallery: Page) => Promise<void>> = {
    "a dialog": press("Leave from a dialog"),
    "an alert dialog": press("Leave from a question", "Tab"),
    "a command palette": press("Leave from a palette"),
    "a popover": press("Leave from a popover"),
    "a popover in a dialog": async (gallery) => {
      await press("Leave from both", "Enter")(gallery);
      await expect(button(gallery, "Next page")).toBeFocused();
    },
    "a menu": press("Leave from a menu"),
    "a select": async (gallery) => {
      await gallery.getByRole("combobox", { name: "Leave from a list" }).press("Enter");
      await expect(popups(gallery)).toBeVisible();
      await gallery.keyboard.press("ArrowDown");
    },
  };

  for (const [name, open] of Object.entries(ways)) {
    for (const reducedMotion of ["reduce", "no-preference"] as const) {
      const moving = reducedMotion === "reduce" ? "" : ", with animations";
      test(`from ${name}, focus stays there and Enter held does nothing more${moving}`, async ({ gallery }) => {
        await gallery.emulateMedia({ reducedMotion });
        await open(gallery);
        for (let repeat = 0; repeat < 4; repeat += 1) await gallery.keyboard.down("Enter");
        await expect(popups(gallery)).toHaveCount(0);
        await expect(button(gallery, page(1, 0))).toBeFocused();
        await gallery.keyboard.down("Enter");
        await gallery.keyboard.up("Enter");
        await expect(button(gallery, page(1, 0))).toBeFocused();
        await gallery.keyboard.press("Enter");
        await expect(button(gallery, page(1, 1))).toBeFocused();
      });
    }
  }

  test("a dialog its owner closes while a popover inside has focus returns to its button", async ({ gallery }) => {
    await ways["a popover in a dialog"]!(gallery);
    await gallery.evaluate(() => void window.dispatchEvent(new Event("done")));
    await expect(popups(gallery)).toHaveCount(0);
    await expect(button(gallery, "Leave from both")).toBeFocused();
  });
});

test("Enter held from a pick does not open the list again", async ({ gallery }) => {
  const list = gallery.locator(':is([role="dialog"], [role="listbox"])[data-open]');
  for (const control of [
    gallery.getByRole("button", { name: /^Model: / }).first(),
    gallery.getByRole("combobox", { name: "Model", exact: true }),
  ]) {
    await control.click();
    await expect(list).toBeVisible();
    await expect(control).not.toBeFocused();
    for (let press = 0; press < 4; press += 1) {
      await gallery.keyboard.down("Enter");
      await expect(list).toHaveCount(0);
      await expect(control).toBeFocused();
    }
    await gallery.keyboard.up("Enter");
  }
});

test.describe("dialog", () => {
  test("starts in the body, keeps Tab inside, and Escape returns to the button", async ({ gallery }) => {
    await button(gallery, "Edit project").press("Enter");
    const dialog = gallery.getByRole("dialog", { name: "Edit Notes" });
    await expect(dialog).toHaveAccessibleDescription("Changes apply to new chats.");
    await expect(dialog.getByLabel("Project name")).toBeFocused();
    const inside = () => dialog.evaluate((element) => element.contains(document.activeElement));
    for (let step = 0; step < 12; step += 1) {
      await gallery.keyboard.press("Tab");
      expect(await inside()).toBe(true);
    }
    await dialog.getByLabel("Project name").focus();
    await gallery.keyboard.press("Shift+Tab");
    await expect(dialog.getByRole("button", { name: "Close dialog" })).toBeFocused();
    await gallery.keyboard.press("Tab");
    await gallery.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(button(gallery, "Edit project")).toBeFocused();
  });

  test("text that scrolls takes focus, so the keyboard can read it", async ({ gallery }) => {
    await button(gallery, "Read terms").click();
    const last = gallery.getByText(/^Paragraph 30\./);
    await expect(last).not.toBeInViewport();
    await expect(gallery.getByRole("dialog").locator(":focus").filter({ has: last })).toHaveCount(1);
    // On a busy machine the browser can drop a key pressed just after the text got focus.
    await expect(async () => {
      await gallery.keyboard.press("End");
      await expect(last).toBeInViewport({ timeout: 500 });
    }).toPass();
    await expect(gallery.getByRole("button", { name: "Close dialog" })).toBeInViewport();
  });

  test("leaves focus where the content put it", async ({ gallery }) => {
    await button(gallery, "Compare").click();
    await expect(gallery.getByRole("dialog").getByLabel("Second")).toBeFocused();
  });

  test("closes on the backdrop, unless it may not be dismissed", async ({ gallery }) => {
    await button(gallery, "Edit project").click();
    await gallery.mouse.click(8, 300);
    await expect(gallery.getByRole("dialog")).toHaveCount(0);

    await button(gallery, "Set up").click();
    const setUp = gallery.getByRole("dialog", { name: "Set up the drive" });
    await gallery.mouse.click(8, 300);
    await gallery.keyboard.press("Escape");
    await expect(setUp).toBeVisible();
    await setUp.getByRole("button", { name: "Close dialog" }).click();
    await expect(setUp).toHaveCount(0);
  });

  test("the page behind takes neither focus nor presses", async ({ gallery }) => {
    await button(gallery, "Set up").click();
    await expect(gallery.getByRole("dialog")).toBeVisible();
    await pressAt(gallery, "Beside the menu");
    await expect(gallery.getByText(/^Last: nothing/)).toBeVisible();
    await expect
      .poll(() =>
        button(gallery, "Beside the menu").evaluate((behind) => {
          behind.focus();
          return document.activeElement === behind;
        }),
      )
      .toBe(false);
  });

  test("select, tooltip, menu and question inside answer Escape before it", async ({ gallery }) => {
    await button(gallery, "Edit project").click();
    const dialog = gallery.getByRole("dialog", { name: "Edit Notes" });

    await dialog.getByRole("combobox", { name: "Project model" }).click();
    await expect(gallery.getByRole("listbox")).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("listbox")).toHaveCount(0);
    await expect(dialog).toBeVisible();

    await gallery.keyboard.press("Tab");
    await expect(gallery.getByRole("tooltip", { name: "Lock project" })).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("tooltip")).toHaveCount(0);
    await expect(dialog).toBeVisible();

    await button(gallery, "Project actions").click();
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("menu")).toHaveCount(0);
    await expect(dialog).toBeVisible();

    await button(gallery, "Project actions").click();
    await gallery.getByRole("menuitem", { name: "Delete project" }).click();
    const question = gallery.getByRole("alertdialog", { name: "Delete this project?" });
    await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(question).toHaveCount(0);
    await expect(dialog).toBeVisible();
    await expect(button(gallery, "Project actions")).toBeFocused();

    await gallery.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(button(gallery, "Edit project")).toBeFocused();
  });

  test("a popover inside closes on its own, from Escape and from a press on the dialog", async ({ gallery }) => {
    await button(gallery, "Compare").click();
    const dialog = gallery.getByRole("dialog", { name: "Compare" });
    const filter = gallery.getByRole("dialog", { name: "Filter the comparison" });
    await button(gallery, "Filter").click();
    await expect(filter.getByLabel("Contains")).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(filter).toHaveCount(0);
    await expect(button(gallery, "Filter")).toBeFocused();
    await expect(dialog).toBeVisible();

    await button(gallery, "Filter").click();
    await expect(filter).toBeVisible();
    await dialog.getByRole("heading", { name: "Compare" }).click();
    await expect(filter).toHaveCount(0);
    await expect(dialog).toBeVisible();
  });

  test("Tab goes through a popover inside and on to the rest of the dialog", async ({ gallery }) => {
    await button(gallery, "Compare").click();
    const filter = gallery.getByRole("dialog", { name: "Filter the comparison" });
    await button(gallery, "Filter").press("Enter");
    await expect(filter.getByLabel("Contains")).toBeFocused();
    await gallery.keyboard.press("Shift+Tab");
    await expect(button(gallery, "Filter")).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(filter.getByLabel("Contains")).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(button(gallery, "Close dialog")).toBeFocused();
    await expect(filter).toHaveCount(0);
    await expect(gallery.getByRole("dialog", { name: "Compare" })).toBeVisible();
  });

  test("opened from a menu, it returns to the menu's button", async ({ gallery }) => {
    await button(gallery, "Project menu").press("Enter");
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByRole("dialog").getByLabel("Project name")).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(button(gallery, "Project menu")).toBeFocused();
  });
});

test.describe("alert dialog", () => {
  test("starts on Cancel and ignores a press outside", async ({ gallery }) => {
    await button(gallery, "Delete Alpha").click();
    const question = gallery.getByRole("alertdialog", { name: "Delete Alpha?" });
    await expect(question).toHaveAccessibleDescription("This cannot be undone.");
    await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
    await gallery.mouse.click(8, 300);
    await expect(question).toBeVisible();
    await gallery.keyboard.press("Enter");
    await expect(question).toHaveCount(0);
    await expect(button(gallery, "Delete Alpha")).toBeFocused();
  });

  test("waits while the action runs, says why it failed, and focus goes to the next row", async ({ gallery }) => {
    await button(gallery, "Delete Beta").click();
    const question = gallery.getByRole("alertdialog");
    const confirm = question.getByRole("button", { name: "Delete", exact: true });
    await confirm.click();
    await expect(confirm).toBeDisabled();
    await expect(confirm).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(question.getByRole("alert")).toHaveText("The drive did not answer. Try again.");
    await confirm.click();
    await expect(question).toHaveCount(0);
    await expect(button(gallery, "Delete Beta")).toHaveCount(0);
    await expect(button(gallery, "Delete Gamma")).toBeFocused();
  });

  test("closing together with the dialog that asked, it returns to the button that opened that one", async ({ gallery }) => {
    const dialog = gallery.getByRole("dialog", { name: "New note" });
    const question = gallery.getByRole("alertdialog", { name: "Discard the note?" });
    const note = dialog.getByLabel("Note");
    await button(gallery, "Write note").press("Enter");
    await expect(note).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(question.getByRole("button", { name: "Keep writing" })).toBeFocused();
    await gallery.keyboard.press("Enter");
    await expect(question).toHaveCount(0);
    await expect(note).toBeFocused();

    await gallery.keyboard.press("Escape");
    await expect(question.getByRole("button", { name: "Keep writing" })).toBeFocused();
    await gallery.keyboard.press("Tab");
    await gallery.keyboard.press("Enter");
    await expect(question).toHaveCount(0);
    await expect(dialog).toHaveCount(0);
    await expect(button(gallery, "Write note")).toBeFocused();

    await button(gallery, "Write note").click();
    await dialog.getByRole("button", { name: "Close dialog" }).click();
    await question.getByRole("button", { name: "Discard" }).click();
    await expect(dialog).toHaveCount(0);
    await expect(button(gallery, "Write note")).toBeFocused();
  });
});

test.describe("command palette and menu", () => {
  test("filters, runs with Enter and closes on the first Escape", async ({ gallery }) => {
    await button(gallery, "Search commands").press("Enter");
    const palette = gallery.getByRole("dialog", { name: "Commands" });
    const field = palette.getByRole("combobox", { name: "Commands" });
    await expect(field).toBeFocused();
    await field.fill("open");
    await expect(palette.getByRole("option")).toHaveCount(1);
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText("Ran: Open settings")).toBeVisible();
    await expect(palette).toHaveCount(0);
    await expect(button(gallery, "Search commands")).toBeFocused();

    await gallery.keyboard.press("Enter");
    await field.fill("nothing like this");
    await expect(palette.getByText("No results.")).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(palette).toHaveCount(0);
  });

  test("Enter held with another key is left alone", async ({ gallery }) => {
    await button(gallery, "Search commands").click();
    const palette = gallery.getByRole("dialog", { name: "Commands" });
    await palette.getByRole("combobox").fill("open");
    await expect(palette.getByRole("option")).toHaveCount(1);
    for (const key of ["Control", "Meta", "Alt", "Shift"]) await gallery.keyboard.press(`${key}+Enter`);
    await expect(palette).toBeVisible();
    await expect(gallery.getByText("Ran: nothing")).toBeAttached();
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText("Ran: Open settings")).toBeVisible();
  });

  // WebKit sends this Enter after the composition that confirmed a word has ended.
  const enter = (field: Locator, keyCode: number) =>
    field.evaluate((element, code) => {
      element.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", keyCode: code, bubbles: true, cancelable: true }));
    }, keyCode);

  for (const [name, open] of Object.entries({
    "the palette": async (page: Page) => {
      await button(page, "Search commands").click();
      const field = page.getByRole("dialog", { name: "Commands" }).getByRole("combobox");
      await field.fill("open");
      await expect(page.getByRole("option")).toHaveCount(1);
      return { field, ran: "Open settings" };
    },
    "a command menu": async (page: Page) => {
      const field = page.getByRole("textbox", { name: "Message" });
      await field.fill("/open");
      await expect(page.getByRole("option")).toHaveCount(1);
      return { field, ran: "Open settings" };
    },
    "a link of a message": async (page: Page) => {
      const field = page.getByRole("link", { name: "Guide link" });
      await field.focus();
      return { field, ran: "Guide link" };
    },
    "a file tree": async (page: Page) => {
      const field = page.getByRole("treeitem", { name: "notes.txt" });
      await field.focus();
      return { field, ran: "notes.txt" };
    },
  }))
    test(`the Enter of an input method does nothing in ${name}`, async ({ gallery }) => {
      const { field, ran } = await open(gallery);
      await enter(field, 229);
      await expect(gallery.getByText("Ran: nothing")).toBeAttached();
      await enter(field, 13);
      await expect(gallery.getByText(`Ran: ${ran}`)).toBeVisible();
    });

  test("the best match is highlighted even when it cannot run", async ({ gallery }) => {
    await button(gallery, "Search commands").click();
    const palette = gallery.getByRole("dialog", { name: "Commands" });
    const field = palette.getByRole("combobox");
    const highlighted = async () => {
      const id = await field.getAttribute("aria-activedescendant");
      return id && (await gallery.locator(`[id="${id}"]`).innerText());
    };
    await expect.poll(highlighted).toMatch(/^Export conversation/);
    await gallery.keyboard.press("Enter");
    await palette.getByRole("option", { name: /^Export/ }).click({ force: true });
    await expect(palette).toBeVisible();
    await expect(gallery.getByText("Ran: nothing")).toBeAttached();
    await gallery.keyboard.press("ArrowDown");
    await expect.poll(highlighted).toMatch(/^Rename conversation/);
    await gallery.keyboard.press("ArrowUp");
    await expect.poll(highlighted).toMatch(/^Export conversation/);
    await gallery.keyboard.press("ArrowUp");
    await expect.poll(highlighted).toMatch(/^Open settings/);
    await field.fill("con");
    await expect.poll(highlighted).toMatch(/^Export conversation/);
    await palette.getByRole("option", { name: /^Rename/ }).click();
    await expect(gallery.getByText("Ran: Rename conversation")).toBeVisible();
  });

  for (const theme of ["dark", "light"] satisfies Theme[]) {
    test(`the row Enter runs and the field with focus stand out, ${theme}`, async ({ gallery }) => {
      await pick(gallery, theme === "dark" ? "Dark" : "Light");
      const surface = token("color-surface-raised", theme);
      await gallery.getByLabel("Message").pressSequentially("/con");
      const suggestion = gallery.getByRole("listbox", { name: "Suggestions" }).locator('[aria-selected="true"]');
      expect(contrastRatio(await painted(suggestion, "boxShadow"), surface)).toBeGreaterThanOrEqual(3);
      await gallery.keyboard.press("Escape");

      await button(gallery, "Search commands").click();
      const palette = gallery.getByRole("dialog", { name: "Commands" });
      const row = (name: RegExp) => palette.getByRole("option", { name });
      const outline = async (name: RegExp) => contrastRatio(await painted(row(name), "boxShadow"), surface);
      await expect.poll(() => outline(/^Export/)).toBeGreaterThanOrEqual(3);
      expect((await painted(row(/^Rename/), "boxShadow"))[3]).toBe(0);
      await gallery.keyboard.press("ArrowDown");
      await expect.poll(() => outline(/^Rename/)).toBeGreaterThanOrEqual(3);
      expect((await painted(row(/^Export/), "boxShadow"))[3]).toBe(0);
      const border = await painted(palette.locator('[data-slot="input-group"]'), "borderTopColor");
      expect(border).toEqual(token("color-focus", theme).map(Math.round));
    });
  }

  test("the menu follows a text field that keeps focus", async ({ gallery }) => {
    const message = gallery.getByLabel("Message");
    await message.click();
    await gallery.keyboard.type("/");
    const list = gallery.getByRole("listbox", { name: "Suggestions" });
    await expect(list).toBeVisible();
    await expect(message).toBeFocused();
    const [menu, field] = await Promise.all([list.boundingBox(), message.boundingBox()]);
    expect(menu!.y + menu!.height).toBeLessThan(field!.y);
    expect(Math.abs(menu!.width - field!.width)).toBeLessThan(4);
    await gallery.keyboard.press("ArrowDown");
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText("Ran: Rename conversation")).toBeVisible();
    await expect(message).toHaveValue("");

    await gallery.keyboard.type("/");
    await expect(list).toBeVisible();
    await message.click();
    await expect(list).toBeVisible();
    await gallery.keyboard.press("Escape");
    await expect(list).toHaveCount(0);
    await expect(message).toBeFocused();
    await expect(message).toHaveValue("/");
    await gallery.keyboard.type("o");
    await expect(list).toBeVisible();
    await button(gallery, "Send").click();
    await expect(list).toHaveCount(0);
  });
});

test("page shortcuts can tell what is open", async ({ gallery }) => {
  const asked = async (answer: string) => {
    await gallery.keyboard.press("F2");
    await expect(gallery.getByText(/^Layers:/)).toHaveText(`Layers: ${answer}`);
  };
  await asked("0 open, page free");
  await button(gallery, "Actions").click();
  await expect(gallery.getByRole("menu")).toBeVisible();
  await asked("1 open, page free");
  await gallery.keyboard.press("Escape");
  await button(gallery, "Details").click();
  await gallery.getByRole("combobox", { name: "Format" }).click();
  await expect(gallery.getByRole("listbox")).toBeVisible();
  await asked("2 open, page free");
  await gallery.keyboard.press("Escape");
  await gallery.keyboard.press("Escape");
  await asked("0 open, page free");
  for (const opener of ["Edit project", "Delete Alpha", "View image", "Search commands"]) {
    await button(gallery, opener).click();
    await expect(gallery.getByRole("dialog").or(gallery.getByRole("alertdialog"))).toBeVisible();
    await gallery.keyboard.press("F2");
    await expect(gallery.getByText(/^Layers:/)).toHaveText(/page behind a dialog$/);
    await gallery.keyboard.press("Escape");
    await expect(gallery.getByRole("dialog").or(gallery.getByRole("alertdialog"))).toHaveCount(0);
    await asked("0 open, page free");
  }
});

test.describe("notifications", () => {
  test("show over a dialog, and pressing one leaves the dialog open", async ({ gallery }) => {
    await button(gallery, "Edit project").click();
    const dialog = gallery.getByRole("dialog", { name: "Edit Notes" });
    await dialog.getByRole("button", { name: "Notify" }).click();
    await expect(notices(gallery)).toHaveText("Saved to the drive.");
    await gallery.getByRole("button", { name: "Dismiss notification" }).click();
    await expect(notices(gallery)).toHaveCount(0);
    await expect(dialog).toBeVisible();
  });

  test("pressing one, or going to it with F6, keeps a popover open, and Escape dismisses it first", async ({ gallery }) => {
    await button(gallery, "Notify a problem").click();
    await button(gallery, "Details").click();
    const details = gallery.getByRole("dialog", { name: "Details of the file" });
    const field = details.getByLabel("File name");
    await expect(field).toBeFocused();
    await notices(gallery).getByText(/^The drive is full/).click();
    await expect(notices(gallery)).toBeFocused();
    await gallery.keyboard.press("F6");
    await expect(field).toBeFocused();
    await gallery.keyboard.press("F6");
    await expect(notices(gallery)).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(notices(gallery)).toHaveCount(0);
    await expect(field).toBeFocused();
    await gallery.keyboard.press("Escape");
    await expect(details).toHaveCount(0);
  });

  test("offer one action, which runs once and closes them", async ({ gallery }) => {
    const archive = gallery.getByRole("button", { name: "Archive", exact: true });
    await archive.click();
    await expect(gallery.getByText(/In the archive/)).toBeVisible();
    await gallery.keyboard.press("F6");
    await expect(notices(gallery)).toBeFocused();
    await gallery.keyboard.press("Tab");
    await expect(button(gallery, "Undo")).toBeFocused();
    await gallery.keyboard.press("Enter");
    await expect(gallery.getByText(/Not archived/)).toBeVisible();
    await expect(notices(gallery)).toHaveCount(0);
  });

  test("the oldest closes for good when there are too many", async ({ gallery }) => {
    await button(gallery, "Notify an update").click();
    await button(gallery, "Notify a problem").click();
    await button(gallery, "Notify").click();
    await expect(notices(gallery)).toHaveCount(3);
    await button(gallery, "Notify").click();
    await expect(notices(gallery).getByText("An update is ready.")).toHaveCount(0);
    await expect(notices(gallery)).toHaveCount(3);
    for (const left of [2, 1, 0]) {
      await gallery.getByRole("button", { name: "Dismiss notification" }).first().click();
      await expect(notices(gallery)).toHaveCount(left);
    }
  });

  test("stack down from the top right, clear of what is pressed at the bottom", async ({ gallery }) => {
    await button(gallery, "Notify an update").click();
    await button(gallery, "Notify a problem").click();
    await expect(notices(gallery)).toHaveCount(2);
    const boxOf = async (text: string | RegExp) => (await notices(gallery).filter({ hasText: text }).boundingBox())!;
    const { width, height } = gallery.viewportSize()!;
    // The newest is the first one, under where an app has its header bar.
    await expect.poll(async () => Math.round((await boxOf(/^The drive is full/)).y)).toBe(60);
    const newest = await boxOf(/^The drive is full/);
    await expect.poll(async () => Math.round((await boxOf("An update is ready.")).y)).toBe(Math.round(newest.y + newest.height + 12));
    expect(Math.round(newest.x + newest.width)).toBe(width - 16);
    const older = await boxOf("An update is ready.");
    expect(older.y + older.height).toBeLessThan(height / 2);
  });

  test("a message its owner keeps goes only when it is closed", async ({ gallery }) => {
    await button(gallery, "Keep a message").click();
    await expect(notices(gallery)).toHaveText("Kept by its owner.");
    await gallery.getByRole("button", { name: "Dismiss notification" }).click();
    await expect(gallery.getByText(/^Kept: 0/)).toBeVisible();
    await expect(notices(gallery)).toHaveCount(0);
  });
});

test("the image viewer fills the window, and Escape returns to its button", async ({ gallery }) => {
  await button(gallery, "View image").click();
  const viewer = gallery.getByRole("dialog", { name: "Image preview" });
  await expect(viewer.getByRole("img", { name: "Green" })).toBeVisible();
  await expect(viewer.getByRole("button", { name: "Close image preview" })).toBeFocused();
  const { width, height } = gallery.viewportSize()!;
  expect(await viewer.boundingBox()).toEqual({ x: 0, y: 0, width, height });
  await gallery.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  await expect(button(gallery, "View image")).toBeFocused();
});

test.describe("appearance", () => {
  const surfaces: Record<string, (page: Page) => Promise<void>> = {
    closed: async () => {},
    menu: async (page) => {
      await button(page, "Actions").click();
      await page.getByRole("menuitem", { name: "Move to" }).hover();
      await expect(page.getByRole("menuitem", { name: "Archive" })).toBeVisible();
    },
    select: async (page) => {
      await page.getByRole("combobox", { name: "Model", exact: true }).click();
      await expect(page.getByRole("listbox")).toBeVisible();
    },
    popover: async (page) => {
      await button(page, "Details").click();
      await expect(page.getByRole("dialog")).toBeVisible();
    },
    dialog: async (page) => {
      await button(page, "Edit project").click();
      await page.getByRole("dialog").getByRole("button", { name: "Notify" }).click();
      await expect(notices(page)).toBeVisible();
    },
    terms: async (page) => {
      await button(page, "Read terms").click();
      await expect(page.getByRole("dialog")).toBeVisible();
    },
    question: async (page) => {
      await button(page, "Delete Beta").click();
      await page.getByRole("alertdialog").getByRole("button", { name: "Delete", exact: true }).click();
      await expect(page.getByRole("alertdialog").getByRole("alert")).toBeVisible();
    },
    palette: async (page) => {
      await button(page, "Search commands").click();
      await expect(page.getByRole("option")).toHaveCount(3);
    },
    suggestions: async (page) => {
      await page.getByLabel("Message").pressSequentially("/con");
      await expect(page.getByRole("option")).toHaveCount(2);
    },
    notifications: async (page) => {
      await button(page, "Notify an update").click();
      await button(page, "Notify a problem").click();
      await expect(notices(page)).toHaveCount(2);
    },
    image: async (page) => {
      await button(page, "View image").click();
      await expect(page.getByRole("dialog")).toBeVisible();
    },
  };

  for (const theme of ["Dark", "Light"]) {
    for (const [name, show] of Object.entries(surfaces)) {
      test(`${name}, ${theme.toLowerCase()}`, async ({ gallery }) => {
        await pick(gallery, theme);
        await show(gallery);
        // Fades end before the colors are measured.
        await gallery.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => {}))));
        await gallery.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", `overlays-${name}-${theme.toLowerCase()}.png`) });
        expect(await accessibilityProblems(gallery)).toEqual([]);
      });
    }
  }
});
