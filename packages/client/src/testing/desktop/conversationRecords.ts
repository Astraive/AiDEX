// The conversations of the `live` drive, one per state a conversation can be in.
import type { ArtifactMeta } from "../../dto/artifacts";
import type { Checkpoint, Message, Run, SessionConfig, SessionDetail } from "../../dto/sessions";
import { commandCall, fileCalls } from "./approvalRecords";
import {
  AFTER,
  BEFORE,
  bytesOf,
  call,
  conversation,
  editOutput,
  message,
  run,
  toolOutput as output,
  type Contents,
  type FileChange,
} from "./nativeView";
import { msAgo, NOW, type DesktopState, type PendingCall } from "./state";

const runOf = (session_id: string): string => `run_${session_id.slice("session_".length)}`;

/** One conversation of the drive, with a single root run in `status`. */
function record(
  id: string,
  title: string,
  mode: SessionConfig["mode"],
  minutesAgo: number,
  status: Run["status"],
  workspace_id: string | null,
  {
    run: extra,
    permission_mode = "supervised",
    ...contents
  }: Contents & { run?: Partial<Run>; permission_mode?: SessionConfig["permission_mode"] } = {},
): SessionDetail {
  const config: SessionConfig = {
    title,
    workspace_id,
    mode,
    provider_id: "anthropic",
    model_id: "claude-sonnet",
    permission_mode,
  };
  const created_at = msAgo(minutesAgo);
  return conversation(id, config, created_at, {
    messages: [message(0, "user", title)],
    ...contents,
    runs: [run(runOf(id), { id, ...config }, status, created_at, extra)],
  });
}

const middleware = `import { refresh } from "../lib/token";

let inflight: Promise<Token> | null = null;

export async function withAuth(req: Request, next: Handler) {
  const token = await current();
  if (!expired(token)) return next(req);
  inflight ??= refresh(token).finally(() => (inflight = null));
  return next(withToken(req, await inflight));
}
`;
export const middlewareBefore = `import { refresh } from "../lib/token";

export async function withAuth(req, next) {
  const token = await current();
  if (expired(token)) {
    const fresh = await refresh(token);
    return next(withToken(req, fresh));
  }
  return next(req);
}
`;
const PATH = "src/middleware/auth.ts";
export const middlewareChange: FileChange = {
  path: PATH,
  before: middlewareBefore,
  after: middleware,
  additions: 6,
  deletions: 6,
};

export const cors = {
  path: "src/middleware/cors.ts",
  text: `const ORIGINS = new Set(["https://app.example.com", "http://localhost:5173"]);

/** Lets the web client call the API from its own origin, with its cookies, and nobody else. */
export async function withCors(req: Request, next: Handler): Promise<Response> {
  const origin = req.headers.get("origin");
  const response = await next(req);
  if (origin === null || !ORIGINS.has(origin)) return response;
  response.headers.set("Access-Control-Allow-Origin", origin);
  response.headers.set("Access-Control-Allow-Credentials", "true");
  response.headers.append("Vary", "Origin");
  return response;
}
`,
};

const checkpoint: Checkpoint = {
  id: "checkpoint_1",
  run_id: "run_AGENT",
  path: PATH,
  before_present: true,
  before_bytes: bytesOf(middlewareBefore),
  after_digest: AFTER,
  content_omitted: true,
};

const planMarkdown = `## Goal

Sync the graph between two drives.

## Steps

1. Add a change log table.
2. Exchange vector clocks.
3. Merge and report conflicts.

## Tests

- Two drives edited offline converge.
`;
export const plan: { meta: ArtifactMeta; content: string } = {
  meta: {
    id: "artifact_1",
    session_id: "session_PLAN",
    run_id: "run_PLAN",
    name: "graph-sync.md",
    kind: "plan",
    mime: "text/markdown",
    language: "markdown",
    size: bytesOf(planMarkdown),
    sha256: "aa".repeat(32),
    encoding: "utf8",
    plan_status: "active",
    created_at: NOW,
    updated_at: NOW,
  },
  content: planMarkdown,
};

