import type { Approval, ApprovalList } from "@aidex/client/dto/sessions";
import { fileEdit, fileWrite, folderDelete } from "@aidex/client/testing";
import type { Page } from "@playwright/test";
import { answer, enterWorkspace, expect, openRoute, settled, test, type HostWindow } from "./fixtures";

/** The run that has two approvals to ask for, the second cut by the daemon. */
const waiting = { conversation: "session_APPROVAL", run: "run_APPROVAL" };

/** The lines of the diffs that are drawn; the library keeps them in a shadow root, which CSS here pierces. */
const drawnLines = (page: Page) => page.getByRole("main").locator("[data-line]");

const requests = (page: Page) => {
  const button = (name: RegExp) => page.getByRole("main").getByRole("button", { name });
  return { approve: button(/^approve/i), deny: button(/^deny/i) };
};


/** Waits until the run goes on after an answer, then lets it get to its next request. */
async function proceed(page: Page): Promise<void> {
  const status = () =>
    page.evaluate(async (id) => {
      const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
      const run = await host?.invoke("rpc_call", { method: "run.get", params: { id } });
      return (run as { status: string }).status;
    }, waiting.run);
  await expect.poll(status).toBe("running");
  await page.evaluate(
    (id) => (window as HostWindow).__AIDEX_MOCK_HOST__?.chat.proceed(id),
    waiting.run,
  );
}

type Asked = { tool_name: string; arguments: unknown; preview: unknown };

/** Starts a run in a conversation that has none and has it ask for `request`; returns the run's id. */
const askFor = (page: Page, request: Asked): Promise<string> =>
  page.evaluate(async (asked) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    if (!host) throw new Error("no mock host");
    const run = await host.invoke("rpc_call", {
      method: "message.send",
      params: { session_id: "session_CHAT", content: "Go on.", command_id: crypto.randomUUID() },
    });
    const { id } = run as { id: string };
    host.chat.ask(id, asked);
    return id;
  }, request);

/** The approvals of a run, as the daemon holds them now. */
const approvalsOf = (page: Page, run_id: string): Promise<Approval[]> =>
  page.evaluate(async (id) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    const list = await host?.invoke("rpc_call", { method: "approval.list", params: { run_id: id } });
    return (list as ApprovalList).approvals;
  }, run_id);

/** Fails calls of a method that loads a request. */
const fail = (
  page: Page,
  method: "approval.arguments" | "approval.preview",
  options?: { times?: number; answered?: number },
) =>
  page.evaluate(
    ([name, how]) => (window as HostWindow).__AIDEX_MOCK_HOST__?.fail(name, how),
    [method, options] as const,
  );

type HeldWindow = Window & {
  __TAURI_INTERNALS__: { invoke: (command: string, args?: { method?: string }) => Promise<unknown> };
  release?: () => void;
};

/** Holds back the answers to `approval.preview` until `release`. */
const holdPreviews = (page: Page) =>
  page.evaluate(() => {
    const held = window as unknown as HeldWindow;
    const { invoke } = held.__TAURI_INTERNALS__;
    const released = new Promise<void>((resolve) => (held.release = resolve));
    held.__TAURI_INTERNALS__.invoke = async (command, args) => {
      const answer = await invoke(command, args);
      if (args?.method === "approval.preview") await released;
      return answer;
    };
  });
const release = (page: Page) => page.evaluate(() => (window as unknown as HeldWindow).release?.());

const callsOf = (page: Page, method: string): Promise<number> =>
  page.evaluate(
    (name) => (window as HostWindow).__AIDEX_MOCK_HOST__?.calls.filter((call) => call === name).length ?? 0,
    method,
  );

test.beforeEach(async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
});

test("a run asks for one approval after the other, and loads the rest of a cut one", async ({
  page,
}) => {
  await openRoute(page, { page: "agent", id: waiting.conversation });
  const { approve, deny } = requests(page);

  await expect(deny).toBeEnabled();
  await answer(approve);
  await expect(approve).toHaveCount(0);

  await proceed(page);
  await expect(approve).toBeEnabled();
  await expect(deny).toBeEnabled();
  await answer(deny);
  await expect(deny).toHaveCount(0);

  await proceed(page);
  const { approvals } = await page.evaluate(async (run_id) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    const list = await host?.invoke("rpc_call", { method: "approval.list", params: { run_id } });
    return list as { approvals: { status: string }[] };
  }, waiting.run);
  expect(approvals.map(({ status }) => status)).toEqual(["approved", "denied"]);
});

test("the approvals of every waiting run are listed, and one answer leaves the others", async ({
  page,
}) => {
  await openRoute(page, { page: "security", tab: "approvals" });
  const { approve, deny } = requests(page);
  await expect(approve).toHaveCount(2);
  await answer(deny.first());
  await expect(approve).toHaveCount(1);
  await expect(approve).toBeEnabled();
});

