import type { RuntimeSession } from "@aidex/client/dto/runtimeSession";
import type { Run, SessionDetail, ToolCall } from "@aidex/client/dto/sessions";
import type { RpcResult } from "@aidex/client/rpc";
import { fileEdit } from "@aidex/client/testing";
import type { Page } from "@playwright/test";
import { answer, enterWorkspace, expect, openRoute, settled, sidePanel, test, type HostWindow } from "./fixtures";

type Approvals = { approvals: { id: string; status: string; fingerprint: string }[] };

/** A thread whose run is still going, one that waits for an answer, and one that is quiet (the mock host's). */
const working = { id: "session_AGENT", run: "run_AGENT", question: /Two tabs refreshing at the same time/ };
const waiting = { id: "session_APPROVAL", run: "run_APPROVAL" };
const quiet = "session_CHAT";

const main = (page: Page) => page.getByRole("main");
const transcript = (page: Page) => page.getByRole("log", { name: "Conversation" });
const field = (page: Page) => main(page).getByRole("textbox", { name: "Message" });
const button = (page: Page, name: string) => main(page).getByRole("button", { name, exact: true });
const approve = (page: Page) => main(page).getByRole("button", { name: /^Approve once/ });
const deny = (page: Page) => main(page).getByRole("button", { name: /^Deny/ });
/** The line over the message field that says what the thread is doing. */
const status = (page: Page) => main(page).getByRole("group", { name: "Status" });

/** The questions an agent asks. */
const question = (page: Page, text: string) => transcript(page).getByRole("group", { name: "Question" }).filter({ hasText: text });

type Host = NonNullable<HostWindow["__AIDEX_MOCK_HOST__"]>;
type Chat = Host["chat"];

/** Moves a run along, as `ChatScript` says. */
const chat = <K extends keyof Chat>(page: Page, step: K, ...args: Parameters<Chat[K]>) =>
  page.evaluate(
    ([name, values]) => {
      const { chat } = (window as HostWindow).__AIDEX_MOCK_HOST__!;
      return (chat[name] as (...values: unknown[]) => unknown)(...values);
    },
    [step, args] as const,
  ) as Promise<ReturnType<Chat[K]>>;

/** What a run says about itself while it works; none of it is saved. */
const tell = (page: Page, session: string, run: string, ...events: { type: string; data: object }[]) =>
  page.evaluate(
    ([session_id, agent_id, list]) => {
      const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
      for (const { type, data } of list) host.emit({ type, data: { agent_id, ...data } }, { session_id });
    },
    [session, run, events] as const,
  );

/** Asks the daemon, as another window would. */
const ask = <T>(page: Page, method: string, params: object) =>
  page.evaluate(
    ([name, values]) => (window as HostWindow).__AIDEX_MOCK_HOST__!.invoke("rpc_call", { method: name, params: values }),
    [method, params] as const,
  ) as Promise<T>;

const callsOf = (page: Page, method: string) =>
  page.evaluate((name) => (window as HostWindow).__AIDEX_MOCK_HOST__!.calls.filter((call) => call === name).length, method);
const lastRun = async (page: Page, id: string): Promise<Run> =>
  (await ask<SessionDetail>(page, "conversation.get", { id })).runs.at(-1)!;

type Invoke = (command: string, args?: { method?: string; params?: unknown }) => Promise<unknown>;
type HeldWindow = Window & { __TAURI_INTERNALS__: { invoke: Invoke }; letGo?: () => unknown };

/** Breaks the connection to the events, which cannot be made again until `letGo`. */
const cutOff = (page: Page) =>
  page.evaluate(() => {
    const held = window as unknown as HeldWindow;
    const { invoke } = held.__TAURI_INTERNALS__;
    let isCut = true;
    held.letGo = () => (isCut = false);
    held.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (isCut && command === "rpc_subscribe") throw { code: "unavailable", kind: "daemon_unavailable", message: "connection closed" };
      return invoke(command, args);
    };
    (window as HostWindow).__AIDEX_MOCK_HOST__!.endSubscriptions("connection closed");
  });

/** Holds back calls of one method until `letGo`. */
const hold = (page: Page, method: string) =>
  page.evaluate((name) => {
    const held = window as unknown as HeldWindow;
    const { invoke } = held.__TAURI_INTERNALS__;
    const free = new Promise<void>((resolve) => (held.letGo = resolve));
    held.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (args?.method === name) await free;
      return invoke(command, args);
    };
  }, method);
