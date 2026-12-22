import { enterWorkspace, expect, openRoute, test, type HostWindow } from "./fixtures";

/** The conversation whose run waits on approvals, one of them trimmed by the daemon. */
const waiting = "session_APPROVAL";

test("a request that arrived trimmed can only be denied, and the run goes on once all are answered", async ({
  page,
  open,
}) => {
  await open();
  await enterWorkspace(page);
  await openRoute(page, { page: "agent", id: waiting });
  const decisions = (name: RegExp, disabled?: boolean) =>
    page.getByRole("main").getByRole("button", { name, disabled });

  await expect(decisions(/^approve/i)).toHaveCount(3);
  await expect(decisions(/^deny/i, false)).toHaveCount(3);
  // The oldest request comes first; the trimmed one is the newest.
  await expect(decisions(/^approve/i).last()).toBeDisabled();
  await expect(decisions(/^approve/i, true)).toHaveCount(1);

  await decisions(/^deny/i).last().click();
  await expect(decisions(/^approve/i, false)).toHaveCount(2);
  await decisions(/^approve/i).first().click();
  await expect(decisions(/^approve/i)).toHaveCount(1);
  await decisions(/^approve/i).click();
  await expect(decisions(/^(approve|deny)/i)).toHaveCount(0);

  const { answers, status } = await page.evaluate(async (id) => {
    const host = (window as HostWindow).__AIDEX_MOCK_HOST__;
    const answers = host?.calls.filter((method) => method === "approval.respond").length;
    const session = await host?.invoke("rpc_call", { method: "conversation.get", params: { id } });
    return { answers, status: (session as { runs: { status: string }[] }).runs[0].status };
  }, waiting);
  expect({ answers, status }).toEqual({ answers: 3, status: "running" });
});
