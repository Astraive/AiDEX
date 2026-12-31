import path from "node:path";
import type { Locator, Page } from "@playwright/test";
import { accentPresets } from "../src/themes/accents";
import { settledColors } from "./colors";
import { LONG_CODE, LONG_LINE } from "./gallery/chat/script";
import { accessibilityProblems, expect, pick, test, type Theme } from "./gallery";

test.use({ section: "chat" });

const THEMES: readonly Theme[] = ["dark", "light"];
const themeName = (theme: Theme) => (theme === "dark" ? "Dark" : "Light");
const section = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

const live = (page: Page) => section(page, "Live request");
const card = (page: Page) => live(page).locator('[data-slot="approval-card"]');
const deny = (page: Page) => card(page).getByRole("button", { name: /^Deny/ });
const approve = (page: Page) => card(page).getByRole("button", { name: /^Approve/ });
const decisions = (page: Page) => page.getByTestId("decisions");
const changeRequest = (page: Page) => live(page).getByRole("button", { name: "Change the request" });
const ask = (page: Page, what: "run a command" | "change a file") => live(page).getByRole("button", { name: `Ask to ${what}` });

/** Presses a button without moving the focus, as when a request arrives by itself. */
const pressWithoutFocus = (target: Locator) => target.evaluate((element: HTMLElement) => element.click());

test("the focus can wait on the status line, where no key does anything", async ({ gallery: page }) => {
  const line = section(page, "Status").getByRole("group", { name: "Status" }).first();
  await line.focus();
  await expect(line).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(line.getByRole("button", { name: "Stop" })).toBeFocused();
  // It is no stop of its own on the way back.
  await page.keyboard.press("Shift+Tab");
  await expect(line).not.toBeFocused();
});