const chatMessages: Message[] = [
  message(
    0,
    "user",
    "What are the trade-offs of exFAT for a portable drive that has to survive being unplugged?",
  ),
  message(
    1,
    "assistant",
    `exFAT is the only file system that Windows, macOS and Linux all read and write without extra drivers, but it has **no journal**. If the drive is pulled during a write you can lose the directory entry or the allocation bitmap update.

## What that means in practice

| Concern | exFAT | NTFS | ext4 |
| --- | --- | --- | --- |
| Journal | No | Yes | Yes |
| Works on all three systems | Yes | Read-only on macOS | Linux only |
| File permissions | No | Yes | Yes |

Three habits make it safe enough:

1. Write to a temporary file, flush, then rename.
2. Keep a small write-ahead log for anything you cannot afford to lose.
3. Verify checksums on start and roll back an unfinished update.

\`\`\`rust
fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}
\`\`\`

> SQLite in WAL mode adds a second line of defence, but its shared-memory file does not work on every exFAT driver.`,
  ),
  message(2, "user", "Search for how SQLite recommends handling this."),
  message(3, "assistant", "", {
    calls: [
      call("c1", "web_search", { query: "sqlite WAL exFAT removable drive" }),
      call("c2", "web_search", { query: "sqlite how to corrupt a database file" }),
    ],
  }),
  message(
    4,
    "tool",
    JSON.stringify({
      query: "sqlite WAL exFAT removable drive",
      provider: "brave",
      results: [
        {
          title: "Write-Ahead Logging",
          url: "https://sqlite.org/wal.html",
          snippet: "WAL does not work over a network filesystem.",
        },
      ],
    }),
    { answers: "c1" },
  ),
  message(
    5,
    "tool",
    JSON.stringify({
      query: "sqlite how to corrupt a database file",
      provider: "brave",
      results: [
        {
          title: "How To Corrupt An SQLite Database File",
          url: "https://sqlite.org/howtocorrupt.html",
          snippet: "An SQLite database is highly resistant to corruption.",
        },
      ],
    }),
    { answers: "c2" },
  ),
  message(
    6,
    "assistant",
    "SQLite's own guidance is to keep the default rollback journal on removable media and to set `PRAGMA synchronous=EXTRA`. See [How To Corrupt An SQLite Database File](https://sqlite.org/howtocorrupt.html).",
  ),
];

const agentMessages: Message[] = [
  message(
    0,
    "user",
    "Two tabs refreshing at the same time log the user out. Find the race and fix it, then run the tests.",
  ),
  message(1, "assistant", "I'll look at how the middleware refreshes tokens.", {
    calls: [
      call("a1", "fs_list", { path: "src/middleware" }),
      call("a2", "fs_read", { path: PATH, start_line: 1, max_lines: 200 }),
    ],
  }),
  message(
    2,
    "tool",
    output("listed src/middleware (2 entries)", {
      path: "src/middleware",
      entries: [
        { path: PATH, kind: "file", size: bytesOf(middlewareBefore) },
        { path: cors.path, kind: "file", size: bytesOf(cors.text) },
      ],
      truncated: false,
      unsupported_names: 0,
    }),
    { answers: "a1" },
  ),
  message(
    3,
    "tool",
    output(`read ${PATH} lines 1-10 of a ${bytesOf(middlewareBefore)}-byte file`, {
      path: PATH,
      size: bytesOf(middlewareBefore),
      sha256: BEFORE,
      binary: false,
      lossy_utf8: false,
      content: middlewareBefore,
      start_line: 1,
      end_line: 10,
      truncated: false,
      next_line: null,
    }),
    { answers: "a2" },
  ),
  message(
    4,
    "assistant",
    "Each expired request calls `refresh` on its own. The server rotates the refresh token, so the second caller sends one that was already used. I'll share a single in-flight refresh.",
    { calls: [call("a3", "fs_write", { path: PATH, content: middleware })] },
  ),
  message(
    5,
    "tool",
    editOutput("fs_write", middlewareChange),
    { answers: "a3" },
  ),
  message(6, "assistant", "Now the tests.", {
    calls: [
      call("a4", "shell_exec", { program: "bun", args: ["test", "src/middleware"] }),
      call("a5", "mcp__github__search_issues", { query: "token refresh logout" }),
    ],
  }),
  message(
    7,
    "tool",
    output("bun test src/middleware exited with 0", {
      exit_code: 0,
      signal: null,
      timed_out: false,
      stdout:
        "src/middleware/auth.test.ts:\n(pass) refreshes an expired token [4.21ms]\n(pass) shares one refresh between concurrent requests [9.80ms]\n\n 2 pass\n 0 fail\nRan 2 tests across 1 file. [182.00ms]",
      stderr: "",
      stdout_truncated: false,
      stderr_truncated: false,
      duration_ms: 214,
      sandbox_level: "brokered",
    }),
    { answers: "a4" },
  ),
  message(
    8,
    "tool",
    "2 issues found: #412 Logged out when two tabs are open; #398 Refresh token reuse detected",
    { answers: "a5" },
  ),
];

