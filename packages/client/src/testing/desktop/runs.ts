// What a run may do in each state, as the native engine decides it (crates/harness/src/engine.rs):
// the handlers share these rules, so the mock refuses what a real drive refuses.
import type { EventKind } from "../../dto/daemon";
import type { QuestionRequest } from "../../dto/events";
import type { Message, Run, RunStatus, SessionDetail } from "../../dto/sessions";
import { find, refuse } from "../handlers";
import { waitForUser } from "./meta";
import { expiresAt, message } from "./nativeView";
import type { DesktopState } from "./state";

/** The run with the conversation it belongs to, both as the state holds them. */
export type RunRecord = { session: SessionDetail; run: Run };
export type EndStatus = Extract<RunStatus, "completed" | "failed" | "cancelled" | "interrupted">;

/** As the daemon does, once what lists show of `session` changed. */
export const announce = (state: DesktopState, session: SessionDetail) =>
  state.events.emit({ type: "conversation.changed", data: {} }, scopeOf(session));

export const scopeOf = ({ id, workspace_id }: SessionDetail) => ({
  session_id: id,
  ...(workspace_id === null ? {} : { workspace_id }),
});

export const isActive = ({ status }: Run): boolean =>
  status === "pending" || status === "running" || status === "waiting_approval";

export function requireIdle({ runs }: SessionDetail, doing: string): void {
  if (runs.some(isActive)) refuse("conflict", `cancel active runs before ${doing}`);
}

export function locateRun(state: DesktopState, id: string): RunRecord {
  const isRun = (run: Run) => run.id === id;
  const session = find(state.conversations, ({ runs }) => runs.some(isRun), "run");
  return { session, run: find(session.runs, isRun, "run") };
}

export function append(
  session: SessionDetail,
  role: Message["role"],
  text: string,
  answers?: string,
): void {
  const next = message(session.messages.length, role, text, { answers });
  session.messages = [...session.messages, next];
  session.total_messages = session.messages.length;
}

/** Save the result of the run's first pending call, which is then handled. */
export function answerCall(state: DesktopState, { session, run }: RunRecord, result: string): void {
  const [first, ...rest] = state.pendingCalls.get(run.id) ?? [];
  if (first) append(session, "tool", result, first.call.id);
  state.pendingCalls.set(run.id, rest);
  run.pending_call_count = rest.length;
}

/** Park the run on the approval its first pending call needs, if it needs one. */
export function requestApproval(state: DesktopState, { session, run }: RunRecord): void {
  const [next] = state.pendingCalls.get(run.id) ?? [];
  if (!next?.approval) return;
  const { approval, call } = next;
  approval.expires_at = expiresAt(approval.tool_name);
  run.status = "waiting_approval";
  session.approvals = [...session.approvals, approval];
  session.total_approvals = session.approvals.length;
  waitForUser(session);
  state.events.emit(
    {
      type: "approval.created",
      data: {
        approval_id: approval.id,
        intent_id: `call_${call.id}`,
        summary: "review native tool arguments",
        scope: "once",
        expires_at: approval.expires_at,
        stored_call_id: call.id,
      },
    },
    scopeOf(session),
  );
}

const UNFINISHED_CALL =
  "Tool execution did not complete successfully. Inspect the workspace before retrying; effects may be unknown after interruption.";

/** Give up what the run waits for: its approval expires, and every call left gets `result`. */
export function dropCalls(state: DesktopState, record: RunRecord, result: string): void {
  for (const approval of record.session.approvals)
    if (approval.run_id === record.run.id && approval.status === "pending")
      approval.status = "expired";
  while (record.run.pending_call_count) answerCall(state, record, result);
}

/** Tell clients what became of a question of the run. */
export function reportQuestion(
  state: DesktopState,
  { session, run }: RunRecord,
  request: QuestionRequest,
): void {
  const data = { agent_id: run.id, ...request };
  state.events.emit({ type: "agent.question", data }, scopeOf(session));
}

/** The event that reports an end, and the error its unfinished graph tasks get. */
const endings: Record<EndStatus, { event: EventKind["type"]; task: string | null }> = {
  completed: { event: "task.completed", task: null },
  cancelled: { event: "task.cancelled", task: "parent run cancelled" },
  failed: { event: "task.failed", task: "root run failed" },
  interrupted: { event: "run.interrupted", task: null },
};

/**
 * End an active run with what it had open. One that has already ended stays as it is. `isTold`: false
 * for a daemon that stopped meanwhile, which saves how a run ended and sends no event.
 */
export function endRun(
  state: DesktopState,
  record: RunRecord,
  status: EndStatus,
  error: string | null = null,
  isTold = true,
): void {
  const { session, run } = record;
  if (!isActive(run)) return;
  Object.assign(run, { status, error, updated_at: Date.now() });
  dropCalls(state, record, UNFINISHED_CALL);
  const asked = state.questions.get(run.id) ?? [];
  state.questions.delete(run.id);
  if (isTold)
    for (const { request_id } of asked)
      reportQuestion(state, record, { request_id, status: "cancelled", questions: [] });
  const { event, task } = endings[status];
  if (status !== "interrupted") endGraphs(session, run, status, task);
  if (!isTold) return;
  // Events never carry the error itself: it is in the saved run.
  const data = {
    completed: { task_id: run.id },
    cancelled: { task_id: run.id },
    failed: { task_id: run.id, reason: "native run failed; details in encrypted run history" },
    interrupted: {
      run_id: run.id,
      reason: "the run stopped before it ended; details in encrypted run history",
    },
  };
  state.events.emit({ type: event, data: data[status] }, scopeOf(session));
}

function endGraphs(
  { task_graphs }: SessionDetail,
  { id }: Run,
  status: Exclude<EndStatus, "interrupted">,
  error: string | null,
): void {
  const open = <T extends { status: string }>(items: T[]) =>
    items.filter((item) => item.status === "pending" || item.status === "running");
  for (const graph of open(task_graphs.filter(({ root_run_id }) => root_run_id === id))) {
    graph.status = status;
    for (const node of open(graph.nodes)) Object.assign(node, { status, error });
  }
}