test.describe("approval, with the time held still", () => {
  test.beforeEach(async ({ gallery: page }) => {
    await page.clock.install({ time: 0 });
    await page.reload();
    await expect(ask(page, "run a command")).toBeVisible();
    await page.clock.pauseAt(60_000);
  });
  /** The card has been painted; the pause starts now. */
  const paint = (page: Page) => page.clock.runFor(40);

  test("Enter does not approve within 300 ms of a card appearing", async ({ gallery: page }) => {
    await pressWithoutFocus(ask(page, "run a command"));
    await approve(page).focus();
    await page.keyboard.press("Enter");
    await paint(page);
    for (const wait of [0, 100, 150]) {
      await page.clock.runFor(wait);
      await page.keyboard.press("Enter");
      await page.keyboard.press("Space");
      await approve(page).click();
    }
    await expect(decisions(page)).toHaveText("none");
    await expect(card(page)).toBeVisible();

    await page.clock.runFor(100);
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("approved");
  });

  test("the pause starts over for the next request", async ({ gallery: page }) => {
    await pressWithoutFocus(ask(page, "run a command"));
    await paint(page);
    await page.clock.runFor(1000);
    // A second request takes the place of the first one, under the same key press.
    await pressWithoutFocus(ask(page, "run a command"));
    await approve(page).focus();
    await paint(page);
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("none");
  });

  test("a press that starts in the pause decides nothing, however late it is let go", async ({ gallery: page }) => {
    await pressWithoutFocus(ask(page, "run a command"));
    await paint(page);
    await approve(page).hover();
    await page.mouse.down();
    await page.clock.runFor(1000);
    await page.mouse.up();
    await expect(decisions(page)).toHaveText("none");

    // A slow press that starts after the pause is a decision, with the mouse and with the space bar.
    await page.mouse.down();
    await page.clock.runFor(1000);
    await page.mouse.up();
    await expect(decisions(page)).toHaveText("approved");

    await pressWithoutFocus(ask(page, "run a command"));
    await paint(page);
    await approve(page).focus();
    await page.keyboard.down("Space");
    await page.clock.runFor(1000);
    await page.keyboard.up("Space");
    await expect(decisions(page)).toHaveText("approved");
    await page.keyboard.down("Space");
    await page.clock.runFor(1000);
    await page.keyboard.up("Space");
    await expect(decisions(page)).toHaveText("approved, approved");
  });

  test("a press that the page gets late counts from when it was made", async ({ gallery: page }) => {
    // As when the page is busy: what it hears of a key now happened 200 ms ago.
    await page.evaluate(() =>
      window.addEventListener("keydown", (event) => Object.defineProperty(event, "timeStamp", { value: performance.now() - 200 }), true),
    );
    await pressWithoutFocus(ask(page, "run a command"));
    await approve(page).focus();
    await paint(page);
    await page.clock.runFor(400);
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("none");
    await page.clock.runFor(100);
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("approved");
  });

  test("the pause starts over when the same request asks for something else", async ({ gallery: page }) => {
    await pressWithoutFocus(ask(page, "run a command"));
    await approve(page).focus();
    await paint(page);
    await page.clock.runFor(1000);
    await pressWithoutFocus(changeRequest(page));
    await expect(card(page)).toContainText("rm -rf packages/ui/dist");
    await page.keyboard.press("Enter");
    await paint(page);
    await page.clock.runFor(200);
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("none");
    await page.clock.runFor(100);
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("approved");
  });

  test("a key that is held down decides nothing", async ({ gallery: page }) => {
    await ask(page, "run a command").focus();
    // The first press opens the card, which takes the focus while the key is still down.
    await page.keyboard.down("Enter");
    await expect(deny(page)).toBeFocused();
    await paint(page);
    await page.clock.runFor(1000);
    for (let repeat = 0; repeat < 5; repeat += 1) await page.keyboard.down("Enter");
    await approve(page).focus();
    for (let repeat = 0; repeat < 5; repeat += 1) await page.keyboard.down("Enter");
    await page.keyboard.up("Enter");
    await expect(decisions(page)).toHaveText("none");

    await deny(page).focus();
    await page.keyboard.press("Enter");
    await expect(decisions(page)).toHaveText("denied");
  });

  test("Deny comes first and has the focus, also with the keyboard", async ({ gallery: page }) => {
    await pressWithoutFocus(ask(page, "run a command"));
    await expect(deny(page)).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(approve(page)).toBeFocused();
  });

  test("a card does not take the focus from a text in progress", async ({ gallery: page }) => {
    const field = section(page, "Questions").getByRole("textbox", { name: "Another answer" }).first();
    await field.fill("In a file");
    await pressWithoutFocus(ask(page, "run a command"));
    await expect(card(page)).toBeVisible();
    await expect(field).toBeFocused();
  });

  test("a card does not take the focus while someone types, also in a field that is empty right now", async ({ gallery: page }) => {
    const field = section(page, "Questions").getByRole("textbox", { name: "Another answer" }).first();
    await field.focus();
    await page.keyboard.press("a");
    await page.keyboard.press("Backspace");
    await page.clock.runFor(1500);
    await pressWithoutFocus(ask(page, "run a command"));
    await expect(card(page)).toBeVisible();
    await expect(field).toBeFocused();

    // Nobody has typed for a while: the field only still has the focus.
    await page.clock.runFor(1500);
    await pressWithoutFocus(ask(page, "run a command"));
    await expect(deny(page)).toBeFocused();
  });

  test("a card does not take the focus from a terminal", async ({ gallery: page }) => {
    // A terminal takes its keys in a field that never holds any text.
    await page.evaluate(() => {
      const terminal = document.createElement("div");
      terminal.className = "xterm";
      terminal.innerHTML = '<textarea aria-label="Terminal"></textarea>';
      document.body.append(terminal);
    });
    const terminal = page.getByRole("textbox", { name: "Terminal" });
    await terminal.focus();
    await pressWithoutFocus(ask(page, "run a command"));
    await expect(card(page)).toBeVisible();
    await expect(terminal).toBeFocused();
  });

  for (const [what, attributes] of [
    ["an open dialog", { role: "dialog", "aria-modal": "true", tabindex: "-1" }],
    ["an open menu", { role: "menu" }],
  ] as const)
    test(`a card does not take the focus out of ${what}`, async ({ gallery: page }) => {
      await page.evaluate((given) => {
        const layer = document.createElement("div");
        for (const [name, value] of Object.entries({ ...given, "data-open": "" })) layer.setAttribute(name, value);
        layer.innerHTML = "<button>Inside</button>";
        document.body.append(layer);
      }, attributes);
      const inside = page.getByRole("button", { name: "Inside" });
      await inside.focus();
      await pressWithoutFocus(ask(page, "run a command"));
      await expect(card(page)).toBeVisible();
      await expect(inside).toBeFocused();
      await paint(page);
      await page.clock.runFor(1000);
      await page.keyboard.press("Enter");
      await expect(decisions(page)).toHaveText("none");

      // Once it is closed, the next request takes the focus as always.
      await inside.evaluate((element) => element.parentElement!.remove());
      await pressWithoutFocus(ask(page, "run a command"));
      await expect(deny(page)).toBeFocused();
    });

  test("a request that expires can no longer be approved", async ({ gallery: page }) => {
    const expiring = section(page, "Approvals").locator('[data-slot="approval-card"]').first();
    await expect(expiring).toContainText(/Expires in \d:\d\d/);
    await page.clock.runFor(5 * 60_000);
    await expect(expiring).toContainText("This request expired.");
    await expect(expiring.getByRole("button", { name: /^Approve/ })).toHaveAttribute("aria-disabled", "true");
    await expect(expiring.getByRole("button", { name: /^Deny/ })).not.toHaveAttribute("aria-disabled", "true");
  });
});

