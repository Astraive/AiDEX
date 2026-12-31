// What the daemon sends of a conversation (crates/aidexd/src/methods/native_view.rs): records are
// written whole and trimmed here to the same limits, so the page meets what a real drive returns.
import type {
  Approval,
  ContentChunk,
  Message,
  Run,
  SessionConfig,
  SessionDetail,
  ToolCall,
} from "../../dto/sessions";
import { refuse } from "../handlers";

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { ignoreBOM: true });

export const bytesOf = (text: string): number => encoder.encode(text).length;

/** The longest start of `text` that fits `limit` bytes and ends on a whole character. */
function prefix(text: string, limit: number): string {
  const bytes = encoder.encode(text);
  if (bytes.length <= limit) return text;
  let end = limit;
  while ((bytes[end] & 0xc0) === 0x80) end -= 1;
  return decoder.decode(bytes.subarray(0, end));
}

/** `value` within the limits of one approval, and whether anything was left out. */
function bounded(value: unknown): { value: unknown; cut: boolean } {
  let nodes = 0;
  let cut = false;
  const text = (whole: string, limit: number) => {
    const kept = prefix(whole, limit);
    cut ||= kept !== whole;
    return kept;
  };
  const first = <T>(items: T[], limit: number) => {
    cut ||= items.length > limit;
    return items.slice(0, limit);
  };
  const visit = (item: unknown, depth: number): unknown => {
    nodes += 1;
    if (depth >= 4 || nodes >= 64) {
      cut = true;
      return "[truncated]";
    }
    if (typeof item === "string") return text(item, 512);
    if (Array.isArray(item)) return first(item, 8).map((entry) => visit(entry, depth + 1));
    if (typeof item !== "object" || item === null) return item;
    const entries = Object.entries(item).sort(([a], [b]) => (a < b ? -1 : 1));
    return Object.fromEntries(
      first(entries, 16).map(([key, entry]) => [text(key, 96), visit(entry, depth + 1)]),
    );
  };
  return { value: visit(value, 0), cut };
}

/** Where a message keeps its whole text: a copy keeps it, too, and an answer to the page leaves it out. */
const WHOLE = Symbol("whole text");
export const wholeText = (saved: Message): string =>
  (saved as { [WHOLE]?: string })[WHOLE] ?? saved.content;

export function message(
  index: number,
  role: Message["role"],
  content: string,
  { calls = [], answers = null }: { calls?: ToolCall[]; answers?: string | null } = {},
): Message {
  const kept = prefix(content, 4096);
  const view: Message = {
    original_index: index,
    role,
    content: kept,
    content_bytes: bytesOf(content),
    content_truncated: kept !== content,
    tool_calls: calls.slice(0, 4),
    tool_calls_total: calls.length,
    tool_calls_truncated: calls.length > 4,
    tool_call_id: answers,
  };
  return kept === content ? view : Object.assign(view, { [WHOLE]: content });
}

/**
 * The conversation with one page of its messages, the newest by default, and its latest records.
 * The daemon takes a page's place from its first message, so an empty page is said to start at 0.
 */
export function sessionView(
  { messages, runs, approvals, ...session }: SessionDetail,
  limit = 100,
  from = messages.length - limit,
): SessionDetail {
  const page = messages.slice(Math.max(0, from), Math.max(0, from) + limit);
  const messages_offset = page[0]?.original_index ?? 0;
  const end = messages_offset + page.length;
  return {
    ...session,
    messages: page,
    messages_offset,
    total_messages: messages.length,
    messages_truncated: messages_offset > 0 || end < messages.length,
    next_message_offset: end < messages.length ? end : null,
    runs: runs.slice(-100),
    runs_truncated: runs.length > 100,
    approvals: approvals.slice(-20),
    approvals_truncated: approvals.length > 20,
  };
}

export function call(id: string, name: string, args: unknown): ToolCall {
  const whole = JSON.stringify(args);
  const kept = prefix(whole, 1024);
  return {
    id,
    name,
    arguments: kept,
    arguments_bytes: bytesOf(whole),
    arguments_truncated: kept !== whole,
    provider_metadata_omitted: false,
  };
}

/** Digests of a changed file, before and after. */
export const BEFORE = "11".repeat(32);
export const AFTER = "7be1".repeat(16);

/** One file change, with its text on both sides (`null`: no such file) and its counts. */
export type FileChange = {
  path: string;
  before: string | null;
  after: string;
  additions: number;
  deletions: number;
};
export const changeKind = ({ before }: FileChange) => (before === null ? "created" : "modified");