const letGo = (page: Page) => page.evaluate(() => void (window as unknown as HeldWindow).letGo?.());

async function openThread(page: Page, id: string) {
  await openRoute(page, { page: "agent", id });
  await settled(page);
}

/** Answers with Enter, which counts only a moment after the request appeared. */
const answerByKey = (page: Page) =>
  expect(async () => {
    await page.keyboard.press("Enter");
    await expect(deny(page)).toHaveCount(0, { timeout: 500 });
  }).toPass();

/** Notes what the app sends with a method, for `sent`. */
const record = (page: Page, method: string) =>
  page.evaluate((name) => {
    const held = window as unknown as HeldWindow & { sent?: unknown[] };
    const { invoke } = held.__TAURI_INTERNALS__;
    const sent = (held.sent = [] as unknown[]);
    held.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (args?.method === name) sent.push(args.params);
      return invoke(command, args);
    };
  }, method);
const sent = (page: Page) => page.evaluate(() => (window as unknown as { sent?: unknown[] }).sent);

/** Opens a thread of a runtime that can ask questions, with a run that works. */
async function openRuntimeThread(page: Page): Promise<{ id: string; run: string }> {
  const { id } = await ask<SessionDetail>(page, "conversation.create", {
    title: "Dev server",
    workspace_id: "wsp_01FINAPP",
    mode: "agent",
    provider_id: "runtime",
    model_id: "default",
    permission_mode: "supervised",
    runtime_id: "omp",
  });
  const run = await ask<Run>(page, "message.send", { session_id: id, content: "Start it", command_id: "command_1" });
  await openThread(page, id);
  await expect(status(page)).toContainText("Working");
  return { id, run: run.id };
}

/** Sends from the message field, and gives the run that began. */
async function send(page: Page, id: string, text: string): Promise<string> {
  await field(page).fill(text);
  await field(page).press("Enter");
  await expect(status(page)).toContainText("Working");
  return (await lastRun(page, id)).id;
}

test.beforeEach(async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
});

test("an answer appears as it is written, and stays once it is done", async ({ page }) => {
  await openThread(page, quiet);
  const run = await send(page, quiet, "Is exFAT safe on a stick?");
  await expect(field(page)).toHaveValue("");
  await expect(transcript(page).getByText("Is exFAT safe on a stick?")).toHaveCount(1);
  await expect(field(page)).toBeDisabled();

  await chat(page, "stream", run, "Mostly. It has ");
  await expect(transcript(page).getByText("Mostly. It has")).toBeVisible();
  await chat(page, "stream", run, "**no journal**.");
  await expect(transcript(page).getByText("Mostly. It has no journal.")).toBeVisible();

  await chat(page, "finish", run, { reply: "Mostly. It has **no journal**." });
  await expect(status(page)).toHaveCount(0);
  await expect(transcript(page).getByText("Mostly. It has no journal.")).toHaveCount(1);
  await expect(field(page)).toBeEnabled();
  await expect(button(page, "Stop")).toHaveCount(0);
});

test("a run shows what it thinks, plans and does while it works", async ({ page }) => {
  await openThread(page, quiet);
  const run = await send(page, quiet, "Look into it");
  await tell(page, quiet, run, { type: "agent.thinking_delta", data: { text: "The lock file may be stale." } });
  await transcript(page).getByRole("button", { name: /^Thinking/ }).click();
  await expect(transcript(page).getByText("The lock file may be stale.")).toBeVisible();

  const phases = [{ name: "Fix", items: [{ text: "Find the lock", status: "in_progress" }, { text: "Test it", status: "pending" }] }];
  await tell(page, quiet, run, { type: "agent.todos", data: { phases } });
  await transcript(page).getByRole("button", { name: /^0 of 2 tasks done.*Find the lock/ }).click();
  await expect(transcript(page).getByText("Test it")).toBeVisible();

  const command = (id: string, text: string): ToolCall => {
    const args = JSON.stringify({ command: text });
    const whole = { arguments_bytes: args.length, arguments_truncated: false, provider_metadata_omitted: false };
    return { id, name: "shell_exec", arguments: args, ...whole };
  };
  const calls = [{ call: command("call_1", "bun test") }, { call: command("call_2", "bun run build") }];
  await chat(page, "callTools", run, calls, "Running the tests.");
  await chat(page, "begin", run);
  await expect(transcript(page).getByText("Running the tests.")).toBeVisible();
  const output = { process_id: "process_1", stream: "stdout", chunk: "12 pass\n" };
  await tell(page, quiet, run, { type: "process.output", data: output });
  await expect(transcript(page).getByText("12 pass")).toBeVisible();
  // It is the first command that prints, and the second one has not begun.
  const first = transcript(page).getByRole("button", { name: /^Running.*bun test/ });
  await expect(first).toHaveAttribute("aria-expanded", "true");
  await expect(transcript(page).getByRole("button", { name: /bun run build.*Waiting$/ })).toHaveAttribute("aria-expanded", "false");

  const result = { exit_code: 0, stdout: "12 pass\n1 skipped\n", stderr: "", duration_ms: 40 };
  await chat(page, "answer", run, JSON.stringify(result));
  await chat(page, "begin", run);
  await chat(page, "answer", run, JSON.stringify({ ...result, stdout: "built\n", duration_ms: 90 }));
  await expect(transcript(page).getByRole("button", { name: /^Ran.*bun test$/ })).toBeVisible();
  await expect(transcript(page).getByText("exit 0 · 40 ms")).toBeVisible();
  await chat(page, "finish", run, { reply: "All pass." });
  await expect(transcript(page).getByText("All pass.")).toHaveCount(1);
});