/** The conversations, newest first as `conversation.list` returns them, and their open calls. */
export function liveRecords(): Pick<DesktopState, "conversations" | "pendingCalls"> {
  const pendingCalls: DesktopState["pendingCalls"] = new Map();
  /** A run parked on the first call of its answer: the others are asked for one after the other. */
  const waiting = (
    id: string,
    title: string,
    minutesAgo: number,
    workspace_id: string,
    answer: string,
    callsOf: (run_id: string) => PendingCall[],
  ) => {
    const calls = callsOf(runOf(id));
    pendingCalls.set(runOf(id), calls);
    return record(id, title, "agent", minutesAgo, "waiting_approval", workspace_id, {
      messages: [
        message(0, "user", title),
        message(1, "assistant", answer, { calls: calls.map(({ call }) => call) }),
      ],
      approvals: [calls[0].approval],
      run: { pending_call_count: calls.length },
    });
  };

  const agent = record(
    "session_AGENT",
    "Fix token refresh race in the auth middleware",
    "agent",
    9,
    "running",
    "wsp_01FINAPP",
    {
      // Its edit and its command ran without asking.
      permission_mode: "full_access",
      messages: agentMessages,
      checkpoints: [checkpoint],
      task_graphs: [
        {
          id: "graph_1",
          root_run_id: "run_AGENT",
          status: "running",
          max_parallel: 2,
          max_steps: 40,
          steps_used: 13,
          nodes: [
            {
              id: "node_1",
              role: "worker",
              prompt: "Share one refresh",
              depends_on: [],
              run_id: "run_WORKER",
              status: "completed",
              input_artifacts: [],
              output_artifacts: ["patch.diff"],
              step_budget: 16,
              steps_used: 9,
              verification: null,
              error: null,
            },
            {
              id: "node_2",
              role: "reviewer",
              prompt: "Review the patch",
              depends_on: ["node_1"],
              run_id: "run_REVIEWER",
              status: "running",
              input_artifacts: ["patch.diff"],
              output_artifacts: [],
              step_budget: 8,
              steps_used: 4,
              verification: null,
              error: null,
            },
            {
              id: "node_3",
              role: "verifier",
              prompt: "Run the tests",
              depends_on: ["node_2"],
              run_id: null,
              status: "pending",
              input_artifacts: [],
              output_artifacts: [],
              step_budget: 8,
              steps_used: 0,
              verification: null,
              error: null,
            },
          ],
        },
      ],
    },
  );

  const conversations = [
    { ...agent, pinned: true },
    waiting(
      "session_COMMAND",
      "Run the tests before I open the pull request",
      30,
      "wsp_01LATTICE",
      "I'll run the whole suite.",
      (run_id) => [commandCall(run_id)],
    ),
    record("session_CHAT", "Explain exFAT journaling trade-offs", "chat", 48, "completed", null, {
      messages: chatMessages,
    }),
    waiting(
      "session_APPROVAL",
      "Add rate limiting to the public API",
      75,
      "wsp_01FINAPP",
      "I'll use `rate-limiter-flexible` and put it in front of every `/api` route.",
      fileCalls,
    ),
    record("session_PLAN", "Plan the graph sync feature", "plan", 300, "completed", "wsp_01LATTICE", {
      messages: [
        message(0, "user", "Plan the graph sync feature."),
        message(1, "assistant", "Here is the plan.", {
          calls: [
            call("pl1", "plan_propose", { title: "Graph sync", markdown: plan.content }),
          ],
        }),
        message(2, "tool", JSON.stringify({ title: "Graph sync", artifact: plan.meta }), {
          answers: "pl1",
        }),
      ],
    }),
    record(
      "session_FAILED",
      "Upgrade Tauri to 2.12 and rebuild the installer bundle",
      "agent",
      60 * 26,
      "failed",
      "wsp_01AIDEX",
      {
        messages: [
          message(0, "user", "Upgrade Tauri to 2.12 and rebuild the installer bundle"),
          message(1, "assistant", "Updating `Cargo.toml` first."),
        ],
        run: {
          error: "provider anthropic: rate_limited: 429 Too Many Requests after 3 attempts",
        },
      },
    ),
    record("session_NOTES", "Summarize sprint notes", "chat", 60 * 30, "completed", null),
    record(
      "session_RELEASE",
      "Write release notes for 0.1.0",
      "chat",
      60 * 49,
      "completed",
      "wsp_01AIDEX",
    ),
    record(
      "session_STORES",
      "Compare vector databases for offline use",
      "chat",
      60 * 73,
      "completed",
      null,
    ),
  ];
  return { conversations, pendingCalls };
}