const write = fileWrite(20 * 1024);
const large = [
  {
    name: "a 20 KB file write",
    request: write,
    counts: [`+${write.lines}`, "−0"],
    lines: write.lines,
  },
  { name: "a 40/40-line edit", request: fileEdit(40), counts: ["+40", "−40"], lines: 80 },
  { name: "a 40-file delete", request: folderDelete(40), counts: ["40 files"], lines: 0 },
];

for (const { name, request, counts, lines } of large)
  test(`${name} is loaded whole, shown with its true counts and approved`, async ({ page }) => {
    const run = await askFor(page, request);
    const [listed] = await approvalsOf(page, run);
    expect(listed.preview_truncated).toBe(true);

    await openRoute(page, { page: "chat", id: "session_CHAT" });
    const { approve } = requests(page);
    await expect(approve).toBeEnabled();
    // Whatever the diff's own drawing takes, it was done before the button could be pressed.
    expect(await drawnLines(page).count()).toBe(lines);
    for (const count of counts) await expect(page.getByRole("main").getByText(count, { exact: true })).toHaveCount(1);
    await expect(page.getByText("cut short")).toHaveCount(0);

    await answer(approve);
    await expect(approve).toHaveCount(0);
    const [decided] = await approvalsOf(page, run);
    expect(decided).toMatchObject({ id: listed.id, fingerprint: listed.fingerprint, status: "approved" });
  });

test("a delete of more files than are listed says so where it is approved", async ({ page }) => {
  const run = await askFor(page, folderDelete(5000));
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  const { approve, deny } = requests(page);
  await expect(approve).toBeEnabled();
  await expect(page.getByText("Files to delete (first 200 of 5000)")).toHaveCount(1);
  await expect(approve).toHaveAccessibleDescription(/Only 200 of 5000 files are listed/);
  // The list and the raw request are many screens long: the warning is in view with the buttons.
  await approve.scrollIntoViewIfNeeded();
  const warning = page.getByText("Only 200 of 5000 files are listed above. This request deletes all 5000.");
  await expect(warning).toBeInViewport({ ratio: 1 });
  await expect(deny).toBeInViewport({ ratio: 1 });
  await answer(approve);
  await expect(approve).toHaveCount(0);
  expect((await approvalsOf(page, run))[0].status).toBe("approved");
});

test("a request is loaded once, however often its conversation is read again", async ({ page }) => {
  const run = await askFor(page, write);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await expect(requests(page).approve).toBeEnabled();
  for (let time = 0; time < 3; time += 1) {
    const before = await callsOf(page, "conversation.get");
    // A run of the conversation has news, so it is read again.
    await page.evaluate(
      (task_id) => (window as HostWindow).__AIDEX_MOCK_HOST__?.emit({ type: "task.started", data: { task_id } }, { session_id: "session_CHAT" }),
      run,
    );
    await expect.poll(() => callsOf(page, "conversation.get")).toBeGreaterThan(before);
    await settled(page);
  }
  expect(await callsOf(page, "approval.preview")).toBe(1);
  expect(await callsOf(page, "approval.arguments")).toBe(1);
});

test("a request that did not load can be denied, or loaded again and approved", async ({ page }) => {
  // The second page of a preview fails, then the first of the arguments.
  const long = fileWrite(90 * 1024);
  await fail(page, "approval.preview", { answered: 1 });
  await fail(page, "approval.arguments");
  const run = await askFor(page, long);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  const { approve, deny } = requests(page);
  const problem = page.getByRole("main").getByText(/The rest of this request did not load/);
  const again = page.getByRole("main").getByRole("button", { name: "Try again" });

  await expect(problem).toBeVisible();
  await expect(approve).toBeDisabled();
  await expect(approve).toHaveAccessibleDescription(/did not load/);
  await expect(deny).toBeEnabled();

  await again.focus();
  await page.keyboard.press("Enter");
  await expect(problem).toBeVisible();
  await expect(approve).toBeDisabled();
  await expect(again).toBeEnabled();
  await expect(again).toBeFocused();

  await page.keyboard.press("Enter");
  await expect(problem).toHaveCount(0);
  await expect(approve).toBeEnabled();
  // The button that had focus is gone: focus is on the safe answer, not lost.
  await expect(deny).toBeFocused();
  await answer(approve);
  await expect(approve).toHaveCount(0);
  expect((await approvalsOf(page, run))[0].status).toBe("approved");
});

test("a request that did not load can be denied", async ({ page }) => {
  await fail(page, "approval.preview", { times: 100 });
  const run = await askFor(page, write);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  const { approve, deny } = requests(page);
  await expect(page.getByRole("main").getByText(/The rest of this request did not load/)).toBeVisible();
  await expect(approve).toBeDisabled();
  await answer(deny);
  await expect(deny).toHaveCount(0);
  expect((await approvalsOf(page, run))[0].status).toBe("denied");
});