test("a change is approved from the diff it shows, and only the daemon says that it was", async ({ page }) => {
  await openThread(page, quiet);
  const run = await send(page, quiet, "Fix the port");
  const id = await chat(page, "ask", run, fileEdit(3));
  await expect(status(page)).toContainText("Waiting for your answer");
  await expect(main(page).locator("[data-line]").first()).toBeVisible();
  await expect(approve(page)).toBeEnabled();

  await hold(page, "approval.respond");
  await answer(approve(page));
  // Nothing is said to be approved before it is, and it cannot be answered twice.
  await expect(approve(page)).toBeDisabled();
  await expect(deny(page)).toBeDisabled();
  await expect(status(page)).toContainText("Waiting for your answer");
  await letGo(page);
  await expect(approve(page)).toHaveCount(0);
  await expect(status(page)).toContainText("Working");
  // The button that had the focus is gone. While the message field is off it goes to the status line, where a
  // key that was meant for something else does not end the work, and then to the field.
  await expect(status(page)).toBeFocused();
  await page.keyboard.press("Space");
  await page.keyboard.press("Enter");
  await settled(page);
  expect(await callsOf(page, "run.cancel")).toBe(0);
  expect((await lastRun(page, quiet)).status).toBe("running");

  await chat(page, "proceed", run);
  const { approvals } = await ask<Approvals>(page, "approval.list", { run_id: run });
  expect(approvals).toMatchObject([{ id, status: "approved" }]);
  await chat(page, "finish", run, { reply: "The port is fixed." });
  await expect(field(page)).toBeFocused();
});

test("a request that is denied is not done, and the run goes on", async ({ page }) => {
  await openThread(page, waiting.id);
  await deny(page).focus();
  await answerByKey(page);
  // The next request takes its place, and the first call says how it went.
  await expect(transcript(page).getByText("Denied")).toBeVisible();
  await expect(status(page)).toBeFocused();
  // One press too many does not end the work, and Tab is all it takes to get to its buttons.
  await page.keyboard.press("Enter");
  await settled(page);
  expect(await callsOf(page, "run.cancel")).toBe(0);
  await page.keyboard.press("Tab");
  await expect(button(page, "Stop following")).toBeFocused();
  await chat(page, "proceed", waiting.run);
  await expect(deny(page)).toBeEnabled();
  await expect(deny(page)).toBeFocused();
  const { approvals } = await ask<Approvals>(page, "approval.list", { run_id: waiting.run });
  expect(approvals.map((approval) => approval.status)).toEqual(["denied", "pending"]);
});

test("the focus is not lost with a request that is answered elsewhere", async ({ page }) => {
  await openThread(page, quiet);
  const run = await send(page, quiet, "Fix the port");
  await chat(page, "ask", run, fileEdit(3));
  await deny(page).focus();
  const [{ id, fingerprint }] = (await ask<Approvals>(page, "approval.list", { run_id: run })).approvals;
  await ask(page, "approval.respond", { id, fingerprint, approved: false, command_id: "elsewhere" });
  await expect(deny(page)).toHaveCount(0);
  await expect(status(page)).toBeFocused();

  const { id: thread, run: asking } = await openRuntimeThread(page);
  const request_id = await chat(page, "question", asking, "Which port should it use?");
  await question(page, "Which port should it use?").getByRole("textbox").focus();
  await ask(page, "runtime.session.answer", { session_id: thread, request_id, reply: { type: "cancelled" } });
  await expect(question(page, "Which port should it use?")).toHaveCount(0);
  await expect(status(page)).toBeFocused();
});

