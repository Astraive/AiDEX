import type { ApprovalList } from "@aidex/client/dto/sessions";
import { enterWorkspace, expect, openRoute, test, type HostWindow } from "./fixtures";

/** The requests as AiDEX Core sends them (`crates/harness/src/execution.rs`): the call names only a remote. */
const waiting = (display: string | null, exact: boolean): ApprovalList => ({
  approvals: [
    {
      id: "approval_PUSH",
      run_id: "run_COMMAND",
      tool_name: "git_push",
      arguments: { remote: "origin", branch: "main", set_upstream: false },
      arguments_bytes: 58,
      arguments_truncated: false,
      fingerprint: "sha256:push",
      status: "pending",
      preview: {
        tool: "git.push",
        destination: {
          remote: "origin",
          resolved: display && {
            name: "origin",
            display,
            transport: "https",
            host: "git.example.com",
            port: null,
            embeds_credentials: false,
            exact,
          },
          config_sha256: exact ? null : "0".repeat(64),
          external: false,
        },
      },
      preview_truncated: false,
      runtime_id: null,
      runtime_request_id: null,
      runtime_ref_omitted: false,
    },
  ],
  total_approvals: 1,
  offset: 0,
  next_offset: null,
  truncated: false,
});

const address = "https://git.example.com/team/app.git";

/** What git accepts as an address on git.example.com, although it reads like one on github.com. */
const lookalike = "git@github.com@git.example.com:team/app.git";

for (const { name, list, shown, warning } of [
  { name: "a known address", list: waiting(address, true), shown: address, warning: null },
  { name: "an address other settings can change", list: waiting(address, false), shown: address, warning: /a different address/ },
  { name: "an address made to look like another one", list: waiting(lookalike, true), shown: lookalike, warning: /It leads to git\.example\.com/ },
  { name: "no address", list: waiting(null, false), shown: null, warning: /cannot tell where this push goes/ },
]) {
  test(`a push with ${name} shows what is known before it can be approved`, async ({ page, open }) => {
    await open();
    await enterWorkspace(page);
    await page.evaluate((value) => (window as HostWindow).__AIDEX_MOCK_HOST__?.respond("approval.list", value), list);
    await openRoute(page, { page: "security", tab: "approvals" });

    const main = page.getByRole("main");
    const question = `Allow AiDEX to push main to origin${shown ? " (git.example.com)" : ""}?`;
    await expect(main.getByRole("heading", { name: question, exact: true })).toBeVisible();
    await expect(main.getByRole("figure", { name: "Address" })).toHaveCount(shown ? 1 : 0);
    if (shown) await expect(main.getByRole("figure", { name: "Address" })).toContainText(shown);
    await expect(main.getByText(/this push goes|a different address|mistaken/)).toHaveCount(warning ? 1 : 0);
    if (warning) await expect(main.getByText(warning)).toBeVisible();
    await expect(main.getByRole("button", { name: /^approve once/i })).toBeVisible();
    await page.screenshot({ path: `dist/e2e/desktop/push-${name.replaceAll(" ", "-")}.png` });
  });
}