test("file changes must be on screen before they can be approved", async ({ gallery: page }) => {
  let release: () => void = () => {};
  const released = new Promise<void>((resolve) => (release = resolve));
  await page.route("**/ApprovalDiff-*.js", async (route) => {
    await released;
    return route.fallback();
  });
  await page.reload();
  await ask(page, "change a file").click();
  await expect(card(page)).toContainText("Loading the change");
  await expect(approve(page)).toHaveAttribute("aria-disabled", "true");
  await page.waitForTimeout(400);
  await approve(page).click({ force: true });
  await expect(decisions(page)).toHaveText("none");

  release();
  await expect(card(page).locator("[data-line]").first()).toBeVisible();
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");
  await page.waitForTimeout(400);
  await approve(page).click();
  await expect(decisions(page)).toHaveText("approved");
});

test("a request whose files change must show the new ones before it can be approved", async ({ gallery: page }) => {
  let release: () => void = () => {};
  const released = new Promise<void>((resolve) => (release = resolve));
  await page.route("**/ApprovalDiff-*.js", async (route) => {
    await released;
    return route.fallback();
  });
  await page.reload();
  await ask(page, "change a file").click();
  await expect(approve(page)).toHaveAttribute("aria-disabled", "true");

  // There is nothing to show yet, and then there is.
  await changeRequest(page).click();
  await expect(card(page)).toContainText("The change is still being written.");
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");
  await changeRequest(page).click();
  await expect(card(page)).toContainText("Loading the change");
  await expect(approve(page)).toHaveAttribute("aria-disabled", "true");
  await page.waitForTimeout(400);
  await approve(page).click({ force: true });
  await expect(decisions(page)).toHaveText("none");
  release();
  await expect(card(page).locator("[data-line]").first()).toBeVisible();
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");

  // One more file, and one less.
  await changeRequest(page).click();
  await expect(card(page).getByRole("group", { name: "Changes to src/list.ts" }).locator("[data-line]").first()).toBeVisible();
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");
  await changeRequest(page).click();
  await expect(card(page).getByRole("group", { name: /^Changes to/ })).toHaveCount(1);
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");
  await page.waitForTimeout(400);
  await approve(page).click();
  await expect(decisions(page)).toHaveText("approved");
});

test("changes show as text when the diff view does not load", async ({ gallery: page }) => {
  await page.route("**/ApprovalDiff-*.js", (route) =>
    route.fulfill({ contentType: "text/javascript", body: 'throw new Error("not available")' }),
  );
  await page.reload();
  await ask(page, "change a file").click();
  await expect(card(page).getByRole("group", { name: "Changes to src/limit.ts" })).toContainText("+  return items >= LIMIT;");
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");
});

