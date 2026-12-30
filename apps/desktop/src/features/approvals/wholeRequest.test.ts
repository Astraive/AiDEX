import { test } from "node:test";
import assert from "node:assert/strict";
import type { Approval, ContentChunk } from "@aidex/client/dto/sessions";
import { approval as listed, approvalContent, fileEdit, fileWrite, folderDelete } from "@aidex/client/testing";
import { describeApproval } from "../../lib/approvalDescriptions";
import { approvable, approvalDecision } from "./approvalDecision";
import { loadWholeRequest, MAX_REQUEST_BYTES, needsLoad, type ReadPage } from "./wholeRequest";

type Request = { tool_name: string; arguments: unknown; preview: unknown };

/** The request as `approval.list` sends it, and the pages of the whole one. */
function request({ tool_name, arguments: args, preview }: Request, pageBytes?: number) {
  const approval = listed("approval_1", "run_1", tool_name, args, preview);
  const calls: string[] = [];
  const read: ReadPage = async (method, { id, offset }) => {
    assert.equal(id, approval.id);
    calls.push(`${method} ${offset}`);
    return approvalContent(approval, method === "approval.preview" ? "preview" : "arguments", {
      offset,
      limit: pageBytes,
    });
  };
  return { approval, read, calls };
}

async function load(approval: Approval, read: ReadPage): Promise<Approval> {
  const loaded = await loadWholeRequest(approval, read);
  assert.ok(loaded.fits);
  return loaded.approval;
}

/** `read` with one page changed: the `number`th call of all, from 1. */
const changing = (read: ReadPage, number: number, change: (page: ContentChunk) => ContentChunk): ReadPage => {
  let calls = 0;
  return async (method, params) => {
    const page = await read(method, params);
    calls += 1;
    return calls === number ? change(page) : page;
  };
};

const write = fileWrite(20 * 1024);
const cases = [
  { name: "a 20 KB file write", request: write, action: "create en.ts", additions: write.lines, deletions: 0 },
  { name: "a 40/40-line edit", request: fileEdit(40), action: "edit orders.ts", additions: 40, deletions: 40 },
  { name: "a 40-file delete", request: folderDelete(40), action: "delete src/legacy", files: 40 },
];

for (const { name, request: asked, action, additions, deletions, files } of cases)
  test(`${name} can be approved once it is loaded, with its true counts`, async () => {
    const { approval, read } = request(asked);
    assert.equal(needsLoad(approval), true);
    assert.equal(approvable(approval), false);
    assert.throws(() => approvalDecision(approval, true, "command"));

    const whole = await load(approval, read);
    assert.deepEqual(whole.arguments, asked.arguments);
    assert.deepEqual(whole.preview, asked.preview);
    assert.equal(approvable(whole), true);
    assert.equal(needsLoad(whole), false);
    assert.deepEqual(approvalDecision(whole, true, "command"), {
      id: approval.id,
      fingerprint: approval.fingerprint,
      approved: true,
      command_id: "command",
    });

    const shown = describeApproval(whole);
    assert.ok(shown.action.includes(action), shown.action);
    if (files) {
      assert.equal(shown.sections[0].text.split("\n").length, files);
      assert.equal(shown.changes, `${files} files`);
    } else {
      const [diff, ...others] = shown.diffs;
      assert.deepEqual(others, []);
      assert.deepEqual({ additions: diff.additions, deletions: diff.deletions }, { additions, deletions });
      assert.equal(diff.cut, false);
    }
    // The summary shows all of it, so the raw request starts closed.
    assert.equal(shown.rawOpen, false);
  });

test("a delete of more files than the tool names is loaded, and warns that most are not listed", async () => {
  const { approval, read } = request(folderDelete(5000));
  const whole = await load(approval, read);
  assert.equal(approvable(whole), true);
  const shown = describeApproval(whole);
  assert.equal(shown.sections[0].title, "Files to delete (first 200 of 5000)");
  assert.equal(shown.sections[0].text.split("\n").length, 200);
  assert.deepEqual(shown.warnings, ["Only 200 of 5000 files are listed above. This request deletes all 5000."]);
  assert.equal(shown.rawOpen, false, "the raw request would only name the same files");
  // Up to 200 every file is named, so there is nothing to warn about.
  const all = request(folderDelete(200));
  assert.deepEqual(describeApproval(await load(all.approval, all.read)).warnings, []);
});

test("only what was cut is loaded, page after page, whatever the pages split", async () => {
  const text = { program: "echo", args: ["aé漢🦀\n".repeat(400)] };
  const { approval, read, calls } = request({ tool_name: "shell_exec", arguments: text, preview: null }, 1000);
  const whole = await load(approval, read);
  assert.deepEqual(whole.arguments, text);
  assert.ok(calls.length > 3);
  assert.ok(calls.every((call) => call.startsWith("approval.arguments ")));

  const short = request({ tool_name: "shell_exec", arguments: { program: "ls" }, preview: null });
  assert.equal(needsLoad(short.approval), false);
});