/** A project tool's result as history stores it: `ToolOutput` of crates/tools. */
export const toolOutput = (summary: string, content: unknown): string =>
  JSON.stringify({ summary, content, diff: null, changes: [], warnings: [] });

/** A file edit's result: history keeps counts in place of its diff (crates/harness/src/tool_view.rs). */
export function editOutput(tool: "fs_write" | "fs_patch", change: FileChange): string {
  const { path, after, additions, deletions } = change;
  const kind = changeKind(change);
  const written = tool === "fs_write" ? { created: kind === "created", changed: true } : {};
  return JSON.stringify({
    summary: `${tool === "fs_write" ? "wrote" : "patched"} ${path} (+${additions} -${deletions})`,
    content: { path, ...written, bytes: bytesOf(after), sha256: AFTER, additions, deletions },
    diff_stats: { files: [{ path, kind, additions, deletions, binary: false }], files_omitted: 0 },
    changes: [{ path, change: kind }],
    warnings: [],
  });
}

/** What `approval.arguments` and `approval.preview` page through: the whole values as JSON text. */
const approvalTexts = new WeakMap<Approval, { arguments: string; preview: string | null }>();

/** One page of a request's whole arguments or preview. */
export function approvalContent(
  record: Approval,
  part: "arguments" | "preview",
  page: { offset?: number; limit?: number } = {},
): ContentChunk {
  const text = approvalTexts.get(record);
  if (!text) throw new Error(`${record.id} was not made with approval()`);
  return chunk(text[part], page);
}

/** JSON text as serde_json writes it: the keys of an object in order. */
const jsonText = (value: unknown): string =>
  JSON.stringify(value, (_, item: unknown) =>
    typeof item === "object" && item !== null && !Array.isArray(item)
      ? Object.fromEntries(Object.entries(item).sort(([a], [b]) => (a < b ? -1 : 1)))
      : item,
  );

const CHUNK_LIMIT = 64 * 1024;

/** One page of `content`, as `chunk` of native_view.rs cuts it. */
export function chunk(
  content: string | null,
  { offset = 0, limit = CHUNK_LIMIT }: { offset?: number; limit?: number } = {},
): ContentChunk {
  if (content === null)
    return {
      content: "",
      exists: false,
      offset: 0,
      next_offset: null,
      total_bytes: 0,
      truncated: false,
      digest: null,
    };
  const bytes = encoder.encode(content);
  const inside = (at: number) => at < bytes.length && (bytes[at] & 0xc0) === 0x80;
  if (limit === 0 || offset > bytes.length || inside(offset))
    refuse("invalid_params", "invalid byte offset or chunk limit");
  let end = Math.min(offset + Math.min(limit, CHUNK_LIMIT), bytes.length);
  while (inside(end)) end -= 1;
  const more = end < bytes.length;
  return {
    content: decoder.decode(bytes.subarray(offset, end)),
    exists: true,
    offset,
    next_offset: more ? end : null,
    total_bytes: bytes.length,
    truncated: more,
    digest: AFTER,
  };
}

const MINUTE_MS = 60_000;

/**
 * When a request for `tool_name` expires that is asked now: a push after the time its policy rule
 * says, what only the permission mode asks for after a day.
 */
export const expiresAt = (tool_name: string): string =>
  new Date(Date.now() + (tool_name === "git_push" ? 10 : 24 * 60) * MINUTE_MS).toISOString();

/** A request waiting for an answer, whose `args` and `preview` are given whole. */
export function approval(
  id: string,
  run_id: string,
  tool_name: string,
  args: unknown,
  preview: unknown,
): Approval {
  const request = bounded(args);
  const shown = bounded(preview);
  const text = {
    arguments: jsonText(args),
    preview: preview === null ? null : jsonText(preview),
  };
  const record: Approval = {
    id,
    run_id,
    tool_name,
    arguments: request.value,
    arguments_bytes: bytesOf(text.arguments),
    arguments_truncated: request.cut,
    fingerprint: `${id}-fingerprint`,
    status: "pending",
    expires_at: expiresAt(tool_name),
    preview: shown.value,
    preview_truncated: shown.cut,
    runtime_id: null,
    runtime_request_id: null,
    runtime_ref_omitted: false,
  };
  approvalTexts.set(record, text);
  return record;
}

export function run(
  id: string,
  session: { id: string } & Pick<SessionConfig, "mode" | "permission_mode" | "workspace_id">,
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
    permission_mode: session.permission_mode,
    ...(session.workspace_id === null ? {} : { workspace_id: session.workspace_id }),
    inference_retries: 0,
    context_trimmed_messages: 0,
    ...extra,
  };
}

export type Contents = Partial<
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