test("changes show as text when the diff view stays empty", async ({ gallery: page }) => {
  // The view draws into its own document fragment, which never reaches the page here.
  await page.addInitScript(() => {
    Element.prototype.attachShadow = () => document.createElement("template").content as unknown as ShadowRoot;
  });
  await page.reload();
  await ask(page, "change a file").click();
  await expect(card(page)).toBeVisible();
  await page.waitForTimeout(1000);
  await expect(approve(page)).toHaveAttribute("aria-disabled", "true");
  await expect(card(page).getByRole("group", { name: "Changes to src/limit.ts" })).toContainText("+  return items >= LIMIT;", { timeout: 10_000 });
  await expect(approve(page)).not.toHaveAttribute("aria-disabled", "true");
});

test("a request is shown whole: lines wrap, names are not cut, and unseen characters have a mark", async ({ gallery: page }) => {
  const cards = section(page, "Approvals").locator('[data-slot="approval-card"]');
  await expect(cards.locator("[data-line]").first()).toBeVisible();
  for (const width of [1280, 420]) {
    await page.setViewportSize({ width, height: 900 });
    const cut = await cards.evaluateAll((elements) =>
      elements.flatMap((card) =>
        [...card.querySelectorAll("*")]
          .filter((part) => !part.closest(".sr-only") && part.scrollWidth > part.clientWidth + 1 && getComputedStyle(part).overflowX !== "visible")
          .map((part) => part.outerHTML.slice(0, 200)),
      ),
    );
    expect(cut, `${width} px wide`).toEqual([]);
  }
  const hidden = cards.filter({ hasText: "echo safe" });
  await expect(hidden).toContainText("echo safe [U+202E]txt.exe");
  // Two spaces in a name take up the room of two.
  await expect(hidden.getByText("~/projects/my  aidex")).toHaveCSS("white-space", /break-spaces/);
  // Empty lines cannot push the end of a text out of sight.
  await hidden.getByRole("button", { name: "Raw request" }).click();
  await expect(hidden.getByRole("group", { name: "As it was sent" })).toContainText('"shell_exec"\n[40 empty lines]\n}');
  await expect(cards.getByRole("group", { name: "Changes to run.sh" })).toContainText("+echo yes\n[6 empty lines]\n exit 0");
});

test("a request that is not whole yet can only be denied, and says why", async ({ gallery: page }) => {
  const partial = section(page, "Partial request");
  const loading = partial.locator('[data-slot="approval-card"]').first();
  await expect(loading.getByRole("button", { name: "Approve once: Run a command" })).toHaveAccessibleDescription("Loading the whole request");
  await expect(loading.getByRole("button", { name: /^Approve/ })).toHaveAttribute("aria-disabled", "true");
  await expect(loading.getByRole("button", { name: /^Deny/ })).not.toHaveAttribute("aria-disabled", "true");
  await expect(loading.getByRole("button", { name: "Try again" })).toHaveCount(0);

  const failed = partial.locator('[data-slot="approval-card"]').last();
  const yes = failed.getByRole("button", { name: /^Approve/ });
  const again = failed.getByRole("button", { name: "Try again" });
  await expect(failed).toContainText("The rest of this request did not load.");
  await expect(yes).toHaveAttribute("aria-disabled", "true");
  await again.focus();
  await page.keyboard.press("Enter");
  // It fails once more: the button stays, and with it the focus.
  await expect(again).toHaveAttribute("aria-disabled", "true");
  await expect(again).not.toHaveAttribute("aria-disabled", "true");
  await expect(again).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(failed).toContainText("bun run --cwd packages/ui test");
  await expect(again).toHaveCount(0);
  await expect(failed.getByRole("button", { name: /^Deny/ })).toBeFocused();
  await expect(yes).not.toHaveAttribute("aria-disabled", "true");
});

test("a diff whose elements are put back on the page is drawn again", async ({ gallery: page }) => {
  await expect(section(page, "Diff put back").locator("[data-line]")).toHaveCount(6);
});