test("a request that was decided is not loaded", () => {
  const { approval } = request(write);
  for (const status of ["approved", "denied", "expired"] as const) assert.equal(needsLoad({ ...approval, status }), false);
});

test("a failed page fails the load, on any page", async () => {
  const { approval, read } = request(write, 8000);
  for (const failing of [1, 2, 5]) {
    let calls = 0;
    const failure = new Error("the drive is gone");
    await assert.rejects(
      loadWholeRequest(approval, async (method, params) => {
        if (++calls === failing) throw failure;
        return read(method, params);
      }),
      failure,
    );
  }
});

test("pages that do not belong together fail the load", async () => {
  const { approval, read } = request(write, 8000);
  const changes: Record<string, [RegExp, (page: ContentChunk) => ContentChunk]> = {
    "another total": [/changed/, (page) => ({ ...page, total_bytes: page.total_bytes + 1 })],
    "another digest": [/changed/, (page) => ({ ...page, digest: "00".repeat(32) })],
    "a gap": [/missing/, (page) => ({ ...page, content: page.content.slice(1) })],
    "another offset": [/missing/, (page) => ({ ...page, offset: page.offset + 1 })],
    "an early end": [/missing/, (page) => ({ ...page, next_offset: null })],
    "no progress": [/missing/, (page) => ({ ...page, content: "", next_offset: page.offset })],
    "no content": [/missing/, (page) => ({ ...page, exists: false })],
  };
  for (const [name, [message, change]] of Object.entries(changes))
    await assert.rejects(loadWholeRequest(approval, changing(read, 2, change)), message, name);

  // The list told how long the arguments are.
  const { approval: longer } = request(write);
  await assert.rejects(loadWholeRequest({ ...longer, arguments_bytes: longer.arguments_bytes + 1 }, read), /changed/);
  await assert.rejects(loadWholeRequest({ ...longer, arguments_bytes: longer.arguments_bytes - 1 }, read), /changed/);
});

test("text that does not parse fails the load without quoting it", async () => {
  const { approval, read } = request(write);
  const spoiled = changing(read, 1, (page) => ({ ...page, content: `x${page.content.slice(1)}` }));
  await assert.rejects(loadWholeRequest(approval, spoiled), (error: Error) => {
    assert.equal(error.message, "it cannot be read");
    assert.equal(error.cause, undefined);
    return true;
  });
});

test("a request over the size limit is not loaded", async () => {
  // Its arguments are too long: nothing is asked for.
  const long = request(fileWrite(MAX_REQUEST_BYTES));
  assert.deepEqual(await loadWholeRequest(long.approval, long.read), { fits: false });
  assert.deepEqual(long.calls, []);

  // Its preview is, which only the first page tells.
  const preview = { files: [{ path: "a.ts", unified: "+".repeat(MAX_REQUEST_BYTES) }] };
  const wide = request({ tool_name: "fs_patch", arguments: { path: "a.ts" }, preview });
  assert.deepEqual(await loadWholeRequest(wide.approval, wide.read), { fits: false });
  assert.deepEqual(wide.calls, ["approval.preview 0"]);
});

test("the size limit counts arguments and preview together", async () => {
  const sized = (bytes: number) => ({ text: "x".repeat(bytes - '{"text":""}'.length) });
  const half = MAX_REQUEST_BYTES / 2;
  const atLimit = request({ tool_name: "other", arguments: sized(half), preview: sized(half) });
  assert.equal((await loadWholeRequest(atLimit.approval, atLimit.read)).fits, true);
  const over = request({ tool_name: "other", arguments: sized(half), preview: sized(half + 1) });
  assert.equal((await loadWholeRequest(over.approval, over.read)).fits, false);
});

test("a load nobody waits for any more stops before its next page", async () => {
  const { approval, read, calls } = request(write, 8000);
  let wanted = true;
  const stopping: ReadPage = async (method, params) => {
    const page = await read(method, params);
    if (calls.length === 2) wanted = false;
    return page;
  };
  await assert.rejects(loadWholeRequest(approval, stopping, () => wanted));
  assert.equal(calls.length, 2);
});

test("a diff the tool itself cut is said to be cut, beside the complete arguments", async () => {
  const cut = fileWrite(300 * 1024);
  const [file] = (cut.preview as { files: { unified: string }[] }).files;
  file.unified = file.unified.slice(0, file.unified.lastIndexOf("\n", 128 * 1024) + 1);
  const files = [{ ...file, truncated: true }];
  const { approval, read } = request({ ...cut, preview: { files, files_omitted: 0 } });
  const whole = await load(approval, read);
  const shown = describeApproval(whole);
  assert.equal(shown.diffs[0].cut, true);
  assert.equal(shown.diffs[0].note, "This diff is cut short.");
  assert.equal(shown.rawOpen, true);
  assert.equal(shown.warnings.length, 1, "beside the buttons, too");
  assert.ok(shown.raw.includes(JSON.stringify((cut.arguments as { content: string }).content)));
  assert.equal(approvable(whole), true);
});
