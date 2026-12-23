import type { Page } from "@playwright/test";
import {
  enterWorkspace,
  expect,
  openRoute,
  settled,
  test,
  type HostWindow,
} from "./fixtures";

/** The conversation whose run is still going (packages/client/src/testing/desktop). */
const running = { conversation: "session_AGENT", run: "run_AGENT" };

const stream = (page: Page, text: string) =>
  page.evaluate(
    ([run, chunk]) => (window as HostWindow).__AIDEX_MOCK_HOST__?.chat.stream(run, chunk),
    [running.run, text],
  );

test.beforeEach(async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
});

test("a run's output appears as it streams and is in the conversation once it ends", async ({
  page,
}) => {
  await openRoute(page, { page: "execution", id: running.conversation });
  await settled(page);
  const answer = page.getByRole("main").getByText("Both tabs now share one refresh.");
  await stream(page, "Both tabs now ");
  await stream(page, "share one refresh.");
  await expect(answer).toBeVisible();

  await page.evaluate(
    (run) =>
      (window as HostWindow).__AIDEX_MOCK_HOST__?.chat.finish(run, {
        reply: "Both tabs now share one refresh.",
      }),
    running.run,
  );
  await openRoute(page, { page: "agent", id: running.conversation });
  await expect(answer).toHaveCount(1);
});

test("a stream that ends is opened again and keeps delivering", async ({ page }) => {
  await openRoute(page, { page: "execution", id: running.conversation });
  await settled(page);
  await page.evaluate(() =>
    (window as HostWindow).__AIDEX_MOCK_HOST__?.endSubscriptions("connection closed"),
  );
  await expect(async () => {
    await stream(page, "Back again. ");
    await expect(page.getByRole("main").getByText(/Back again\./)).toBeVisible({ timeout: 250 });
  }).toPass({ timeout: 15_000 });
});

test("locking the vault outside the app clears what it had decrypted", async ({ page }) => {
  await openRoute(page, { page: "agent", id: running.conversation });
  const decrypted = page.getByRole("main").getByText(/Two tabs refreshing at the same time/);
  await expect(decrypted).toBeVisible();
  await page.evaluate(() => (window as HostWindow).__AIDEX_MOCK_HOST__?.lockVault());
  await expect(decrypted).toHaveCount(0);
});

test("the activity list names what a run does, not what it thinks or says", async ({ page }) => {
  await openRoute(page, { page: "home" });
  await settled(page);
  await page.evaluate((run) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    const scope = { session_id: "session_AGENT", task_id: run };
    const thought = { agent_id: run, text: "The user may be wrong here." };
    host?.emit({ type: "agent.thinking_delta", data: thought }, scope);
    host?.chat.stream(run, "Both tabs now share one refresh.");
    // Sent last: once it shows, the others have arrived.
    host?.emit({ type: "tool.started", data: { tool: "filesystem_read" } }, scope);
  }, running.run);

  const main = page.getByRole("main");
  await expect(main.getByText("tool started (tool: filesystem_read)")).toBeVisible();
  await expect(main.getByText(/The user may be wrong here|Both tabs now share/)).toHaveCount(0);
  await expect(main.getByText(/thinking delta|agent delta|run delta/)).toHaveCount(0);
});
