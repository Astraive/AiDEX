// What the waiting runs of the live drive ask for: a small edit the daemon sends whole, a new file
// too long to send, whose arguments and diff arrive trimmed, and a command.
import {
  AFTER,
  approval,
  BEFORE,
  call,
  changeKind,
  editOutput,
  type FileChange,
} from "./nativeView";
import type { PendingCall } from "./state";

/** A file change with the diff an approval shows. */
export type ReviewedChange = FileChange & { unified: string };

const serverBefore = `import { createApp } from "./app";

const app = createApp();

app.listen(3000);
`;
export const serverEdit: ReviewedChange = {
  path: "src/server.ts",
  before: serverBefore,
  after: `import { createApp } from "./app";
import { rateLimit } from "./middleware/rate-limit";

const app = createApp({ trustProxy: true });

app.use("/api", rateLimit);
app.listen(3000);
`,
  unified: `--- a/src/server.ts
+++ b/src/server.ts
@@ -1,5 +1,7 @@
 import { createApp } from "./app";
+import { rateLimit } from "./middleware/rate-limit";
 
-const app = createApp();
+const app = createApp({ trustProxy: true });
 
+app.use("/api", rateLimit);
 app.listen(3000);
`,
  additions: 3,
  deletions: 1,
};

const limiter = `import { RateLimiterMemory } from "rate-limiter-flexible";

/** Requests one address may send to the public API each minute. */
const LIMIT = 120;

const limiter = new RateLimiterMemory({ points: LIMIT, duration: 60 });

export async function rateLimit(req: Request, next: Handler): Promise<Response> {
  const address = req.headers.get("x-forwarded-for") ?? "unknown";
  try {
    const { remainingPoints } = await limiter.consume(address);
    const response = await next(req);
    response.headers.set("RateLimit-Remaining", String(remainingPoints));
    return response;
  } catch {
    return new Response("Too many requests", {
      status: 429,
      headers: { "Retry-After": "60" },
    });
  }
}
`;
const limiterLines = limiter.trimEnd().split("\n");
export const limiterFile: ReviewedChange = {
  path: "src/middleware/rate-limit.ts",
  before: null,
  after: limiter,
  unified: [
    "--- /dev/null",
    "+++ b/src/middleware/rate-limit.ts",
    `@@ -0,0 +1,${limiterLines.length} @@`,
    ...limiterLines.map((line) => `+${line}`),
    "",
  ].join("\n"),
  additions: limiterLines.length,
  deletions: 0,
};

/** The `DiffPreview` of crates/tools/src/diff.rs. */
const preview = (change: ReviewedChange) => ({
  files: [
    {
      path: change.path,
      kind: changeKind(change),
      additions: change.additions,
      deletions: change.deletions,
      unified: change.unified,
      binary: false,
      truncated: false,
      before_sha256: change.before === null ? null : BEFORE,
      after_sha256: AFTER,
    },
  ],
  files_omitted: 0,
});

const edits = [
  {
    old: 'import { createApp } from "./app";\n',
    new: 'import { createApp } from "./app";\nimport { rateLimit } from "./middleware/rate-limit";\n',
  },
  { old: "createApp()", new: "createApp({ trustProxy: true })" },
  { old: "app.listen", new: 'app.use("/api", rateLimit);\napp.listen' },
];
const newFile = { path: limiterFile.path, content: limiterFile.after };
const command = { program: "bun", args: ["test"] };

// Approval ids are numbered in the order the approvals are made, and their arguments are the
// validated input with its defaults filled in.

/** Two file changes of one answer: the run asks for the second once the first is decided. */
export const fileCalls = (run_id: string): [PendingCall, PendingCall] => [
  {
    call: call("p1", "fs_patch", { path: serverEdit.path, edits }),
    approval: approval(
      "approval_1",
      run_id,
      "fs_patch",
      {
        path: serverEdit.path,
        edits: edits.map((edit) => ({ ...edit, expected_occurrences: null })),
        unified_diff: null,
        expected_sha256: null,
      },
      preview(serverEdit),
    ),
    outcome: { result: editOutput("fs_patch", serverEdit) },
  },
  {
    call: call("p2", "fs_write", newFile),
    approval: approval(
      "approval_3",
      run_id,
      "fs_write",
      { ...newFile, create_only: false, expected_sha256: null },
      preview(limiterFile),
    ),
    outcome: { result: editOutput("fs_write", limiterFile) },
  },
];

/** A command. The mock computer runs Windows, where one needs full access: approved, it fails. */
export const commandCall = (run_id: string): PendingCall => ({
  call: call("t1", "shell_exec", command),
  approval: approval(
    "approval_2",
    run_id,
    "shell_exec",
    { ...command, command: null, shell: false, cwd: null, timeout_ms: null, stdin: null },
    null,
  ),
  outcome: {
    error:
      "sandbox: sandbox level 2 (restricted) cannot be enforced on this host; missing: filesystem_read_confinement, filesystem_write_confinement, network_deny",
  },
});