for (const { name, open, inside } of [
  {
    name: "the command palette",
    open: (page: Page) => page.keyboard.press("ControlOrMeta+k"),
    inside: (page: Page) => page.getByRole("dialog").getByRole("combobox"),
  },
  {
    name: "a dialog",
    open: (page: Page) => main(page).getByRole("button", { name: "Artifacts" }).click(),
    inside: (page: Page) => page.getByRole("dialog", { name: "Artifacts" }).locator(":focus"),
  },
])
  test(`a request that comes while ${name} is open does not take the focus or a key`, async ({ page }) => {
    await openThread(page, quiet);
    const run = await send(page, quiet, "Fix the port");
    await open(page);
    await expect(inside(page)).toBeFocused();
    // Someone who typed just now keeps the focus anyway, so this waits until that is over.
    await page.waitForTimeout(2200);
    await chat(page, "ask", run, fileEdit(3));
    await expect(approve(page)).toBeEnabled();
    await expect(inside(page)).toBeFocused();
    // Long enough that a press on the card would count.
    await page.waitForTimeout(1000);
    await expect(inside(page)).toBeFocused();
    await page.keyboard.press("Enter");
    await settled(page);
    const { approvals } = await ask<Approvals>(page, "approval.list", { run_id: run });
    expect(approvals.map((approval) => approval.status)).toEqual(["pending"]);
    expect(await callsOf(page, "approval.respond")).toBe(0);
  });

test("an answer that does not arrive leaves the request open and says why", async ({ page }) => {
  await openThread(page, waiting.id);
  await hold(page, "approval.respond");
  await answer(deny(page));
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("approval.respond"));
  await letGo(page);
  await expect(transcript(page).getByRole("alert")).toContainText("Database disk image is malformed.");
  await answer(deny(page));
  await expect(transcript(page).getByText("Denied")).toBeVisible();
});

test("a request nobody can answer any more has no buttons and says why", async ({ page }) => {
  await openThread(page, waiting.id);
  await expect(deny(page)).toHaveCount(1);
  await chat(page, "finish", waiting.run, { status: "interrupted", error: "The runtime process ended." });
  await expect(transcript(page).getByText(/The work ended before anyone answered/).first()).toBeVisible();
  await expect(deny(page)).toHaveCount(0);
  await expect(approve(page)).toHaveCount(0);
  await expect(transcript(page).getByText("The runtime process ended.")).toBeVisible();
  await expect(status(page)).toHaveCount(0);
});

test("Stop ends the work, and Stop following leaves it going", async ({ page }) => {
  await openThread(page, working.id);
  await button(page, "Stop following").click();
  await expect(status(page)).toContainText("Not following");
  await expect(button(page, "Stop")).toBeVisible();
  expect((await lastRun(page, working.id)).status).toBe("running");

  // What it writes meanwhile does not show, until the thread is followed again.
  await chat(page, "save", working.run, "Both tabs now share one refresh.");
  await settled(page);
  await expect(transcript(page).getByText("Both tabs now share one refresh.")).toHaveCount(0);
  await button(page, "Follow again").click();
  await expect(status(page)).toContainText("Working");
  await expect(transcript(page).getByText("Both tabs now share one refresh.")).toHaveCount(1);
  await chat(page, "stream", working.run, " The tests ");
  await chat(page, "save", working.run, "Both tabs now share one refresh. The tests ");
  await chat(page, "stream", working.run, "pass.");
  await expect(transcript(page).getByText("Both tabs now share one refresh. The tests pass.")).toHaveCount(1);

  await button(page, "Stop").click();
  await expect(status(page)).toHaveCount(0);
  await expect(transcript(page).getByText("Stopped.")).toBeVisible();
  expect((await lastRun(page, working.id)).status).toBe("cancelled");
  await expect(field(page)).toBeEnabled();
});

test("a lost connection is said and comes back with what was missed", async ({ page }) => {
  await openThread(page, working.id);
  await cutOff(page);
  await expect(status(page)).toContainText("Connection lost");
  await expect(button(page, "Stop following")).toHaveCount(0);
  await chat(page, "save", working.run, "Written while nobody listened.");
  await letGo(page);
  await expect(status(page)).toContainText("Working", { timeout: 20_000 });
  await expect(transcript(page).getByText("Written while nobody listened.")).toHaveCount(1);
  await chat(page, "finish", working.run, { reply: "Done now." });
  await expect(transcript(page).getByText("Done now.")).toHaveCount(1);
});