test("a long request says that it goes on and can be shown at once", async ({ gallery: page }) => {
  const long = section(page, "Approvals").locator('[data-slot="approval-card"]').filter({ hasText: "node -e" });
  const body = long.getByRole("group", { name: "Request details" });
  const last = long.getByText("rm -rf build");
  /** How far the body still scrolls down, in pixels. */
  const left = () => body.evaluate((element) => element.scrollHeight - element.clientHeight - element.scrollTop);
  await expect(long).toContainText("This request goes on below.");
  await body.focus();
  // The keys scroll over several frames, so the line below is read once the text has arrived.
  await page.keyboard.press("End");
  await expect.poll(left).toBeLessThanOrEqual(1);
  await expect(long).toContainText("This is the end of the request.");
  await page.keyboard.press("Home");
  await expect.poll(() => body.evaluate((element) => element.scrollTop)).toBe(0);
  await expect(long).toContainText("This request goes on below.");

  await long.getByRole("button", { name: "Show all of it" }).click();
  await expect(body).toBeFocused();
  await expect(long).not.toContainText("This request goes on below.");
  expect(await body.evaluate((element) => element.scrollHeight - element.clientHeight)).toBeLessThanOrEqual(1);
  await expect(last).toBeVisible();
});

test("warnings stay beside the decision, however long the request is", async ({ gallery: page }) => {
  const long = section(page, "Approvals").locator('[data-slot="approval-card"]').filter({ hasText: "node -e" });
  const body = long.getByRole("group", { name: "Request details" });
  const warning = long.getByText("It deletes the build folder.");
  const yes = long.getByRole("button", { name: /^Approve/ });
  await expect(yes).toHaveAccessibleDescription(/It deletes the build folder\./);
  await expect(body.getByText("It deletes the build folder.")).toHaveCount(0);
  await page.setViewportSize({ width: 1280, height: 400 });
  for (const all of [false, true]) {
    if (all) await long.getByRole("button", { name: "Show all of it" }).click();
    await yes.scrollIntoViewIfNeeded();
    await expect(warning).toBeInViewport({ ratio: 1 });
    await expect(long.getByRole("button", { name: /^Deny/ })).toBeInViewport({ ratio: 1 });
    const gap = await long.evaluate((element) => {
      const top = (selector: string) => element.querySelector(selector)!.getBoundingClientRect().top;
      return top('button[aria-label^="Approve"]') - top("[id]:has(> p > svg)");
    });
    expect(gap).toBeGreaterThan(0);
    expect(gap).toBeLessThan(60);
  }
});

test("a change that a diff view would not show whole is text, and a file without text says why", async ({ gallery: page }) => {
  const files = section(page, "Approvals").locator('[data-slot="approval-card"]').filter({ hasText: "Change 4 files" });
  await expect(files.getByRole("group", { name: "Changes to run.sh" })).toContainText("new mode 100755");
  await expect(files.getByRole("group", { name: "Changes to logo.png" })).toContainText("Binary file, so there is no text to compare.");
  await expect(files.getByRole("group", { name: /limits\.ts$/ })).toContainText("New file");
});

test("no theme changes how an approval looks", async ({ gallery: page }) => {
  const approvals = section(page, "Approvals");
  const open = approvals.locator('[data-slot="approval-card"]').nth(1);
  await expect(open.locator("[data-line]").first()).toBeVisible();
  // An answered request keeps them too, closed or with its details open.
  const answered = approvals.locator('[data-aidex-colors]:not([data-slot="approval-card"])');
  await expect(answered).toHaveCount(3);
  const denied = answered.filter({ hasText: "Denied" });
  await denied.getByRole("button", { name: "Change 1 file" }).click();
  await expect(denied.locator("[data-line]").first()).toBeVisible();
  const look = async () => ({
    open: await settledColors(open),
    approved: await settledColors(answered.filter({ hasText: "Approved" })),
    denied: await settledColors(denied),
  });
  for (const theme of THEMES) {
    await pick(page, themeName(theme));
    await pick(page, accentPresets[0].label);
    await page.mouse.move(0, 0);
    const before = await look();
    await pick(page, accentPresets[4].label);
    // A theme that would make "Deny" vanish and the warning look like a success.
    await page.evaluate(() => {
      const names = new Set<string>();
      for (const sheet of document.styleSheets) {
        for (const match of [...sheet.cssRules].map((rule) => rule.cssText).join("\n").matchAll(/--(?:aidex-)?(?:color-)?[a-z-]+(?=\s*:)/g)) names.add(match[0]);
      }
      for (const name of names) if (/color|background|foreground|primary|secondary|accent|muted|border|input|ring|destructive|card|popover/.test(name)) document.documentElement.style.setProperty(name, "rgb(1, 2, 3)");
    });
    await expect(page.locator("body")).toHaveCSS("color", "rgb(1, 2, 3)");
    const after = await look();
    expect(after.open.some((part) => part.startsWith("SPAN"))).toBe(true);
    expect(after, theme).toEqual(before);
    await page.evaluate(() => document.documentElement.removeAttribute("style"));
    await pick(page, accentPresets[1].label);
  }
});

