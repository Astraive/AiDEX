// Payloads (`data`) of the events a screen reads from a run, by type. Mirrors
// `aidex_events::EventKind` (crates/events/src/catalog/{mod,detail}.rs; field table in
// protocol/events/README.md). Hand-written until schema generation exists. An event of a type that is
// not listed here still arrives as the open `EventKind` of `./daemon`.

/** The run the event is about, root or child. */
type OfRun = { agent_id: string };
/** `stored_call_id` is the call's id in the saved conversation; a daemon that does not know it leaves it out. */
type OfStoredCall = { stored_call_id?: string };
type OfCall = OfStoredCall & { call_id: string };
type OfApproval = OfStoredCall & { approval_id: string };
type OfTask = { task_id: string };

export type TokenUsage = {
  input_tokens?: number;
  output_tokens?: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
  cost_micro_usd?: number;
  context_tokens?: number;
  context_window?: number;
};

export type TodoStatus = "pending" | "in_progress" | "completed" | "blocked" | "abandoned";
export type TodoPhase = { name: string; items: { text: string; status: TodoStatus }[] };

export type SubagentStatus = "pending" | "running" | "completed" | "failed" | "cancelled";
export type Subagent = {
  subagent_id: string;
  name: string;
  status: SubagentStatus;
  description?: string | null;
  current_tool?: string | null;
  tool_calls?: number | null;
  tokens?: number | null;
};

export type Question = {
  id: string;
  text: string;
  /** Empty for a typed answer. */
  options: { label: string; description?: string }[];
  multiple: boolean;
};
export type QuestionRequest = {
  request_id: string;
  status: "asked" | "answered" | "cancelled";
  /** Empty unless `asked`. */
  questions: Question[];
};

export type NoticeLevel = "info" | "warning" | "error";

/**
 * Private content of a run. A live detail is sent only while the vault is unlocked and is never
 * stored, so a client shows it and does not keep it.
 */
export type LiveDetailPayloads = {
  /** Reasoning; `text` continues what came before it. */
  "agent.thinking_delta": OfRun & { text: string };
  /** Tokens used so far. */
  "agent.usage": OfRun & { usage: TokenUsage };
  /** The whole list, each time it changes. */
  "agent.todos": OfRun & { phases: TodoPhase[] };
  "agent.subagent": OfRun & Subagent;
  /** Messages that join the running turn (`steering`) or follow it (`queued`). */
  "agent.queue": OfRun & { steering: string[]; queued: string[] };
  "agent.question": OfRun & QuestionRequest;
  "agent.notice": OfRun & { level: NoticeLevel; message: string; source?: string | null };
  /** One part of a call, whole each time: `arguments` is JSON text, `output` everything printed so far. */
  "tool.detail": OfCall & {
    part: "arguments" | "output" | "result";
    text: string;
    /** The sender left some of the text out. */
    truncated: boolean;
  };
};

/** Events that are sent once and never stored or replayed. */
export type EphemeralPayloads = LiveDetailPayloads & {
  /**
   * Output of the conversation's root runs only (a child run's arrives only as `agent.run_delta`).
   * The saved conversation is authoritative.
   */
  "agent.delta": { text: string };
  /** Output of every run, root or child. */
  "agent.run_delta": OfRun & { text: string };
  "process.output": { process_id: string; stream: "stdout" | "stderr"; chunk: string };
};

/** What a run stores: its start, its end, and its calls without their private content. */
export type RunPayloads = {
  "task.started": OfTask;
  "task.completed": OfTask;
  "task.cancelled": OfTask;
  "task.failed": OfTask & { reason: string };
  "run.interrupted": { run_id: string; reason: string };
  "tool.requested": OfCall & { tool_id: string; summary: string; risk: string };
  "tool.started": OfCall;
  "tool.completed": OfCall & { duration_ms: number; summary: string };
  "tool.failed": OfCall & { code: string; message: string };
  "tool.denied": OfCall & { reason: string };
  "approval.created": OfApproval & {
    intent_id: string;
    summary: string;
    scope: string;
    expires_at: string | null;
  };
  "approval.approved": OfApproval & { scope: string };
  "approval.denied": OfApproval & { reason: string | null };
  "approval.revoked": OfApproval & { reason: string | null };
  "approval.expired": OfApproval;
  "approval.cancelled": OfApproval;
  "model.fallback": { from: string; to: string; reason: string };
  "agent.retry": { attempt: number; reason: string };
  "vault.locked": { vault_id: string };
  "vault.unlocked": { vault_id: string };
};

export type EventPayloads = EphemeralPayloads & RunPayloads;
export type KnownEvent = {
  [Type in keyof EventPayloads]: { type: Type; data: EventPayloads[Type] };
}[keyof EventPayloads];

const liveDetails: Record<keyof LiveDetailPayloads, true> = {
  "agent.thinking_delta": true,
  "agent.usage": true,
  "agent.todos": true,
  "agent.subagent": true,
  "agent.queue": true,
  "agent.question": true,
  "agent.notice": true,
  "tool.detail": true,
};
const ephemeral: Record<keyof EphemeralPayloads, true> = {
  "agent.delta": true,
  "agent.run_delta": true,
  "process.output": true,
  ...liveDetails,
};

/** The types of `LiveDetailPayloads`: a run's private content. */
export const LIVE_DETAIL_EVENTS: ReadonlySet<string> = new Set(Object.keys(liveDetails));

/**
 * Every type that is never stored or replayed. Such an event carries the cursor of the last stored
 * one, so its own cursor neither identifies nor acknowledges it.
 */
export const EPHEMERAL_EVENTS: ReadonlySet<string> = new Set(Object.keys(ephemeral));
