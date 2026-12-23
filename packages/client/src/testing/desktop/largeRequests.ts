// Requests the daemon has to cut in `approval.list`, as the file tools make them.
import type { ApprovalRequest } from "./chat";

type File = {
  path: string;
  kind: "created" | "modified" | "deleted";
  additions: number;
  deletions: number;
  unified: string | null;
};
const preview = (files: File[], files_omitted = 0) => ({
  files: files.map((file) => ({
    ...file,
    binary: false,
    truncated: false,
    before_sha256: null,
    after_sha256: null,
  })),
  files_omitted,
});

const signed = (sign: string, lines: string[]) => lines.map((line) => `${sign}${line}\n`).join("");

/** A new file of at least `bytes` bytes. */
export function fileWrite(bytes: number, path = "src/messages/en.ts"): ApprovalRequest & { lines: number } {
  const lines = ["/** Every text the app shows, by its key. */", "export const messages = {"];
  let size = 0;
  for (let index = 1; size < bytes; index += 1) {
    const line = `  "orders.status.${index}": "Order ${index} is on its way to the customer",`;
    lines.push(line);
    size += line.length + 1;
  }
  lines.push("};");
  return {
    tool_name: "fs_write",
    arguments: {
      path,
      content: signed("", lines),
      create_only: false,
      expected_sha256: null,
    },
    preview: preview([
      {
        path,
        kind: "created",
        additions: lines.length,
        deletions: 0,
        unified: `--- /dev/null\n+++ b/${path}\n@@ -0,0 +1,${lines.length} @@\n${signed("+", lines)}`,
      },
    ]),
    lines: lines.length,
  };
}

/** One edit that replaces `count` lines of a file with as many others. */
export function fileEdit(count: number, path = "src/routes/orders.ts"): ApprovalRequest {
  const each = (text: (index: number) => string) =>
    Array.from({ length: count }, (_, index) => text(index + 1));
  const before = each((index) => `app.get("/api/orders/${index}", (req, res) => res.json(orders[${index}]));`);
  const after = each((index) => `router.get("/orders/${index}", requireUser, listOrders(${index}));`);
  return {
    tool_name: "fs_patch",
    arguments: {
      path,
      edits: [{ old: signed("", before), new: signed("", after), expected_occurrences: null }],
      unified_diff: null,
      expected_sha256: null,
    },
    preview: preview([
      {
        path,
        kind: "modified",
        additions: count,
        deletions: count,
        unified: `--- a/${path}\n+++ b/${path}\n@@ -1,${count} +1,${count} @@\n${signed("-", before)}${signed("+", after)}`,
      },
    ]),
  };
}

/** The most files of a deleted folder that `fs_delete` names (`MAX_PREVIEW_FILES` in `crates/tools`). */
const MAX_LISTED_FILES = 200;

/** The deletion of a folder with `count` files, listed without their contents; past 200 they are only counted. */
export function folderDelete(count: number, path = "src/legacy"): ApprovalRequest {
  return {
    tool_name: "fs_delete",
    arguments: { path, recursive: true, expected_sha256: null },
    preview: preview(
      Array.from({ length: Math.min(count, MAX_LISTED_FILES) }, (_, index) => ({
        path: `${path}/report-${String(index + 1).padStart(2, "0")}.ts`,
        kind: "deleted",
        additions: 0,
        deletions: 0,
        unified: null,
      })),
      Math.max(0, count - MAX_LISTED_FILES),
    ),
  };
}
