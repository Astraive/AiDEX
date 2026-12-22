// The conversations of the `live` drive, one per state a conversation can be in.
import type {
  Approval,
  Checkpoint,
  Message,
  Run,
  SessionConfig,
  SessionDetail,
  ToolCall,
} from "../../dto/sessions";
import type { ArtifactMeta } from "../../dto/artifacts";
import { msAgo, NOW } from "./state";

const bytesOf = (text: string): number => new TextEncoder().encode(text).length;

export function message(
  index: number,
  role: Message["role"],
  content: string,
  { calls = [], answers = null }: { calls?: ToolCall[]; answers?: string | null } = {},
): Message {
  return {
    original_index: index,
    role,
    content,
    content_bytes: bytesOf(content),
    content_truncated: false,
    tool_calls: calls,
    tool_calls_total: calls.length,
    tool_calls_truncated: false,
    tool_call_id: answers,
  };
}

const call = (id: string, name: string, args: unknown): ToolCall => {
  const text = JSON.stringify(args);
  return {
    id,
    name,
    arguments: text,
    arguments_bytes: bytesOf(text),
    arguments_truncated: false,
    provider_metadata_omitted: false,
  };
};

/** A project tool's result as history stores it: `ToolOutput` of crates/tools. */
const output = (summary: string, content: unknown, extra: Record<string, unknown> = {}): string =>
  JSON.stringify({ summary, content, diff: null, changes: [], warnings: [], ...extra });

export function run(
  id: string,
  session: { id: string; mode: SessionConfig["mode"]; workspace_id: string | null },
  status: Run["status"],
  created_at: number,
  extra: Partial<Run> = {},
): Run {
  return {
    id,
    session_id: session.id,
    parent_run_id: null,
    status,
    steps: 4,
    error: null,
    error_truncated: false,
    created_at,
    updated_at: created_at,
    effective_max_tokens: 4096,
    estimated_input_tokens: 18_240,
    model_used: "anthropic/claude-sonnet",
    has_runtime_ref: false,
    transcript_omitted: false,
    pending_call_count: 0,
    message_index: 0,
    mode: session.mode,
    permission_mode: "supervised",
    ...(session.workspace_id === null ? {} : { workspace_id: session.workspace_id }),
    ...extra,
  };
}

type Contents = Partial<
  Pick<SessionDetail, "messages" | "runs" | "approvals" | "checkpoints" | "task_graphs">
>;

/** A conversation with its totals filled in. */
export function conversation(
  id: string,
  config: SessionConfig,
  created_at: number,
  { messages = [], runs = [], approvals = [], checkpoints = [], task_graphs = [] }: Contents = {},
): SessionDetail {
  return {
    runtime_id: null,
    max_steps: 16,
    max_tokens: 4096,
    instructions: "",
    fallback_model: null,
    ...config,
    id,
    pinned: false,
    created_at,
    messages,
    messages_offset: 0,
    total_messages: messages.length,
    messages_truncated: false,
    next_message_offset: null,
    runs,
    total_runs: runs.length,
    runs_truncated: false,
    task_graphs,
    total_task_graphs: task_graphs.length,
    task_graphs_truncated: false,
    approvals,
    total_approvals: approvals.length,
    approvals_truncated: false,
    checkpoints,
    total_checkpoints: checkpoints.length,
    checkpoints_truncated: false,
    runtime_ref_omitted: false,
    commands_omitted: true,
  };
}

