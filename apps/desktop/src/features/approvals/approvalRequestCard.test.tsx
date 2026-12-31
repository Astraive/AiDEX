import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import type { Approval } from "@aidex/client/dto/sessions";
import { folderDelete } from "@aidex/client/testing";
import { formatDateTime } from "@aidex/ui/components";
import { ApprovalRequestCard } from "./ApprovalRequestCard";

const approval: Approval = {
  id: "approval_1",
  run_id: "run_1",
  tool_name: "fs_write",
  arguments: { path: "src/auth.ts", content: "new\n" },
  arguments_bytes: 40,
  arguments_truncated: false,
  fingerprint: "sha256:1",
  status: "pending",
  preview: {
    files: [
      {
        path: "src/auth.ts",
        kind: "modified",
        additions: 1,
        deletions: 1,
        unified: "--- a/src/auth.ts\n+++ b/src/auth.ts\n@@ -1 +1 @@\n-old\n+new\n",
        binary: false,
        truncated: false,
      },
    ],
    files_omitted: 0,
  },
  preview_truncated: false,
  runtime_id: null,
  runtime_request_id: null,
  runtime_ref_omitted: false,
};

const render = (value: Approval) => renderToStaticMarkup(<ApprovalRequestCard approval={value} onDecide={() => {}} />);

test("the card asks a plain question, shows the file diff, and keeps the raw request closed", () => {
  const html = render(approval);
  assert.ok(html.includes("Allow AiDEX to change auth.ts?"));
  assert.ok(html.includes('aria-label="Changes to src/auth.ts"'), "the diff component renders the file");
  assert.ok(html.includes("1 addition, 1 deletion"), "the patch parses to the daemon's counts");
  assert.ok(html.includes('aria-expanded="false"'));
  assert.ok(html.includes('aria-label="Approve once: change auth.ts"'));
  assert.ok(!html.includes("Approval: fs_write"));
});

test("without a diff the raw request starts open", () => {
  const html = render({ ...approval, preview: null });
  assert.ok(html.includes('aria-expanded="true"'));
});

test("a pending request says when it expires, if it does", () => {
  const expires_at = "2026-05-04T10:20:00.000Z";
  const html = render({ ...approval, expires_at }).replaceAll("<!-- -->", "");
  assert.ok(html.includes(`Expires ${formatDateTime(new Date(expires_at))} if you do not answer.`));
  assert.ok(!render({ ...approval, status: "denied", expires_at }).includes("if you do not answer"));
  assert.ok(!render(approval).includes("if you do not answer"));
});

const button = (html: string, label: string): string =>
  (html.match(/<button[^>]*>/g) ?? []).find((tag) => tag.includes(`aria-label="${label}`)) ?? "";

/** The attribute that disables a button; its class names say "disabled:" whether it is or not. */
const DISABLED = / (aria-)?disabled="/;

test("a request that arrived cut can only be denied while the rest of it loads, and says why", () => {
  for (const cut of [{ arguments_truncated: true }, { preview_truncated: true }]) {
    const html = render({ ...approval, ...cut });
    assert.doesNotMatch(button(html, "Deny: "), DISABLED);
    const approve = button(html, "Approve once: change auth.ts");
    assert.match(approve, / disabled=""/);
    const reason = /aria-describedby="([^"]+)"/.exec(approve)?.[1];
    assert.ok(html.includes(`id="${reason}" role="status"`), "the button names its reason");
    assert.ok(html.includes("Loading the whole request…"));
    // The cut request is not shown as if it were the one to decide on.
    assert.ok(!html.includes("+new"));
  }
});

test("a whole request without a diff can be approved at once and gives no reason not to", () => {
  const html = render({ ...approval, tool_name: "shell_exec", arguments: { program: "ls" }, preview: null });
  const approve = button(html, "Approve once: run a command");
  assert.ok(approve);
  assert.doesNotMatch(approve, DISABLED);
  assert.ok(!approve.includes("aria-describedby"));
});

test("a delete that names only some of its files warns below the request, and Approve once says so", () => {
  const { tool_name, arguments: args, preview } = folderDelete(5000);
  const html = render({ ...approval, tool_name, arguments: args, preview });
  const warning = "Only 200 of 5000 files are listed above. This request deletes all 5000.";
  const [list, raw, warned, deny] = ["Files to delete (first 200 of 5000)", "Raw request", warning, 'aria-label="Deny: '].map(
    (text) => html.indexOf(text),
  );
  assert.ok(list > 0 && list < raw && raw < warned && warned < deny, "nothing long is between the warning and the buttons");
  const approve = button(html, "Approve once: delete src/legacy and everything in it");
  assert.doesNotMatch(approve, DISABLED);
  const id = /aria-describedby="([^"]+)"/.exec(approve)?.[1];
  assert.ok(id && html.indexOf(`id="${id}"`) > raw && html.indexOf(`id="${id}"`) < warned);
});

test("a diff that is not drawn yet, as when prerendered, holds back Approve once and only that", () => {
  const html = render(approval);
  assert.ok(html.includes("Loading diff…"));
  assert.match(button(html, "Approve once: change auth.ts"), / disabled=""/);
  assert.ok(html.includes("Loading the whole request…"));
  assert.doesNotMatch(button(html, "Deny: "), DISABLED);
});

test("a decided request that arrived cut says so, and shows a cut patch as plain text without line counts", () => {
  const html = render({
    ...approval,
    status: "denied",
    preview_truncated: true,
    preview: {
      files: [{ path: "src/auth.ts", kind: "modified", additions: 40, deletions: 40, unified: "@@ -1 +1 @@\n-old\n+con" }],
      files_omitted: 0,
    },
  });
  assert.ok(html.includes("Only part of this request is shown."));
  assert.ok(html.includes("This diff is cut short."));
  assert.ok(html.includes("+con"));
  assert.ok(!html.includes('aria-label="Changes to src/auth.ts"'));
  assert.ok(!html.includes("1 addition"));
  assert.ok(html.includes('aria-expanded="true"'));
  assert.ok(!html.includes("Approve once"));
});