test("a lock takes the thread off the screen until the drive is unlocked", async ({ page }) => {
  await openThread(page, working.id);
  await expect(transcript(page).getByText(working.question)).toBeVisible();
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await expect(main(page).getByText("The drive is locked")).toBeVisible();
  await expect(page.getByText(working.question)).toHaveCount(0);
  await expect(main(page).getByRole("heading", { level: 1 })).toHaveText("Locked thread");
  await field(page).fill("Anyone there?");
  await field(page).press("Enter");
  expect(await callsOf(page, "message.send")).toBe(0);

  // Unlocked elsewhere, the thread comes back by itself.
  await ask(page, "vault.unlock", { passphrase: "aidex" });
  await expect(transcript(page).getByText(working.question)).toBeVisible({ timeout: 15_000 });
  await expect(status(page)).toContainText("Working");
});

test("a model provider that fails says why, and the message can be sent again", async ({ page }) => {
  await openThread(page, quiet);
  const run = await send(page, quiet, "Write a haiku");
  await chat(page, "stream", run, "Snow on");
  await chat(page, "finish", run, { status: "failed", error: "The provider is overloaded. Try again in a minute." });
  await expect(transcript(page).getByText("The provider is overloaded. Try again in a minute.")).toBeVisible();
  await expect(status(page)).toHaveCount(0);

  await button(page, "Try again").click();
  await expect(status(page)).toContainText("Working");
  const next = await lastRun(page, quiet);
  expect(next.id).not.toBe(run);
  await chat(page, "finish", next.id, { reply: "Snow on the old stick" });
  await expect(transcript(page).getByText("Snow on the old stick")).toBeVisible();
  // Asked twice, so it is there twice; only the last answer can be tried again.
  await expect(transcript(page).getByText("Write a haiku")).toHaveCount(2);
  await expect(button(page, "Try again")).toHaveCount(0);
});

test("a message that did not arrive stays, and is sent once", async ({ page }) => {
  await openThread(page, quiet);
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("message.send"));
  await field(page).fill("Are you there?");
  await field(page).press("Enter");
  const unsent = main(page).getByRole("group", { name: "Message that was not sent" });
  await expect(unsent.getByText("Are you there?")).toBeVisible();

  await unsent.getByRole("button", { name: "Edit" }).click();
  await expect(unsent).toHaveCount(0);
  await expect(field(page)).toHaveValue("Are you there?");
  await expect(field(page)).toBeFocused();

  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("message.send"));
  await field(page).press("Enter");
  await unsent.getByRole("button", { name: "Send again" }).click();
  await expect(unsent).toHaveCount(0);
  await expect(status(page)).toContainText("Working");
  await expect(transcript(page).getByText("Are you there?")).toHaveCount(1);
});

test("during an emergency stop the first message of a thread waits in its field, and starts one thread", async ({ page }) => {
  await ask(page, "emergency.stop", {});
  const isNew = main(page).getByRole("heading", { name: "What would you like to work on?" });
  await field(page).fill("Sort my notes");
  await field(page).press("Enter");
  await expect(main(page).getByRole("alert")).toContainText("An emergency stop is in effect");
  await expect(main(page).getByRole("alert")).toBeInViewport();
  await expect(field(page)).toHaveValue("Sort my notes");
  await expect(field(page)).toBeEnabled();
  await expect(isNew).toBeVisible();

  await ask(page, "emergency.resume", {});
  await field(page).press("Enter");
  await expect(status(page)).toContainText("Working");
  await expect(transcript(page).getByText("Sort my notes")).toHaveCount(1);
  await expect(main(page).getByRole("alert")).toHaveCount(0);
  await expect(field(page)).toHaveValue("");
  expect(await callsOf(page, "conversation.create")).toBe(1);
});

/** Loads the app again with a host that answers as `prepare` says from the start. */
async function reloadWith(page: Page, prepare: () => void) {
  await page.addInitScript(prepare);
  await page.reload();
  await enterWorkspace(page);
}