/** One conversation of the drive, with a single root run in `status`. */
function record(
  id: string,
  title: string,
  mode: SessionConfig["mode"],
  minutesAgo: number,
  status: Run["status"],
  workspace_id: string | null,
  contents: Contents & { run?: Partial<Run> } = {},
): SessionDetail {
  const config: SessionConfig = {
    title,
    workspace_id,
    mode,
    provider_id: "anthropic",
    model_id: "claude-sonnet",
    permission_mode: "supervised",
  };
  const created_at = msAgo(minutesAgo);
  return conversation(id, config, created_at, {
    messages: [message(0, "user", title)],
    ...contents,
    runs: [run(`run_${id.slice(8)}`, { id, mode, workspace_id }, status, created_at, contents.run)],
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
const middlewareDiff = `--- a/src/middleware/auth.ts
+++ b/src/middleware/auth.ts
@@ -1,10 +1,10 @@
 import { refresh } from "../lib/token";
 
-export async function withAuth(req, next) {
+let inflight: Promise<Token> | null = null;
+
+export async function withAuth(req: Request, next: Handler) {
   const token = await current();
-  if (expired(token)) {
-    const fresh = await refresh(token);
-    return next(withToken(req, fresh));
-  }
-  return next(req);
+  if (!expired(token)) return next(req);
+  inflight ??= refresh(token).finally(() => (inflight = null));
+  return next(withToken(req, await inflight));
 }
`;
const BEFORE = "11".repeat(32);
const AFTER = "7be1".repeat(16);
const PATH = "src/middleware/auth.ts";

const checkpoint: Checkpoint = {
  id: "checkpoint_1",
  run_id: "run_AGENT",
  path: PATH,
  before_present: true,
  before_bytes: bytesOf(middlewareBefore),
  after_digest: AFTER,
  content_omitted: true,
};

const approval = (id: string, tool_name: string, args: unknown, preview: unknown): Approval => ({
  id,
  run_id: "run_APPROVAL",
  tool_name,
  arguments: args,
  arguments_bytes: bytesOf(JSON.stringify(args)),
  arguments_truncated: false,
  fingerprint: `${id}-fingerprint`,
  status: "pending",
  preview,
  preview_truncated: false,
  runtime_id: null,
  runtime_request_id: null,
  runtime_ref_omitted: false,
});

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
    output("2 entries in src/middleware", {
      path: "src/middleware",
      entries: [
        { path: PATH, kind: "file", size: 1423 },
        { path: "src/middleware/cors.ts", kind: "file", size: 611 },
      ],
      truncated: false,
      unsupported_names: 0,
    }),
    { answers: "a1" },
  ),
  message(
    3,
    "tool",
    output(`Read ${PATH} (10 lines)`, {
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
    output(
      `Changed ${PATH} (+6 -6)`,
      {
        path: PATH,
        created: false,
        changed: true,
        bytes: bytesOf(middleware),
        sha256: AFTER,
        additions: 6,
        deletions: 6,
      },
      {
        diff_stats: {
          files: [{ path: PATH, kind: "modified", additions: 6, deletions: 6, binary: false }],
          files_omitted: 0,
        },
        changes: [{ path: PATH, kind: "modified" }],
      },
    ),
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
    output("bun exited with code 0 in 214 ms", {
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

/** Newest first, as `conversation.list` returns them. */
export function liveConversations(): SessionDetail[] {
  const agent = record(
    "session_AGENT",
    "Fix token refresh race in the auth middleware",
    "agent",
    9,
    "running",
    "wsp_01FINAPP",
    {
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

  const install = { program: "npm", args: ["install", "rate-limiter-flexible"] };
  return [
    { ...agent, pinned: true },
    record("session_CHAT", "Explain exFAT journaling trade-offs", "chat", 48, "completed", null, {
      messages: chatMessages,
    }),
    record(
      "session_APPROVAL",
      "Add rate limiting to the public API",
      "agent",
      75,
      "waiting_approval",
      "wsp_01FINAPP",
      {
        messages: [
          message(0, "user", "Add rate limiting to the public API."),
          message(
            1,
            "assistant",
            "I need `rate-limiter-flexible` for a sliding window. Installing it needs your approval.",
            { calls: [call("p1", "shell_exec", install)] },
          ),
        ],
        approvals: [
          approval(
            "approval_1",
            "shell_exec",
            { ...install, command: null, shell: false, cwd: null, timeout_ms: null, stdin: null },
            null,
          ),
          approval(
            "approval_2",
            "fs_write",
            { path: PATH, content: middleware },
            {
              files: [
                {
                  path: PATH,
                  kind: "modified",
                  additions: 6,
                  deletions: 6,
                  unified: middlewareDiff,
                  binary: false,
                  truncated: false,
                  before_sha256: BEFORE,
                  after_sha256: AFTER,
                },
              ],
              files_omitted: 0,
            },
          ),
        ],
        run: { pending_call_count: 2 },
      },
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
}
