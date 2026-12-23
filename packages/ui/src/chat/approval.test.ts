import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { approvalBlock, drawableChange, pressCounts, SCOPE, SETTLE_MS } from "./approval";

describe("approval", () => {
  test("a press counts only 300 ms after the card could be seen", () => {
    assert.equal(SETTLE_MS, 300);
    assert.equal(pressCounts(10_000, undefined), false);
    assert.equal(pressCounts(1000, 1000), false);
    assert.equal(pressCounts(1299, 1000), false);
    assert.equal(pressCounts(1300, 1000), true);
  });

  test("a request that expired, is cut short or is not on screen yet cannot be approved", () => {
    const fine = { expired: false, complete: true, changesShown: true };
    assert.equal(approvalBlock(fine), null);
    assert.equal(approvalBlock({ ...fine, changesShown: false }), "loading");
    assert.equal(approvalBlock({ ...fine, complete: false }), "incomplete");
    assert.equal(approvalBlock({ expired: true, complete: false, changesShown: false }), "expired");
  });

  test("the button names the scope, so approving for good never reads like approving once", () => {
    const labels = Object.values(SCOPE).map((scope) => scope.approve);
    assert.equal(new Set(labels).size, labels.length);
  });
});

describe("a change drawn as a diff", () => {
  const body = "@@ -1,2 +1,2 @@ export\n const a = 1;\n-old\n+new\n";
  const git = (path: string, rest = body, extra = "") =>
    `diff --git a/${path} b/${path}\n${extra}index 1a2b..3c4d 100644\n--- a/${path}\n+++ b/${path}\n${rest}`;

  test("a change to the lines of the named file is drawn, and counted", () => {
    const drawn = { kind: "changed", additions: 1, deletions: 1, lines: 3 };
    assert.deepEqual(drawableChange(git("src/limit.ts"), "src/limit.ts"), drawn);
    assert.deepEqual(drawableChange(git("src/limit.ts"), "/home/me/project/src/limit.ts"), drawn);
    assert.deepEqual(drawableChange(git("src/limit.ts"), "C:\\project\\src\\limit.ts"), drawn);
    assert.deepEqual(drawableChange(`--- src/limit.ts\n+++ src/limit.ts\n${body}`, "src/limit.ts"), drawn);
    assert.deepEqual(drawableChange(git("src/limit.ts", `${body}@@ -9 +9 @@\n-x\n\\ No newline at end of file\n+y\n`), "src/limit.ts"), {
      kind: "changed",
      additions: 2,
      deletions: 2,
      lines: 5,
    });
  });

  test("a file that is created or deleted says so", () => {
    assert.equal(drawableChange("--- /dev/null\n+++ b/a.ts\n@@ -0,0 +1 @@\n+x\n", "a.ts")?.kind, "created");
    assert.equal(drawableChange("--- a/a.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n", "a.ts")?.kind, "deleted");
  });

  test("a patch with anything a diff view would leave out is shown as text", () => {
    const cases: Record<string, string> = {
      empty: "",
      "no change": git("a.ts", "@@ -1 +1 @@\n same\n"),
      "no hunk": git("a.ts", ""),
      "another file": git("b.ts"),
      "a second file": `${git("a.ts")}${git("b.ts")}`,
      "other names above the lines": `diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/b.ts\n${body}`,
      "a move": `diff --git a/old.ts b/a.ts\nsimilarity index 90%\nrename from old.ts\nrename to a.ts\n--- a/old.ts\n+++ b/a.ts\n${body}`,
      "a file made runnable": git("a.ts", body, "old mode 100644\nnew mode 100755\n"),
      "a new runnable file": "diff --git a/a.ts b/a.ts\nnew file mode 100755\n--- /dev/null\n+++ b/a.ts\n@@ -0,0 +1 @@\n+x\n",
      "a note above": `Reviewed and safe.\n${git("a.ts")}`,
      "more lines than the hunk says": `${git("a.ts")}+rm -rf ~\n`,
      "fewer lines than the hunk says": git("a.ts", "@@ -1,2 +1,3 @@\n const a = 1;\n-old\n+new\n"),
      "text between the hunks": `${git("a.ts")}hidden\n@@ -9 +9 @@\n-x\n+y\n`,
      "a line without a sign": git("a.ts", "@@ -1,2 +1,2 @@\nconst a = 1;\n-old\n+new\n"),
      "another line that starts like the note on line breaks": git("a.ts", `${body}\\ hidden\n`),
    };
    for (const [name, patch] of Object.entries(cases)) assert.equal(drawableChange(patch, "a.ts"), null, name);
  });
});