test("a request over the size limit can only be denied", async ({ page }) => {
  const run = await askFor(page, fileWrite(1100 * 1024));
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  const { approve, deny } = requests(page);
  await expect(page.getByText("too large to show completely")).toBeVisible();
  await expect(approve).toBeDisabled();
  await expect(approve).toHaveAccessibleDescription(/too large/);
  await settled(page);
  expect(await callsOf(page, "approval.arguments")).toBe(0);
  await answer(deny);
  await expect(deny).toHaveCount(0);
  expect((await approvalsOf(page, run))[0].status).toBe("denied");
});

test("a request is approved only after its diff is drawn", async ({ page }) => {
  await askFor(page, write);
  // Every state the button was in, with the lines that were on screen in that frame.
  await page.evaluate(() => {
    const log: string[] = [];
    Object.assign(window, { log });
    const look = () => {
      const labels = [...document.querySelectorAll<HTMLButtonElement>("main button")];
      const approve = labels.find(({ textContent }) => textContent === "Approve once");
      const host = [...document.querySelectorAll("[data-slot=approval-card] *")].find(({ shadowRoot }) => shadowRoot);
      const lines = host?.shadowRoot?.querySelectorAll("[data-line]").length ?? 0;
      if (approve) log.push(`${approve.ariaDisabled === "true" ? "off" : "on"} ${lines}`);
      requestAnimationFrame(look);
    };
    look();
  });
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await expect(requests(page).approve).toBeEnabled();
  const log = await page.evaluate(() => (window as unknown as { log: string[] }).log);
  expect(log).toContain("off 0");
  expect(log.filter((entry) => entry.startsWith("on") && entry !== `on ${write.lines}`)).toEqual([]);
});

/** More than one page, so a load that goes on would ask again. */
const paged = fileWrite(90 * 1024);

for (const { name, leave, status } of [
  {
    name: "was denied",
    leave: (page: Page) => answer(requests(page).deny),
    status: "denied",
  },
  {
    name: "left the screen",
    leave: (page: Page) => openRoute(page, { page: "home" }),
    status: "pending",
  },
])
  test(`a load that ends after its request ${name} is dropped`, async ({ page }) => {
    await holdPreviews(page);
    const run = await askFor(page, paged);
    await openRoute(page, { page: "chat", id: "session_CHAT" });
    const { approve, deny } = requests(page);
    await expect(page.getByText("Loading the whole request…")).toBeVisible();
    await expect(approve).toBeDisabled();
    await expect(approve).toHaveAccessibleDescription(/loading/i);
    await expect(deny).toBeEnabled();

    await leave(page);
    await expect(approve).toHaveCount(0);
    await release(page);
    await settled(page);
    expect(await callsOf(page, "approval.preview")).toBe(1);
    expect(await callsOf(page, "approval.arguments")).toBe(0);
    await expect(approve).toHaveCount(0);
    expect((await approvalsOf(page, run))[0].status).toBe(status);
  });

test("a loaded request leaves the screen when the vault locks", async ({ page }) => {
  await askFor(page, paged);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  await expect(requests(page).approve).toBeEnabled();
  await expect(drawnLines(page)).toHaveCount(paged.lines);
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__?.lockVault());
  await expect(drawnLines(page)).toHaveCount(0);
  await expect(page.getByText("en.ts")).toHaveCount(0);
});

test("a diff that cannot be drawn is written out before it can be approved", async ({ page }) => {
  // The hunk does not say which lines it is about, so there is nothing to draw it against.
  const unified = "@@\n+one more line\n";
  const file = { path: "notes.txt", kind: "created", additions: 1, deletions: 0, unified };
  await askFor(page, {
    tool_name: "fs_write",
    arguments: { path: file.path, content: "one more line\n" },
    preview: { files: [file], files_omitted: 0 },
  });
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  const { approve, deny } = requests(page);
  await expect(deny).toBeEnabled();
  await expect(approve).toBeEnabled();
  await expect(page.getByRole("main").getByText("+one more line").first()).toBeVisible();
  await expect(page.getByText("Shown as text, because a diff would not show all of it.")).toBeVisible();
});

test("a request whose size changes while it loads is not approved", async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as unknown as HeldWindow).__TAURI_INTERNALS__;
    const { invoke } = internals;
    internals.invoke = async (command, args) => {
      const answer = await invoke(command, args);
      if (args?.method !== "approval.preview") return answer;
      const chunk = answer as { offset: number; total_bytes: number };
      return chunk.offset ? { ...chunk, total_bytes: chunk.total_bytes + 1 } : chunk;
    };
  });
  await askFor(page, paged);
  await openRoute(page, { page: "chat", id: "session_CHAT" });
  const { approve, deny } = requests(page);
  await expect(page.getByText(/did not load: it changed while loading/)).toBeVisible();
  await expect(approve).toBeDisabled();
  await expect(approve).toHaveAccessibleDescription(/approve it once all of it is shown/);
  await expect(deny).toBeEnabled();
});