test("questions are answered one at a time, with the keyboard alone", async ({ gallery: page }) => {
  const question = section(page, "Questions").locator('[data-slot="question-card"]').first();
  await expect(question).toContainText("Question 1 of 3");
  await question.getByRole("radio").first().focus();
  await page.keyboard.press("2");
  await page.keyboard.press("Enter");
  await expect(question).toContainText("Question 2 of 3");
  await page.keyboard.press("1");
  await page.keyboard.press("3");
  await page.keyboard.press("Control+Enter");
  await expect(question).toContainText("Question 3 of 3");
  await question.getByRole("textbox", { name: "What should the setting be called?" }).fill("limit");
  await page.keyboard.press("Enter");

  const answered = section(page, "Questions").getByRole("button", { name: "Answered 3 questions" });
  await answered.click();
  await expect(section(page, "Questions").locator("dd").first()).toHaveText("In the code");
  await expect(section(page, "Questions").locator("dd").nth(1)).toHaveText("Types, Build");
  await expect(section(page, "Questions").locator("dd").nth(2)).toHaveText("limit");
});

test("a question and its answer stay on the card while the answer is sent", async ({ gallery: page }) => {
  const question = section(page, "Sent questions").locator('[data-slot="question-card"]').first();
  const sent = page.getByTestId("sent");
  await question.getByRole("textbox", { name: "Another answer" }).fill("Links");
  await page.keyboard.press("Enter");
  await expect(question).toContainText("Question 2 of 2");
  await question.getByRole("checkbox", { name: "Types" }).focus();
  await page.keyboard.press("Space");
  await question.getByRole("textbox", { name: "Another answer" }).fill("Spelling");
  const height = await question.evaluate((element) => element.getBoundingClientRect().height);
  await page.keyboard.press("Enter");

  const answers = '[[["Links"],["Types","Spelling"]]]';
  await expect(sent).toHaveText(answers);
  await expect(question.getByRole("button", { name: "Send answers" })).toHaveAttribute("aria-disabled", "true");
  const field = question.getByRole("textbox", { name: "Another answer" });
  /** What the reader said is there, and nothing else is. */
  const stays = async () => {
    await expect(question.getByRole("group", { name: "Which checks should run?" })).toBeVisible();
    await expect(question.getByRole("checkbox", { name: "Types" })).toBeChecked();
    await expect(question.getByRole("checkbox", { name: "Tests" })).not.toBeChecked();
    await expect(field).toHaveValue("Spelling");
    expect(await question.evaluate((element) => element.getBoundingClientRect().height)).toBe(height);
  };
  await stays();
  await expect(field).toBeFocused();

  // Nothing changes the answer or sends it again.
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  for (const name of ["Types", "Tests"]) {
    await question.getByRole("checkbox", { name }).focus();
    await page.keyboard.press("Space");
    await page.keyboard.press("1");
    await page.keyboard.press("2");
    await question.getByRole("checkbox", { name }).click({ force: true });
  }
  await question.getByRole("button", { name: "Send answers" }).click({ force: true });
  await question.getByRole("button", { name: "Go on without an answer" }).click({ force: true });
  await stays();
  await expect(sent).toHaveText(answers);

  // The answer got lost: it is still there to be sent again.
  await section(page, "Sent questions").getByRole("button", { name: "Lose the answer" }).click();
  await expect(question.getByRole("alert")).toHaveText("The answer could not be sent. Try again.");
  await question.getByRole("checkbox", { name: "Tests" }).click({ force: true });
  await question.getByRole("button", { name: "Send answers" }).click();
  await expect(sent).toHaveText('[[["Links"],["Types","Spelling"]],[["Links"],["Types","Tests","Spelling"]]]');
});

