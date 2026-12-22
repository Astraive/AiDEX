// What the run of `session_APPROVAL` waits on: a command, a small edit the daemon sends whole, and a
// new file too long to send, whose arguments and diff arrive trimmed.
import type { Approval, ToolCall } from "../../dto/sessions";
import { approval, call } from "./nativeView";

/** One file change, with its text on both sides (`null`: no such file) and the diff between them. */
export type FileChange = {
  path: string;
  before: string | null;
  after: string;
  unified: string;
  additions: number;
  deletions: number;
};

const serverBefore = `import { createApp } from "./app";

const app = createApp();

app.listen(3000);
`;
export const serverEdit: FileChange = {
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
export const limiterFile: FileChange = {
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
const preview = ({ path, before, unified, additions, deletions }: FileChange) => ({
  files: [
    {
      path,
      kind: before === null ? "created" : "modified",
      additions,
      deletions,
      unified,
      binary: false,
      truncated: false,
      before_sha256: before === null ? null : "11".repeat(32),
      after_sha256: "7be1".repeat(16),
    },
  ],
  files_omitted: 0,
});

const install = { program: "npm", args: ["install", "rate-limiter-flexible"] };
const edits = [
  {
    old: 'import { createApp } from "./app";\n',
    new: 'import { createApp } from "./app";\nimport { rateLimit } from "./middleware/rate-limit";\n',
  },
  { old: "createApp()", new: "createApp({ trustProxy: true })" },
  { old: "app.listen", new: 'app.use("/api", rateLimit);\napp.listen' },
];
const newFile = { path: limiterFile.path, content: limiterFile.after };

/** The calls the run made, one per approval. */
export const requestedCalls: ToolCall[] = [
  call("p1", "shell_exec", install),
  call("p2", "fs_patch", { path: serverEdit.path, edits }),
  call("p3", "fs_write", newFile),
];

/** The approvals, whose arguments are the validated input with its defaults filled in. */
export const pendingApprovals = (run_id: string): Approval[] => [
  approval(
    "approval_1",
    run_id,
    "shell_exec",
    { ...install, command: null, shell: false, cwd: null, timeout_ms: null, stdin: null },
    null,
  ),
  approval(
    "approval_2",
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
  approval(
    "approval_3",
    run_id,
    "fs_write",
    { ...newFile, create_only: false, expected_sha256: null },
    preview(limiterFile),
  ),
];
