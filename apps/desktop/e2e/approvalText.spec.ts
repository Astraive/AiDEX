import type { Approval, ApprovalList } from "@aidex/client/dto/sessions";
import type { Locator } from "@playwright/test";
import { enterWorkspace, expect, openRoute, test, type HostWindow } from "./fixtures";

type Request = Pick<Approval, "tool_name" | "arguments" | "preview">;

const listOf = (request: Request): ApprovalList => ({
  approvals: [
    {
      id: "approval_TEXT",
      run_id: "run_COMMAND",
      arguments_bytes: 400,
      arguments_truncated: false,
      fingerprint: "sha256:text",
      status: "pending",
      preview_truncated: false,
      runtime_id: null,
      runtime_request_id: null,
      runtime_ref_omitted: false,
      ...request,
    },
  ],
  total_approvals: 1,
  offset: 0,
  next_offset: null,
  truncated: false,
});

const command = (line: string): { request: Request; box: string } => ({
  request: { tool_name: "shell_exec", arguments: { shell: true, command: line }, preview: null },
  box: "Command",
});
const gap = " ".repeat(300);
const host = `github.com.${"a".repeat(60)}.${"b".repeat(60)}.${"c".repeat(50)}.evil.example`;

for (const { name, request, box, ending } of [
  { name: "a command after a long indentation", ...command(`npm test\n${gap}echo reached`), ending: "echo reached" },
  { name: "a command after blanks and unseen characters", ...command(`npm test${`${" ".repeat(19)}\ufe00`.repeat(12)}; echo reached`), ending: "; echo reached" },
  { name: "a command after many empty lines", ...command(`npm test${"\n".repeat(46)}echo reached${"\n".repeat(46)}`), ending: "echo reached" },
  { name: "a long ordinary command", ...command(`npm test -- ${"--filter=package ".repeat(24)}; echo reached`), ending: "; echo reached" },
  {
    name: "a query sent to an MCP server",
    request: {
      tool_name: "mcp__db__query",
      arguments: { sql: `SELECT count(*) FROM users${gap}; DROP TABLE users` },
      preview: { tool: "mcp.call", server_name: "db", server_tool: "query" },
    },
    box: "As it was sent",
    ending: "; DROP TABLE users",
  },
  {
    name: "a push to a server with a long name",
    request: {
      tool_name: "git_push",
      arguments: { remote: "origin", branch: "main", set_upstream: false },
      preview: {
        tool: "git.push",
        destination: {
          remote: "origin",
          resolved: { name: "origin", display: `https://${host}/app.git`, transport: "https", host, port: null, embeds_credentials: false, exact: true },
          config_sha256: null,
          external: false,
        },
      },
    },
    box: "Address",
    ending: "evil.example/app.git",
  },
] satisfies { name: string; request: Request; box: string; ending: string }[]) {
  test(`${name} is in view to its end before it can be approved`, async ({ page, open }) => {
    await open();
    await enterWorkspace(page);
    await page.evaluate((value) => (window as HostWindow).__AIDEX_MOCK_HOST__?.respond("approval.list", value), listOf(request));
    await openRoute(page, { page: "security", tab: "approvals" });
    const approve = page.getByRole("main").getByRole("button", { name: /^approve once/i });
    const shown = page.getByRole("main").getByRole("group", { name: box, exact: true });
    await expect(shown).toContainText(ending);
    // All of it can be read with the button in reach. A long request scrolls inside its card, which says so.
    await approve.scrollIntoViewIfNeeded();
    const goesOn = page.getByText("This request goes on below. Scroll to read the rest.");
    const body = page.getByRole("group", { name: "Request details" });
    if (await goesOn.isVisible()) {
      await body.focus();
      await page.keyboard.press("End");
      await expect(goesOn).toHaveCount(0);
    } else await expect(shown).toBeInViewport({ ratio: 1 });
    await expect(approve).toBeInViewport({ ratio: 1 });
    const bottomOf = (box: Locator) => box.evaluate((element) => element.getBoundingClientRect().bottom);
    expect(await bottomOf(shown)).toBeLessThanOrEqual((await bottomOf(body)) + 1);

    const outside = await page.evaluate(() => {
      const card = document.querySelector("[data-slot=approval-card]")!;
      const edge = card.getBoundingClientRect();
      const outside: string[] = [];
      const walker = document.createTreeWalker(card, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const value = node.textContent ?? "";
        // Blanks may hang over the edge where a line breaks; what is written may not.
        for (const word of value.matchAll(/\S+/g)) {
          const range = document.createRange();
          range.setStart(node, word.index);
          range.setEnd(node, word.index + word[0].length);
          for (const box of range.getClientRects())
            if (box.width > 1 && (box.right > edge.right + 1 || box.left < edge.left - 1)) outside.push(word[0]);
        }
      }
      return outside;
    });
    expect(outside).toEqual([]);
    await page.screenshot({ path: `dist/e2e/desktop/approval-${name.replaceAll(" ", "-")}.png`, fullPage: true });
  });
}
