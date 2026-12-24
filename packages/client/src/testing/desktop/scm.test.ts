import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { open } from "./openHost";
import { applyHunks, diffTexts } from "./scmText";

const AUTH = "src/middleware/auth.ts";
const unstaged = { kind: "unstaged" } as const;
const staged = { kind: "staged" } as const;

describe("the repository of the mock desktop host", () => {
  it("stages a hunk, commits it and pushes the commit", async () => {
    const { call, refusal } = open();
    const before = await call("scm.status");
    assert.deepEqual([before.staged, before.unstaged], [1, 1]);
    const file = await call("scm.diff_file", { target: unstaged, path: AUTH });
    assert.ok(file.hunks.length > 0);
    const hunks = { path: AUTH, digest: file.digest, indices: file.hunks.map(({ index }) => index) };
    const { state } = await call("scm.stage", { expected: before.state, hunks });
    assert.deepEqual((await call("scm.diff", { target: unstaged })).files, []);
    assert.equal((await call("scm.diff_file", { target: staged, path: AUTH })).text, file.text);

    // What was shown before the change is no longer the state to act on.
    const old = { expected: before.state, message: "x" };
    assert.deepEqual((await refusal("scm.commit", old)).data, { reason: "stale" });
    const commit = await call("scm.commit", { expected: state, message: "fix: share it\n\nBody" });
    assert.equal((await call("scm.status")).total, 0);

    const preview = await call("scm.push_preview");
    assert.deepEqual(
      preview.commits.map(({ subject }) => subject),
      ["fix: share it", "fix(auth): keep the session when a refresh fails"],
    );
    const { branch, remote, remote_branch, digest } = preview;
    const push = { branch, remote, remote_branch, digest };
    assert.equal((await call("scm.push", push)).oid, commit.oid);
    assert.equal((await call("scm.status")).ahead, 0);
    assert.deepEqual((await refusal("scm.push", push)).data, { reason: "stale" });
  });

  it("takes changed files along to a new branch and refuses to switch with them", async () => {
    const { call, refusal } = open();
    const { state, total } = await call("scm.status");
    const created = await call("scm.create_branch", { expected: state, name: "topic" });
    assert.equal(created.state.branch, "topic");
    assert.equal((await call("scm.status")).total, total);
    const leave = { expected: created.state, branch: "main" };
    assert.deepEqual((await refusal("scm.switch", leave)).data, { reason: "uncommitted_changes" });
    const { state: all } = await call("scm.stage", { expected: created.state, all: true });
    const { state: done } = await call("scm.commit", { expected: all, message: "work" });
    const { previous } = await call("scm.switch", { expected: done, branch: "main" });
    assert.equal(previous, "topic");
    assert.equal((await call("scm.branches")).current, "main");
  });

  it("shows a branch, a commit and a turn", async () => {
    const { call, refusal } = open();
    const { files } = await call("scm.diff", { target: { kind: "branch" } });
    assert.deepEqual(files.map(({ path }) => path), ["src/lib/session.ts"]);
    const commit = await call("scm.diff", { target: { kind: "commit", rev: "41be09d2" } });
    assert.deepEqual(commit.files.map(({ kind }) => kind), ["added"]);
    const turn = { kind: "turn", session_id: "session_AGENT", run_id: "run_AGENT" } as const;
    const changed = await call("scm.diff", { target: turn });
    assert.deepEqual(changed.files.map(({ path }) => path), [AUTH]);
    assert.deepEqual((await call("scm.diff_file", { target: turn, path: AUTH })).hunks, []);
    const unknown = { target: { ...turn, run_id: "run_NONE" } };
    assert.deepEqual((await refusal("scm.diff", unknown)).data, { reason: "turn_not_found" });
  });

  it("writes hunks that can be applied one by one", () => {
    const lines = (count: number) => Array.from({ length: count }, (_, index) => `${index + 1}\n`);
    const old = lines(20).join("");
    const next = old.replace("2\n3\n", "2\nx\n3\n").replace("\n18\n", "\n");
    const { text, hunks, additions, deletions } = diffTexts("a", old, next);
    assert.deepEqual([additions, deletions, hunks.length], [1, 1, 2]);
    assert.ok(text.includes("@@ -1,5 +1,6 @@\n 1\n 2\n+x\n 3\n"), text);
    assert.ok(text.endsWith("@@ -15,6 +16,5 @@\n 15\n 16\n 17\n-18\n 19\n 20\n"), text);
    assert.equal(applyHunks(old, next, () => true), next);
    assert.equal(applyHunks(old, next, () => false), old);
    assert.equal(applyHunks(old, next, (hunk) => hunk === 0), old.replace("2\n3\n", "2\nx\n3\n"));
    assert.ok(diffTexts("a", null, "1\n").text.endsWith("--- /dev/null\n+++ b/a\n@@ -0,0 +1,1 @@\n+1\n"));
  });
});