test("a thread whose provider has no key says so and sends nothing", async ({ page }) => {
  await reloadWith(page, () => {
    const failures = [{ provider_id: "anthropic", kind: "credential_unavailable", message: "no key" }];
    const list = { models: [], failures, default_model: null, network: "online" };
    (window as HostWindow).__AIDEX_MOCK_HOST__!.respond("model.list", list as never);
  });
  await openThread(page, quiet);
  await expect(transcript(page)).toBeVisible();
  await field(page).fill("Are you there?");
  await expect(main(page).getByText("The API key for Anthropic is missing.")).toBeVisible();
  await expect(button(page, "Send")).toBeDisabled();
  await field(page).press("Enter");
  await settled(page);
  expect(await callsOf(page, "message.send")).toBe(0);
});

test("a saved thread can still send when only the check of its agent failed", async ({ page }) => {
  await reloadWith(page, () => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("runtime.health", { times: 100 }));
  const { run } = await openRuntimeThread(page);
  await chat(page, "finish", run, { reply: "It runs." });
  await expect(field(page)).toBeEnabled();
  await field(page).fill("And the tests?");
  await expect(main(page).getByText("cannot run yet")).toHaveCount(0);
  await field(page).press("Enter");
  await expect(status(page)).toContainText("Working");
});

test("a thread of an agent goes on after the drive was locked and unlocked elsewhere", async ({ page }) => {
  const { run } = await openRuntimeThread(page);
  await chat(page, "finish", run, { reply: "It runs." });
  await expect(transcript(page).getByText("It runs.")).toBeVisible();
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await expect(main(page).getByText("The drive is locked")).toBeVisible();
  await settled(page);
  await ask(page, "vault.unlock", { passphrase: "aidex" });
  await expect(transcript(page).getByText("It runs.")).toBeVisible({ timeout: 15_000 });
  await field(page).fill("And the tests?");
  await expect(button(page, "Send")).toBeEnabled({ timeout: 15_000 });
  await field(page).press("Enter");
  await expect(status(page)).toContainText("Working");
});

test("a new thread is read from the top", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 500 });
  await openRoute(page, { page: "chat" });
  const title = main(page).getByRole("heading", { name: "What would you like to work on?" });
  await expect(title).toBeInViewport();
  const projects = main(page).getByRole("list", { name: "Projects" });
  await expect(projects).not.toBeInViewport();
  await field(page).fill("Hello");
  await expect(title).toBeInViewport();
  // What does not fit scrolls above the message field.
  await projects.scrollIntoViewIfNeeded();
  await expect(projects).toBeInViewport();
  await expect(field(page)).toBeInViewport();
});

test("a file stays in the composer until its message has arrived", async ({ page }) => {
  // The mock host takes no uploads by itself.
  await page.evaluate(() => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__!;
    host.respond("attachment.upload.begin", { upload_id: "upload_1", chunk_bytes: 262_144 });
    host.respond("attachment.upload.chunk", { received: 4 });
    host.respond("attachment.upload.commit", {
      id: "att_NOTES",
      session_id: "session_CHAT",
      name: "notes.txt",
      kind: "text",
      mime: "text/plain",
      size: 4,
      animated: false,
      excluded: false,
      sha256: "00".repeat(32),
      source: "file",
      state: "staged",
      created_at: Date.now(),
    });
  });
  await openThread(page, quiet);
  const tray = main(page).getByRole("button", { name: "Remove notes.txt" });
  await page.locator('input[type="file"]').setInputFiles({ name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("One.") });
  await expect(tray).toBeEnabled();
  await settled(page);
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("message.send"));
  await field(page).fill("Read this");
  await field(page).press("Enter");
  const unsent = main(page).getByRole("group", { name: "Message that was not sent" });
  await expect(unsent.getByText("notes.txt")).toBeVisible();
  // The message holds it, so it cannot be taken away here, also when the thread is opened again.
  await expect(tray).toBeDisabled();
  await openRoute(page, { page: "home" });
  await openThread(page, quiet);
  await expect(tray).toBeDisabled();

  // Back in the composer it can be taken away, or sent with the message.
  await unsent.getByRole("button", { name: "Edit" }).click();
  await expect(tray).toBeEnabled();
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.fail("message.send"));
  await field(page).press("Enter");
  await unsent.getByRole("button", { name: "Send again" }).click();
  await expect(status(page)).toContainText("Working");
  await expect(tray).toHaveCount(0);
});

