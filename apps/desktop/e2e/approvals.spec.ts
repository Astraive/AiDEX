import type { Page } from "@playwright/test";
import { enterWorkspace, expect, openRoute, test, type HostWindow } from "./fixtures";

/** The run that has two approvals to ask for, the second trimmed by the daemon. */
const waiting = { conversation: "session_APPROVAL", run: "run_APPROVAL" };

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

test.beforeEach(async ({ page, open }) => {
  await open();
  await enterWorkspace(page);
});

test("a run asks for one approval after the other, and a trimmed one can only be denied", async ({
  page,
}) => {
  await openRoute(page, { page: "agent", id: waiting.conversation });
  const { approve, deny } = requests(page);

  await expect(deny).toBeEnabled();
  await approve.click();
  await expect(approve).toHaveCount(0);

  await proceed(page);
  await expect(deny).toBeEnabled();
  await expect(approve).toBeDisabled();
  await deny.click();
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
  await deny.first().click();
  await expect(approve).toHaveCount(1);
  await expect(approve).toBeEnabled();
});