test("a question is not sent without an answer", async ({ gallery: page }) => {
  const question = section(page, "Questions").locator('[data-slot="question-card"]').nth(1);
  await question.getByRole("button", { name: "Send answer" }).click();
  await expect(question.getByText("Choose or type an answer first.")).toBeVisible();
});

test("colors arrive after the code and leave its text and size as they are", async ({ gallery: page }) => {
  let release: () => void = () => {};
  const released = new Promise<void>((resolve) => (release = resolve));
  await page.route("**/HighlightedCode-*.js", async (route) => {
    await released;
    return route.fallback();
  });
  await page.reload();
  const code = section(page, "Messages").locator('[data-slot="code"] pre');
  await expect(code).toContainText("return items >= LIMIT;");
  const plain = { text: await code.textContent(), box: await code.boundingBox() };
  expect(await code.locator("span[style]").count()).toBe(0);
  release();
  await expect(code.locator("span[style]").first()).toBeVisible();
  expect(await code.textContent()).toBe(plain.text);
  expect(await code.boundingBox()).toEqual(plain.box);
});

test("long code gets its colors a part at a time, and all of its text stays", async ({ gallery: page }) => {
  await section(page, "Tool calls").getByRole("button", { name: /src\/items\.ts/ }).click();
  const code = section(page, "Tool calls").getByRole("figure", { name: "src/items.ts" }).locator("code");
  await expect(code).toBeVisible();
  const height = await code.evaluate((element) => element.getBoundingClientRect().height);
  await expect(code.locator("span[style]", { hasText: "item299" }).first()).toBeAttached({ timeout: 20_000 });
  expect(await code.evaluate((element) => element.textContent)).toBe(LONG_CODE);
  expect(await code.evaluate((element) => element.getBoundingClientRect().height)).toBe(height);
});

test("code with a very long line stays plain", async ({ gallery: page }) => {
  const calls = section(page, "Tool calls");
  const code = (name: string) => calls.getByRole("figure", { name }).locator("code");
  await calls.getByRole("button", { name: /dist\/items\.js/ }).click();
  await code("dist/items.js").scrollIntoViewIfNeeded();
  await calls.getByRole("button", { name: /README\.md/ }).click();
  await expect(code("README.md").locator("span[style]").first()).toBeVisible();
  await page.waitForTimeout(500);
  expect(await code("dist/items.js").locator("span").count()).toBe(0);
  expect(await code("dist/items.js").textContent()).toBe(LONG_LINE);
});

test("a tool call opens to its detail and find-in-page can reach it", async ({ gallery: page }) => {
  const calls = section(page, "Tool calls");
  const row = calls.getByRole("button", { name: /^Ran bun run dev/ });
  // Not drawn before someone asks for it.
  await expect(calls.getByText("Ready on port 3311")).toHaveCount(0);
  await row.click();
  await expect(calls.getByText("Ready on port 3311")).toBeVisible();
  await row.click();
  await expect(row).toHaveAttribute("aria-expanded", "false");
  await expect(calls.locator('[hidden="until-found"]')).not.toHaveCount(0);
});

test("the chat parts have no accessibility problems", async ({ gallery: page }) => {
  test.slow();
  await expect(page.locator("[data-line]").first()).toBeVisible();
  for (const theme of THEMES) {
    await pick(page, themeName(theme));
    expect(await accessibilityProblems(page), theme).toEqual([]);
  }
});

for (const theme of THEMES) {
  test(`pictures of the chat parts: ${theme}`, async ({ gallery: page }) => {
    await pick(page, themeName(theme));
    await expect(page.locator("[data-line]").first()).toBeVisible();
    await page.screenshot({ path: path.join(__dirname, "..", "dist", "e2e", "shots", `chat-${theme}.png`), fullPage: true });
  });
}

test("a list of programs shows names, commands and unseen characters exactly", async ({ gallery: page }) => {
  const programs = section(page, "Programs").getByRole("list", { name: "Files that would run" }).getByRole("listitem");
  await expect(programs).toHaveCount(3);
  await expect(programs.nth(1)).toHaveText("Extension.omp/extensions/lint 12 files");
  await expect(programs.nth(2)).toContainText("notes runs python3 server/notes.py [U+202E]yp.txt");
});