test("an agent's question is answered in the thread, and stays until the run has the answer", async ({ page }) => {
  const { id, run } = await openRuntimeThread(page);
  await button(page, "Stop").focus();
  const request_id = await chat(page, "question", run, "Which port should it use?");
  await expect(status(page)).toContainText("Waiting for your answer");
  await expect(button(page, "Stop")).toBeFocused();
  await record(page, "runtime.session.answer");
  await hold(page, "runtime.session.answer");
  const asked = question(page, "Which port should it use?");
  await asked.getByRole("textbox", { name: "Which port should it use?" }).fill("4000");
  await page.keyboard.press("Enter");
  await expect(asked.getByRole("button", { name: "Send answer" })).toBeDisabled();
  await expect(status(page)).toContainText("Waiting for your answer");
  await letGo(page);
  await expect(asked).toHaveCount(0);
  await expect(status(page)).toContainText("Working");
  await expect(status(page)).toBeFocused();
  const answers = [{ id: "question_1", selected: [], text: "4000" }];
  expect(await sent(page)).toEqual([{ session_id: id, request_id, reply: { type: "answers", answers } }]);
});

test("a question can still be answered after leaving and following again, and also while not following", async ({ page }) => {
  const { id, run } = await openRuntimeThread(page);
  await chat(page, "question", run, "Which port should it use?");
  await expect(question(page, "Which port should it use?")).toBeVisible();
  await button(page, "Stop following").click();
  await expect(status(page)).toContainText("Not following");
  await chat(page, "question", run, "Which host?");
  await button(page, "Follow again").click();
  await expect(status(page)).toContainText("Waiting for 2 answers");
  await expect(question(page, "Which host?")).toBeVisible();

  await button(page, "Stop following").click();
  await expect(status(page)).toContainText("Not following");
  await question(page, "Which port should it use?").getByRole("button", { name: "Go on without an answer" }).click();
  // Answering shows what came of it, so the thread is followed again.
  await expect(question(page, "Which port should it use?")).toHaveCount(0);
  await expect(status(page)).toContainText("Waiting for your answer");
  const { questions } = await ask<RuntimeSession>(page, "runtime.session.get", { session_id: id });
  expect(questions.map((asked) => asked.questions[0].text)).toEqual(["Which host?"]);
});

test("questions are right again after a lost connection and after a lock", async ({ page }) => {
  const { id, run } = await openRuntimeThread(page);
  const first = await chat(page, "question", run, "Which port should it use?");
  await expect(question(page, "Which port should it use?")).toBeVisible();
  await cutOff(page);
  await expect(status(page)).toContainText("Connection lost");
  // Answered elsewhere, and another one asked, while nothing arrives here.
  await ask(page, "runtime.session.answer", { session_id: id, request_id: first, reply: { type: "cancelled" } });
  await chat(page, "question", run, "Which host?");
  await letGo(page);
  await expect(question(page, "Which host?")).toBeVisible({ timeout: 20_000 });
  await expect(question(page, "Which port should it use?")).toHaveCount(0);
  await expect(status(page)).toContainText("Waiting for your answer");

  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
  await expect(main(page).getByText("The drive is locked")).toBeVisible();
  await expect(question(page, "Which host?")).toHaveCount(0);
  await ask(page, "vault.unlock", { passphrase: "aidex" });
  await expect(question(page, "Which host?")).toBeVisible({ timeout: 15_000 });
  await expect(status(page)).toContainText("Waiting for your answer");
});

test("a thread that takes long to read says so, and one that cannot be read says why", async ({ page }) => {
  await hold(page, "conversation.get");
  await openRoute(page, { page: "agent", id: working.id });
  await expect(main(page).getByRole("status").filter({ hasText: "Loading the thread" })).toBeVisible();
  await letGo(page);
  await expect(transcript(page).getByText(working.question)).toBeVisible();
  await expect(main(page).getByText("Loading the thread")).toHaveCount(0);

  await openRoute(page, { page: "agent", id: "session_NONE" });
  await expect(main(page).getByText("This thread could not be opened")).toBeVisible();
  await expect(main(page).getByText("Conversation not found.")).toBeVisible();
});

test("a thread is read when something happens, not by the clock", async ({ page }) => {
  for (const id of [working.id, waiting.id, quiet]) {
    await openThread(page, id);
    const before = await callsOf(page, "conversation.get");
    await page.waitForTimeout(3000);
    expect(await callsOf(page, "conversation.get"), id).toBe(before);
  }
});

