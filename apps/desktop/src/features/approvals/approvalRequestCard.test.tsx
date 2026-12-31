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

test("the card says what is asked, shows the file, and keeps the raw request closed", () => {
  const html = render(approval);
  assert.ok(html.includes("Change auth.ts"));
  assert.ok(html.includes("AiDEX asks for this. It changes a file of the project."));
  assert.ok(html.includes('aria-label="Changes to src/auth.ts"'));
  assert.ok(html.includes('aria-label="1 added"') && html.includes('aria-label="1 removed"'), "the patch parses to the daemon's counts");
  assert.ok(html.includes('aria-expanded="false"'));
  assert.ok(html.includes('aria-label="Approve once: Change auth.ts"'));
  assert.ok(!html.includes("fs_write"));
});

test("without a diff the raw request starts open", () => {
  const html = render({ ...approval, preview: null });
  assert.ok(html.includes('aria-expanded="true"'));
});

test("a pending request says when it expires, if it does", () => {
  const inMinutes = (minutes: number) => new Date(Date.now() + minutes * 60_000).toISOString();
  const words = (value: Partial<Approval>) => render({ ...approval, ...value }).replaceAll("<!-- -->", "");
  const tomorrow = inMinutes(24 * 60);
  assert.ok(words({ expires_at: tomorrow }).includes(`Expires ${formatDateTime(new Date(tomorrow))}`));
  // The one that is close counts down.
  assert.match(words({ expires_at: inMinutes(10) }), /Expires in (10:00|9:5\d)/);
  assert.doesNotMatch(words({ status: "denied", expires_at: tomorrow }), /Expire/);
  assert.doesNotMatch(words({}), /Expire/);
});

const button = (html: string, label: string): string =>
  (html.match(/<button[^>]*>/g) ?? []).find((tag) => tag.includes(`aria-label="${label}`)) ?? "";

/** The attribute that disables a button; its class names say "disabled:" whether it is or not. */
const DISABLED = / (aria-)?disabled="/;

test("a request that arrived cut can only be denied while the rest of it loads, and says why", () => {
  for (const cut of [{ arguments_truncated: true }, { preview_truncated: true }]) {
    const html = render({ ...approval, ...cut });
    assert.doesNotMatch(button(html, "Deny: "), DISABLED);
    const approve = button(html, "Approve once: Change auth.ts");
    assert.match(approve, DISABLED);
    const reason = /aria-describedby="([^"]+)"/.exec(approve)?.[1];
    assert.ok(html.includes(`id="${reason}" role="status"`), "the button names its reason");
    assert.ok(html.includes("Loading the whole request…"));
    // The cut request is not shown as if it were the one to decide on.
    assert.ok(!html.includes("src/auth.ts") && !html.includes("Raw request"));
  }
});

test("a whole request without a diff can be approved at once and gives no reason not to", () => {
  const html = render({ ...approval, tool_name: "shell_exec", arguments: { program: "ls" }, preview: null });
  const approve = button(html, "Approve once: Run a command");
  assert.ok(approve);
  assert.doesNotMatch(approve, DISABLED);
  assert.ok(!approve.includes("aria-describedby"));
});

/** Everything of `texts` is there, in this order. */
const assertOrder = (html: string, texts: string[]) => {
  const places = texts.map((text) => html.indexOf(text));
  assert.ok(places.every((place) => place >= 0), `all of it is shown: ${places}`);
  assert.deepEqual(places, [...places].sort((a, b) => a - b), "nothing long is between the warning and the buttons");
};

test("a delete that names only some of its files warns beside the buttons, and Approve once says so", () => {
  const { tool_name, arguments: args, preview } = folderDelete(5000);
  const html = render({ ...approval, tool_name, arguments: args, preview });
  const warning = "Only 200 of 5000 files are listed above. This request deletes all 5000.";
  assertOrder(html, ["Files to delete (first 200 of 5000)", "Raw request", warning, 'aria-label="Deny: ']);
  const approve = button(html, "Approve once: Delete src/legacy and everything in it");
  assert.doesNotMatch(approve, DISABLED);
  const id = /aria-describedby="([^"]+)"/.exec(approve)?.[1];
  assertOrder(html, ["Raw request", `id="${id}"`, warning]);
});

test("a diff the file tool cut warns beside the buttons how much changes in all", () => {
  const file = { path: "locales/en.ts", kind: "modified", additions: 5200, deletions: 12, unified: "@@ -1 +1 @@\n-old\n+new\n", truncated: true };
  const html = render({ ...approval, preview: { files: [file], files_omitted: 0 } });
  const warning = "The diff of en.ts is cut short: it changes +5200 −12 lines in all.";
  assertOrder(html, ["+new", "Raw request", warning, 'aria-label="Deny: ']);
  assert.ok(html.includes('aria-expanded="true"'));
});

test("a diff that is not drawn yet, as when prerendered, holds back Approve once and only that", () => {
  const html = render(approval);
  assert.ok(html.includes("Loading the change"));
  assert.match(button(html, "Approve once: Change auth.ts"), DISABLED);
  assert.doesNotMatch(button(html, "Deny: "), DISABLED);
});

test("a decided request that arrived cut says so, and has no buttons", () => {
  const html = render({
    ...approval,
    status: "denied",
    preview_truncated: true,
    preview: {
      files: [{ path: "src/auth.ts", kind: "modified", additions: 40, deletions: 40, unified: "@@ -1 +1 @@\n-old\n+con" }],
      files_omitted: 0,
    },
  });
  assert.ok(html.includes("Denied"));
  assert.ok(!html.includes("Approve once") && !html.includes("Loading"));
});

test("a request nobody can answer any more says why in place of its buttons", () => {
  const reason = "The run ended, so this request is not valid any more.";
  const html = renderToStaticMarkup(<ApprovalRequestCard approval={approval} unavailable={reason} onDecide={() => {}} />);
  assert.ok(html.includes(reason));
  assert.equal(button(html, "Approve once: "), "");
  assert.equal(button(html, "Deny: "), "");
});

test("requests of several runs never share a button name", () => {
  const [first, second] = ["run_1", "run_2"].map((run_id) =>
    renderToStaticMarkup(<ApprovalRequestCard approval={{ ...approval, run_id }} showRun onDecide={() => {}} />),
  );
  assert.ok(button(first, "Deny: Change auth.ts (run_1)"));
  assert.ok(button(second, "Approve once: Change auth.ts (run_2)"));
  assert.ok(!render(approval).includes("run_1"), "a thread does not name its run");
});