for (const { name, page: route, content } of [
  { name: "Plan and tasks", page: "execution", content: /Task graph/ },
  { name: "Changes", page: "checkpoints", content: /original bytes/ },
] as const)
  test(`after a lock ${name} comes back without reading the thread by the clock`, async ({ page }) => {
    await openRoute(page, { page: route, id: working.id });
    const panel = sidePanel(page);
    await expect(panel.getByText(content).first()).toBeVisible();
    await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__!.lockVault());
    await expect(panel.getByText(content)).toHaveCount(0);
    await expect(panel.getByText(/^Unlock the drive to see/)).toBeVisible();
    await settled(page);
    const before = await callsOf(page, "conversation.get");
    await page.waitForTimeout(6000);
    expect(await callsOf(page, "conversation.get")).toBe(before);

    await ask(page, "vault.unlock", { passphrase: "aidex" });
    await expect(panel.getByText(content).first()).toBeVisible({ timeout: 15_000 });
  });

type Trust = RpcResult<"runtime.workspace_trust.get">;
const hook = { kind: "hook", path: ".omp/hooks/pre/bash.ts" } as const;
const server = { kind: "server", path: ".mcp.json", name: "notes", command: "python3 server/notes.py" } as const;
/** What the mock host takes as the files as they are now. */
const NOW = "0".repeat(64);

/** Sends a message to a project with files that Oh My Pi would run, and gives the question about them. */
async function sendToProject(page: Page, digest: string, items: Trust["items"]) {
  await bring(page, digest, items);
  await page.getByRole("button", { name: "New thread in lattice-graph" }).click();
  await page.getByRole("button", { name: /^Model: / }).click();
  await page.keyboard.type("runtime default");
  await page.getByRole("option").filter({ hasText: "Oh My Pi" }).first().click();
  await settled(page);
  await record(page, "runtime.workspace_trust.set");
  await field(page).fill("Fix the build");
  await field(page).press("Enter");
  const dialog = page.getByRole("dialog", { name: /run files from lattice-graph/ });
  await expect(dialog.getByRole("button", { name: "Do not trust" })).toBeFocused();
  return dialog;
}
/** The project brings these files. */
const bring = (page: Page, digest: string, items: Trust["items"]) =>
  page.evaluate(
    (now) =>
      (window as HostWindow).__AIDEX_MOCK_HOST__!.respond("runtime.workspace_trust.get", {
        id: "omp",
        workspace_id: "workspace_LATTICE",
        state: "undecided",
        ...now,
      }),
    { digest, items },
  );
const started = async (page: Page) => (await callsOf(page, "message.send")) + (await callsOf(page, "agent.start"));

test("closing the question about the files of a project answers nothing, and the message waits", async ({ page }) => {
  const dialog = await sendToProject(page, NOW, [hook, server]);
  await expect(dialog.getByText(".omp/hooks/pre/bash.ts")).toBeVisible();
  await expect(dialog.getByText("python3 server/notes.py")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(field(page)).toHaveValue("Fix the build");
  expect(await sent(page)).toEqual([]);
  expect(await started(page)).toBe(0);
});

for (const [name, trusted] of [
  ["Do not trust", false],
  ["Trust and run them", true],
] as const)
  test(`"${name}" is sent for the files that were shown, and then the message goes`, async ({ page }) => {
    const dialog = await sendToProject(page, NOW, [hook, server]);
    expect(await started(page)).toBe(0);
    await dialog.getByRole("button", { name }).click();
    await expect(dialog).toHaveCount(0);
    await expect(status(page)).toContainText("Working");
    expect(await sent(page)).toMatchObject([{ id: "omp", trusted, digest: NOW }]);
    expect(await started(page)).toBe(1);
  });

test("files that change while someone reads the list are shown before they can be trusted", async ({ page }) => {
  const dialog = await sendToProject(page, "1".repeat(64), [hook]);
  await expect(dialog.getByText("python3 server/notes.py")).toHaveCount(0);
  await bring(page, NOW, [hook, server]);
  await dialog.getByRole("button", { name: "Trust and run them" }).click();
  await expect(dialog.getByRole("alert")).toContainText("The files changed just now.");
  await expect(dialog.getByText("python3 server/notes.py")).toBeVisible();
  // Another press of the same key does not trust the new list.
  await expect(dialog.getByRole("button", { name: "Do not trust" })).toBeFocused();
  expect(await started(page)).toBe(0);

  await page.keyboard.press("Enter");
  await expect(status(page)).toContainText("Working");
  expect(await sent(page)).toMatchObject([
    { trusted: true, digest: "1".repeat(64) },
    { trusted: false, digest: NOW },
  ]);
});
